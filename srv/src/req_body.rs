//! Bounded streaming request body reader for HTTP/1.1, HTTP/2 and HTTP/3.

#[cfg(feature = "h2")]
use core::cell::Cell;
use core::{cell::RefCell, mem, result::Result as StdResult};
#[cfg(feature = "h2")]
use std::collections::VecDeque;
use std::rc::Rc;

use hio_buf::{LocalBuf, LocalBufMut};
#[cfg(feature = "h2")]
use hio_sync::Notify;
use hio_sync::mpsc::{self, Receiver, Sender};

use crate::error::{Result, SrvError};
#[cfg(feature = "h2")]
use crate::h2::conn::Shared;

/// Bounded chunk buffer depth for HTTP/1.1 and HTTP/3 streaming request bodies.
pub(crate) const REQ_STREAM_CAP: usize = 4;

/// Largest chunk emitted per read step so peak in-flight memory stays O(1).
pub(crate) const REQ_STREAM_CHUNK_MAX: usize = 64 * 1024;

/// Shared terminal error slot bridging async body timeouts when the chunk channel is full.
type ErrSlot = Rc<RefCell<Option<SrvError>>>;

/// Sender side of a channel-backed streaming request body (HTTP/1.1 and HTTP/3).
pub(crate) struct ReqBodyTx {
  tx: Sender<Result<LocalBuf>>,
  err: ErrSlot,
}

impl ReqBodyTx {
  /// Sends one chunk or stream error to the handler, returning `Err(())` if closed.
  pub(crate) async fn send(&self, item: Result<LocalBuf>) -> StdResult<(), ()> {
    self.tx.send(item).await.map_err(|_| ())
  }

  /// Records a terminal error (such as a body timeout) so the reader observes it
  /// even if the bounded chunk channel was full at cancellation time.
  pub(crate) fn fail(self, err: SrvError) {
    let mut slot = self.err.borrow_mut();
    if slot.is_none() {
      *slot = Some(err);
    }
  }
}

/// Flow-controlled request body queue shared with an HTTP/2 stream reader.
#[cfg(feature = "h2")]
pub(crate) struct H2BodyQueue {
  buf_li: RefCell<VecDeque<LocalBuf>>,
  err: RefCell<Option<SrvError>>,
  eof: Cell<bool>,
  closed: Cell<bool>,
  notify: Notify,
  shared: Rc<Shared>,
  stream_id: u32,
}

#[cfg(feature = "h2")]
impl H2BodyQueue {
  /// Creates a bounded HTTP/2 body queue tied to `stream_id`.
  pub(crate) fn new(shared: Rc<Shared>, stream_id: u32) -> Rc<Self> {
    Rc::new(Self {
      buf_li: RefCell::new(VecDeque::new()),
      err: RefCell::new(None),
      eof: Cell::new(false),
      closed: Cell::new(false),
      notify: Notify::new(),
      shared,
      stream_id,
    })
  }

  /// Pushes one `DATA` frame payload into the stream queue.
  pub(crate) fn push(&self, data: LocalBuf) {
    if self.closed.get() {
      // Handler already dropped `ReqBody`; still credit flow control so
      // remaining inbound frames do not wedge the connection window.
      let len = data.len();
      drop(data);
      self.shared.credit_stream_rx(self.stream_id, len);
      return;
    }
    if !data.is_empty() {
      self.buf_li.borrow_mut().push_back(data);
      self.notify.notify_one();
    }
  }

  /// Marks clean `END_STREAM` completion.
  pub(crate) fn finish(&self) {
    self.eof.set(true);
    self.notify.notify_one();
  }

  /// Marks a terminal stream error (body limit, reset, or timeout).
  pub(crate) fn fail(&self, err: SrvError) {
    {
      let mut slot = self.err.borrow_mut();
      if slot.is_none() {
        *slot = Some(err);
      }
    }
    self.notify.notify_one();
  }

  /// Returns whether the handler dropped `ReqBody`.
  #[inline]
  pub(crate) fn is_closed(&self) -> bool {
    self.closed.get()
  }

  async fn next_chunk(&self) -> Result<Option<LocalBuf>> {
    loop {
      if let Some(chunk) = self.buf_li.borrow_mut().pop_front() {
        self.shared.credit_stream_rx(self.stream_id, chunk.len());
        return Ok(Some(chunk));
      }
      if let Some(err) = self.err.borrow_mut().take() {
        return Err(err);
      }
      if self.eof.get() {
        return Ok(None);
      }
      self.notify.notified().await;
    }
  }
}

/// Backing source of [`ReqBody`].
enum Source {
  /// Completed empty stream.
  Empty,
  /// Single buffered chunk (from `Ctx::read_body` or `ReqBody::from_buf`).
  One(Option<LocalBuf>),
  /// Bounded channel fed by HTTP/1.1 or HTTP/3 reader loop.
  Chan {
    rx: Receiver<Result<LocalBuf>>,
    err: ErrSlot,
  },
  /// HTTP/2 flow-controlled queue crediting `WINDOW_UPDATE` as chunks are read.
  #[cfg(feature = "h2")]
  H2(Rc<H2BodyQueue>),
}

/// Bounded streaming request body consumed by a handler in chunks.
///
/// Chunks are pulled sequentially via [`ReqBody::next_chunk`] with O(1) memory
/// overhead, or collected up to an explicit limit via [`ReqBody::read_all`].
pub struct ReqBody {
  src: Source,
  len_hint: Option<u64>,
  bytes_read: u64,
  done: bool,
}

