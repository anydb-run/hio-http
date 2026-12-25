//! HTTP/2 server: preface dispatch, frames, HPACK and one connection loop.
//!
//! One reader task turns frames into requests and one writer task drains the
//! outbound queue; handlers run as ordinary local tasks and write their
//! responses through the shared stream table. No lock, no per-stream reader and
//! no `dyn` sits on the request path.
//!
//! Frame layout, constants, HPACK and the generation gate come from `hio_h2`,
//! so the server and the client share one RFC 9113 and RFC 7541 implementation.

use core::{mem, pin::pin, ptr, time::Duration};
use std::{net::SocketAddr, rc::Rc};

use hio_buf::{IoBufMutExt, LocalBufMut};
use hio_exec::{Either, select, spawn_local, timeout};
use hio_h2::{frame::PREFACE, mux::pump::write_pump};
use hio_signal::ShutdownFlag;
use hio_sync::Notify;
use hio_trait::{
  AsyncReadRent, AsyncReadRentVec, AsyncWriteRent, AsyncWriteRentVec, BufResult, ErrorKind, IoBuf,
  IoBufMut, IoError, IoResult, IoSliceMutRaw, IoVecBuf, IoVecBufMut,
};
use log::warn;

#[cfg(feature = "compress")]
use crate::compress::CompressCfg;
use crate::{
  error::Result,
  layer::Service,
  server::{App, CONN_TARGET},
};

pub(crate) mod conn;
pub(crate) mod head;
mod stream;

/// Grace the writer gets to flush a queued `GOAWAY` once the connection closed.
const WRITE_GRACE: Duration = Duration::from_millis(500);

/// Vector segments the prefix replay writes into in one call.
const PREFIX_VEC_CNT: usize = 8;

/// Server tuning of one HTTP/2 connection.
#[derive(Debug, Clone, Copy)]
pub(crate) struct H2Cfg {
  /// Largest accepted decoded request head.
  pub(crate) max_head_len: usize,
  /// Largest accepted field count of one head or trailer section.
  pub(crate) max_header_cnt: usize,
  /// Largest accepted request body.
  pub(crate) max_body_len: usize,
  /// Concurrent streams the server accepts.
  pub(crate) max_stream: u32,
  /// Window an orderly `GOAWAY` gives in-flight streams.
  pub(crate) drain_timeout: Duration,
  /// Per-read idle timeout, or `None` to wait indefinitely.
  pub(crate) read_timeout: Option<Duration>,
  /// Total budget from the first head byte to the complete header block.
  pub(crate) head_timeout: Duration,
  /// Total receive budget per request body.
  pub(crate) body_timeout: Duration,
  /// Stream non-empty request bodies via [`crate::ReqBody`] instead of buffering.
  pub(crate) stream_body: bool,
  /// Response compression tuning.
  #[cfg(feature = "compress")]
  pub(crate) compress: CompressCfg,
}

/// What the first bytes of a plain connection turned out to be.
pub(crate) enum Probe {
  /// The HTTP/2 connection preface was read in full.
  H2,
  /// A non-HTTP/2 connection, with the bytes already read.
  H1(LocalBufMut),
  /// The peer closed before the first byte.
  Eof,
}

/// Probes the first bytes of a plain connection for the HTTP/2 preface.
///
/// The comparison stops at the first byte that does not match, so a short
/// HTTP/1.1 request never waits for the remaining preface. Bytes read before a
/// mismatch are handed back to the caller for a prefixed hand-off. One
/// `LocalBufMut` is reused for the whole probe, so no iteration allocates or
/// copies its result a second time.
pub(crate) async fn probe_preface<I: AsyncReadRent>(io: &mut I) -> Probe {
  let mut raw = LocalBufMut::with_cap(PREFACE.len());
  let mut off = 0usize;
  while off < PREFACE.len() {
    let cap = raw.cap();
    let buf = mem::take(&mut raw);
    let (res, view) = io.read(buf.slice_mut(off..cap)).await;
    raw = view.into_inner();
    match res {
      Ok(0) => return Probe::Eof,
      Ok(cnt) => off += cnt,
      // A signal interrupted the syscall before any byte moved; the same
      // window is offered again.
      Err(err) if err.kind() == ErrorKind::Interrupted => continue,
      Err(_) => return Probe::Eof,
    }
    if raw.as_slice()[..off] != PREFACE[..off] {
      return Probe::H1(raw);
    }
  }
  Probe::H2
}

