//! Non-copying read window shared by the client and server connections.

use core::mem;
use std::time::Duration;

use hio_buf::{IoBufMutExt, LocalBuf, LocalBufMut};
use hio_exec::timeout as exec_timeout;
use hio_trait::{AsyncReadRent, ErrorKind, IoBufMut, IoError};

use crate::FrameErr;

/// Text of a stream that reports progress without publishing it.
const TXT_LEN_CHANGED: &str = "stream did not publish the bytes it read";
/// Text of a read window that no slice can address.
const TXT_READ_WINDOW: &str = "read window exceeds the addressable slice range";

/// Reads once from `io` into `buf[start..end]`.
pub(crate) async fn read_into<S: AsyncReadRent>(
  io: &mut S,
  buf: &mut LocalBufMut,
  start: usize,
  end: usize,
  read_timeout: Option<Duration>,
) -> Result<usize, FrameErr> {
  loop {
    let owned = mem::take(buf);
    let slice = owned
      .try_slice_mut(start..end)
      .map_err(|err| FrameErr::Io(err.into()))?;
    let (res, view) = match read_timeout {
      None => io.read(slice).await,
      Some(dur) => match exec_timeout(dur, io.read(slice)).await {
        Ok(pair) => pair,
        Err(_) => return Err(FrameErr::Timeout),
      },
    };
    *buf = view.into_inner();
    match res {
      Ok(cnt) => {
        if buf.len() < start + cnt {
          return Err(FrameErr::Protocol(TXT_LEN_CHANGED));
        }
        return Ok(cnt);
      }
      Err(err) if err.kind() == ErrorKind::Interrupted => {}
      Err(err) => return Err(FrameErr::Io(err)),
    }
  }
}

/// Read window that keeps consumed bytes out of the way without copying them.
///
/// `pos` marks the first unconsumed byte. The window is only compacted when a
/// body read needs room and an earlier prefix was already retired, so a
/// keep-alive message keeps the bytes a previous read brought in.
pub struct Recv {
  /// Backing read buffer.
  buf: LocalBufMut,
  /// First unconsumed byte.
  pos: usize,
  /// Whether the transport reported end of input.
  eof: bool,
  /// Whether a dropped read future left the window unusable.
  poisoned: bool,
}

impl Recv {
  /// Creates an empty window.
  #[inline]
  pub const fn new() -> Self {
    Self {
      buf: LocalBufMut::new(),
      pos: 0,
      eof: false,
      poisoned: false,
    }
  }

  /// Unconsumed bytes.
  #[inline]
  pub fn data(&self) -> &[u8] {
    &self.buf.as_slice()[self.pos..]
  }

  /// Unconsumed byte count.
  #[inline]
  pub fn avail(&self) -> usize {
    self.buf.len() - self.pos
  }

  /// Whether the transport reported end of input.
  #[inline]
  pub const fn eof(&self) -> bool {
    self.eof
  }

  /// Records end of input observed by a direct transport read.
  #[inline]
  pub fn mark_eof(&mut self) {
    self.eof = true;
  }

  /// Retires `cnt` bytes from the front.
  pub fn consume(&mut self, cnt: usize) {
    self.pos = self.pos.saturating_add(cnt.min(self.avail()));
    if self.pos >= self.buf.len() {
      self.buf.clear();
      self.pos = 0;
    }
  }

  /// Moves the unconsumed prefix to the front of the window.
  pub fn compact(&mut self) {
    let len = self.buf.len();
    if self.pos == 0 {
      return;
    }
    if self.pos >= len {
      self.buf.clear();
      self.pos = 0;
      return;
    }
    self.buf.as_mut_slice().copy_within(self.pos..len, 0);
    // SAFETY: `copy_within` initialized the prefix `0..len - pos`, and the
    // retired suffix stays inside the allocation but is no longer visible.
    unsafe { self.buf.set_len(len - self.pos) };
    self.pos = 0;
  }

  /// Reads one chunk into the end of the window.
  ///
  /// The prefix, including the consumed bytes, and therefore every offset
  /// relative to [`Recv::data`], stays in place across a growth. `Ok(0)` means
  /// the stream reached its end.
  ///
  /// The future is not cancellation-safe: dropping it, or letting its internal
  /// read timeout expire, while the transport read is in flight loses the
  /// window, poisons this receiver, and makes every later call return
  /// [`ErrorKind::ConnectionAborted`]. The caller must close the connection
  /// instead of reusing it.
  pub async fn fill<S: AsyncReadRent>(
    &mut self,
    io: &mut S,
    min_free: usize,
    read_timeout: Option<Duration>,
  ) -> Result<usize, FrameErr> {
    if self.poisoned {
      return Err(FrameErr::Io(IoError::new(ErrorKind::ConnectionAborted)));
    }
    if self.buf.buf_cap() - self.buf.len() < min_free {
      self.buf.reserve(min_free);
    }
    let cap = self.buf.buf_cap();
    let start = self.buf.len();
    if cap > u32::MAX as usize {
      return Err(FrameErr::Protocol(TXT_READ_WINDOW));
    }
    let pos = self.pos;
    let mut buf = mem::take(&mut self.buf);
    // The transport read owns the window, so a dropped future loses it. Zero
    // the cursor and poison the window first; only a returned future restores
    // both.
    self.pos = 0;
    self.poisoned = true;
    let res = read_into(io, &mut buf, start, cap, read_timeout).await;
    self.buf = buf;
    // A timeout drops the in-flight read together with the window it borrowed,
    // exactly like a dropped caller, so only an I/O error can return the window
    // intact.
    self.poisoned = matches!(res, Err(FrameErr::Timeout));
    self.pos = pos;
    match res {
      Ok(cnt) => {
        if cnt == 0 {
          self.eof = true;
        }
        Ok(cnt)
      }
      Err(err) => {
        // An I/O error or timeout may return an empty window, so the restored
        // cursor is clamped to its length.
        self.pos = self.pos.min(self.buf.len());
        Err(err)
      }
    }
  }

  /// Freezes the first `self.pos` retired bytes and then the head.
  ///
  /// The head shares the read block without a copy; the mutable window keeps
  /// the bytes that follow, which may already hold the body or the next
  /// pipelined message.
  pub fn take_head(&mut self, len: usize) -> LocalBuf {
    if self.pos > 0 {
      drop(self.buf.split_to_frozen(self.pos));
      self.pos = 0;
    }
    self.buf.split_to_frozen(len)
  }

  /// Returns up to `left` body bytes, filling the window when it is empty.
  pub async fn body_view<'a, S: AsyncReadRent>(
    &'a mut self,
    io: &mut S,
    left: u64,
    read_chunk: usize,
    read_timeout: Option<Duration>,
  ) -> Result<&'a [u8], FrameErr> {
    if self.avail() == 0 {
      self.compact();
      self.fill(io, read_chunk, read_timeout).await?;
    }
    if self.avail() == 0 {
      return Err(FrameErr::UnexpectedEof);
    }
    // `left` is a wire-length u64 that can exceed a 32-bit `usize`; compare in
    // `u64` so the clamped value is at most `avail`, which always fits.
    let take = left.min(self.avail() as u64) as usize;
    Ok(&self.data()[..take])
  }
}

impl Default for Recv {
  #[inline]
  fn default() -> Self {
    Self::new()
  }
}