impl ReqBody {
  /// Creates an already-completed empty streaming body.
  #[inline]
  pub fn empty() -> Self {
    Self {
      src: Source::Empty,
      len_hint: Some(0),
      bytes_read: 0,
      done: true,
    }
  }

  /// Wraps a single in-memory buffer as a one-chunk streaming body.
  #[inline]
  pub fn from_buf(buf: LocalBuf) -> Self {
    let len = buf.len() as u64;
    if len == 0 {
      return Self::empty();
    }
    Self {
      src: Source::One(Some(buf)),
      len_hint: Some(len),
      bytes_read: 0,
      done: false,
    }
  }

  /// Creates a channel-backed streaming body pair with capacity `cap`.
  pub(crate) fn channel(cap: usize, len_hint: Option<u64>) -> (ReqBodyTx, Self) {
    let (tx, rx) = mpsc::channel(cap);
    let err = Rc::new(RefCell::new(None));
    (
      ReqBodyTx {
        tx,
        err: Rc::clone(&err),
      },
      Self {
        src: Source::Chan { rx, err },
        len_hint,
        bytes_read: 0,
        done: false,
      },
    )
  }

  /// Creates an HTTP/2 flow-controlled streaming body backed by `queue`.
  #[cfg(feature = "h2")]
  pub(crate) fn from_h2(queue: Rc<H2BodyQueue>, len_hint: Option<u64>) -> Self {
    Self {
      src: Source::H2(queue),
      len_hint,
      bytes_read: 0,
      done: false,
    }
  }

  /// Declared `Content-Length`, when provided by the request headers.
  #[inline]
  pub const fn len_hint(&self) -> Option<u64> {
    self.len_hint
  }

  /// Cumulative payload bytes returned by [`ReqBody::next_chunk`] so far.
  #[inline]
  pub const fn bytes_read(&self) -> u64 {
    self.bytes_read
  }

  /// Reads the next non-empty payload chunk, or `None` once the body ended.
  ///
  /// # Errors
  ///
  /// Propagates [`SrvError::BodyTooLarge`], [`SrvError::Timeout`],
  /// [`SrvError::BadRequest`], [`SrvError::UnexpectedEof`], or [`SrvError::Io`]
  /// when reading fails or the connection aborts before completion.
  pub async fn next_chunk(&mut self) -> Result<Option<LocalBuf>> {
    if self.done {
      return Ok(None);
    }
    loop {
      let next = match &mut self.src {
        Source::Empty => Ok(None),
        Source::One(slot) => Ok(slot.take()),
        Source::Chan { rx, err } => match rx.recv().await {
          Some(Ok(buf)) => Ok(Some(buf)),
          Some(Err(e)) => Err(e),
          None => match err.borrow_mut().take() {
            Some(e) => Err(e),
            None => Ok(None),
          },
        },
        #[cfg(feature = "h2")]
        Source::H2(queue) => queue.next_chunk().await,
      };
      match next {
        Ok(Some(buf)) if buf.is_empty() => continue,
        Ok(Some(buf)) => {
          self.bytes_read = self.bytes_read.saturating_add(buf.len() as u64);
          return Ok(Some(buf));
        }
        Ok(None) => {
          self.done = true;
          return Ok(None);
        }
        Err(err) => {
          self.done = true;
          return Err(err);
        }
      }
    }
  }

  /// Collects the remaining body into one buffer, enforcing `max_len`.
  ///
  /// # Errors
  ///
  /// Returns [`SrvError::BodyTooLarge`] as soon as `len_hint` or accumulated
  /// bytes exceed `max_len`, or forwards any stream read error.
  pub async fn read_all(&mut self, max_len: usize) -> Result<LocalBuf> {
    if let Some(hint) = self.len_hint
      && hint > max_len as u64
    {
      return Err(SrvError::BodyTooLarge);
    }
    let Some(first) = self.next_chunk().await? else {
      return Ok(LocalBuf::new());
    };
    if first.len() > max_len {
      return Err(SrvError::BodyTooLarge);
    }
    let Some(second) = self.next_chunk().await? else {
      return Ok(first);
    };
    let cap = self
      .len_hint
      .and_then(|n| usize::try_from(n).ok())
      .map_or(first.len().saturating_add(second.len()), |n| n.min(max_len));
    let mut out = LocalBufMut::with_cap(cap);
    out.put_slice(first.as_slice());
    if second.len() > max_len.saturating_sub(out.len()) {
      return Err(SrvError::BodyTooLarge);
    }
    out.put_slice(second.as_slice());
    while let Some(chunk) = self.next_chunk().await? {
      if chunk.len() > max_len.saturating_sub(out.len()) {
        return Err(SrvError::BodyTooLarge);
      }
      out.put_slice(chunk.as_slice());
    }
    Ok(mem::take(&mut out).freeze())
  }
}

#[cfg(feature = "h2")]
impl Drop for ReqBody {
  fn drop(&mut self) {
    if let Source::H2(queue) = &self.src {
      queue.closed.set(true);
      // Drain buffered frames so any pending window credit returns and buffers
      // release immediately.
      let mut drained = 0_usize;
      for buf in queue.buf_li.borrow_mut().drain(..) {
        drained = drained.saturating_add(buf.len());
      }
      queue.shared.credit_stream_rx(queue.stream_id, drained);
    }
  }
}