/// Transport that serves already-read bytes before the wrapped stream.
pub(crate) struct PrefixedIo<I> {
  /// Wrapped transport.
  io: I,
  /// Bytes read while probing the connection preface.
  prefix: LocalBufMut,
  /// First byte of `prefix` that was not returned yet.
  pos: usize,
}

impl<I> PrefixedIo<I> {
  /// Wraps `io` with the bytes already read from it.
  pub(crate) const fn new(io: I, prefix: LocalBufMut) -> Self {
    Self { io, prefix, pos: 0 }
  }

  /// Drops the heap prefix once every byte was handed out.
  #[inline]
  fn release_prefix(&mut self) {
    if self.pos == self.prefix.len() {
      self.prefix = LocalBufMut::new();
    }
  }
}

impl<I: AsyncReadRent> AsyncReadRent for PrefixedIo<I> {
  async fn read<B: IoBufMut>(&mut self, mut buf: B) -> BufResult<usize, B> {
    if self.pos < self.prefix.len() {
      // A zero-capacity read can never make progress; reporting it as a short
      // read would look like end of input to a frame reader, so it is rejected.
      if buf.buf_cap() == 0 {
        return (Err(IoError::new(ErrorKind::InvalidInput)), buf);
      }
      let take = (self.prefix.len() - self.pos).min(buf.buf_cap());
      // SAFETY: the copy below writes `take` bytes at the base and `set_len`
      // publishes exactly that range, so the visible prefix stays initialized.
      let dst = unsafe { buf.as_uninit() };
      // SAFETY: the destination spans `take` writable bytes and the source is
      // `take` initialized bytes of the prefix; `set_len` publishes exactly the
      // bytes just copied.
      unsafe {
        ptr::copy_nonoverlapping(
          self.prefix.as_slice()[self.pos..].as_ptr(),
          dst.as_mut_ptr().cast::<u8>(),
          take,
        );
        buf.set_len(take);
      }
      self.pos += take;
      self.release_prefix();
      return (Ok(take), buf);
    }
    self.io.read(buf).await
  }
}

impl<I: AsyncReadRentVec> AsyncReadRentVec for PrefixedIo<I> {
  async fn read_vec<B: IoVecBufMut>(&mut self, mut buf: B) -> BufResult<usize, B> {
    if self.pos >= self.prefix.len() {
      return self.io.read_vec(buf).await;
    }
    let cap = buf.total_cap();
    if cap == 0 {
      return (Err(IoError::new(ErrorKind::InvalidInput)), buf);
    }
    let want = (self.prefix.len() - self.pos).min(cap);
    // A short vector keeps its slice table on the stack. A longer one needs a
    // heap table sized to every segment, because capacity may start after the
    // first `PREFIX_VEC_CNT` zero-length entries.
    let vec_len = buf.vec_len();
    let mut slot_li = [IoSliceMutRaw::EMPTY; PREFIX_VEC_CNT];
    let mut slot_heap = Vec::new();
    let slots: &mut [IoSliceMutRaw] = if vec_len <= PREFIX_VEC_CNT {
      &mut slot_li[..vec_len]
    } else {
      slot_heap.resize(vec_len, IoSliceMutRaw::EMPTY);
      &mut slot_heap
    };
    let (raw, wrote) = buf.into_raw_mut_vec(&mut *slots);
    let mut left = want;
    for slot in slots[..wrote].iter_mut() {
      if left == 0 {
        break;
      }
      let take = left.min(slot.len);
      if take == 0 {
        continue;
      }
      // SAFETY: each slot describes a writable segment of the vector whose
      // owner token is `raw`, and the copy stays inside the segment.
      unsafe {
        ptr::copy_nonoverlapping(self.prefix.as_slice()[self.pos..].as_ptr(), slot.ptr, take);
      }
      self.pos += take;
      left -= take;
    }
    let done = want - left;
    // SAFETY: `raw` came from the `into_raw_mut_vec` call above and has not been
    // restored yet.
    buf = unsafe { B::from_raw(raw) };
    if done == 0 {
      return (Err(IoError::new(ErrorKind::InvalidInput)), buf);
    }
    // SAFETY: the first `done` bytes of the vector were initialized above and
    // `done` never exceeds its total capacity.
    unsafe { buf.set_vec_len(done) };
    self.release_prefix();
    (Ok(done), buf)
  }
}

impl<I: AsyncWriteRent> AsyncWriteRent for PrefixedIo<I> {
  async fn write<B: IoBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    self.io.write(buf).await
  }

  async fn flush(&mut self) -> IoResult<()> {
    self.io.flush().await
  }

  async fn shutdown(&mut self) -> IoResult<()> {
    self.io.shutdown().await
  }
}

impl<I: AsyncWriteRentVec> AsyncWriteRentVec for PrefixedIo<I> {
  async fn write_vec<B: IoVecBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    self.io.write_vec(buf).await
  }
}

/// Setup of one HTTP/2 connection.
pub(crate) struct ServeCfg<S, C> {
  /// Connected peer.
  pub(crate) peer: SocketAddr,
  /// Router the connection dispatches into.
  pub(crate) router: Rc<App<S, C>>,
  /// Connection tuning.
  pub(crate) cfg: H2Cfg,
  /// Shutdown latch observed by the drain task.
  pub(crate) flag: Option<ShutdownFlag>,
  /// Broadcast that wakes the drain task on a server stop.
  pub(crate) notify: Rc<Notify>,
  /// Whether the caller consumed the connection preface.
  pub(crate) prefaced: bool,
  /// Value advertised in `Alt-Svc`, when the server owns an HTTP/3 listener.
  pub(crate) alt_svc: Option<&'static str>,
}

/// Runs one HTTP/2 connection over already split halves.
///
/// `prefaced` is true when the caller consumed the connection preface, which is
/// the plaintext probe path; a TLS connection still carries the preface after
/// the handshake and is read here.
pub(crate) async fn serve<R, W, S, C>(mut rx: R, tx: W, setup: ServeCfg<S, C>) -> Result<()>
where
  R: AsyncReadRent + 'static,
  W: AsyncWriteRentVec + 'static,
  S: 'static,
  C: Service<S> + 'static,
{
  let ServeCfg {
    peer,
    router,
    cfg,
    flag,
    notify,
    prefaced,
    alt_svc,
  } = setup;
  if !prefaced {
    let ok = match timeout(cfg.head_timeout, read_preface(&mut rx)).await {
      Ok(ok) => ok,
      Err(_) => {
        warn!(
          target: CONN_TARGET,
          "h2 preface timeout peer={peer} budget_ms={}",
          cfg.head_timeout.as_millis()
        );
        false
      }
    };
    if !ok {
      return Ok(());
    }
  }
  let shared = Rc::new(conn::Shared::new(&cfg));
  let read = spawn_local(conn::read_pump(
    rx,
    Rc::clone(&shared),
    Rc::clone(&router),
    cfg,
    peer,
    alt_svc,
  ));
  let mut write = spawn_local(write_pump(tx, Rc::clone(&shared)));
  let control = spawn_local(conn::control(
    Rc::clone(&shared),
    flag,
    notify,
    cfg.drain_timeout,
  ));
  // A failed connection still owes the peer its queued `GOAWAY`, so the writer
  // is never aborted at once: it drains the queue, flushes and shuts the
  // transport down, and only a write stuck beyond the grace window is aborted.
  let closed = pin!(conn::wait_closed(Rc::clone(&shared)));
  if let Either::Right(()) = select(&mut write, closed).await {
    let _ = timeout(WRITE_GRACE, &mut write).await;
  }
  write.abort();
  read.abort();
  control.abort();
  Ok(())
}

/// Reads and validates the 24-byte connection preface.
async fn read_preface<R: AsyncReadRent>(rx: &mut R) -> bool {
  matches!(probe_preface(rx).await, Probe::H2)
}

#[cfg(test)]
#[path = "../../tests/unit/prefixed_io.rs"]
mod tests;

#[cfg(test)]
#[path = "../../tests/unit/h2_field.rs"]
mod field_test;
