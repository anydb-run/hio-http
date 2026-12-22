//! Frame reading over a QUIC receive stream.
//!
//! `QuicRecvStream::recv` returns only the bytes the caller offered, so a frame
//! header of several variable-length integers would otherwise cost one receive
//! per byte. One reusable buffer holds the bytes of a receive, and every header
//! and payload read drains it first. A clean end of stream between frames is
//! `None`; an end inside a frame is an `H3_FRAME_ERROR`. An optional read
//! timeout bounds every individual receive.

use core::time::Duration;

use hio_buf::LocalBuf;
use hio_exec::timeout;
use hio_quic::QuicRecvStream;

use crate::{
  code,
  error::{Error, Result},
};

/// Unidirectional stream type of the control stream.
pub const STREAM_CONTROL: u64 = 0x00;
/// Unidirectional stream type of a server push stream.
pub const STREAM_PUSH: u64 = 0x01;
/// Unidirectional stream type of the QPACK encoder stream.
pub const STREAM_QPACK_ENCODER: u64 = 0x02;
/// Unidirectional stream type of the QPACK decoder stream.
pub const STREAM_QPACK_DECODER: u64 = 0x03;

/// Size of the reusable receive buffer.
const READ_CHUNK: usize = 8 * 1024;

/// Header of one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHead {
  /// Frame type.
  pub ty: u64,
  /// Payload length.
  pub len: u64,
}

/// Reads frames from one QUIC receive stream.
pub struct FrameReader {
  /// Receive half.
  recv: QuicRecvStream,
  /// Per-receive timeout, or `None` to wait indefinitely.
  read_timeout: Option<Duration>,
  /// Reused receive buffer, grown to `READ_CHUNK` on first fill.
  buf: Vec<u8>,
  /// Reusable chunk buffer of `read_some`, kept across calls.
  ///
  /// The length is the grown capacity, so a chunk below it neither allocates
  /// nor zero-fills; only the visible prefix is returned.
  scratch: Vec<u8>,
  /// First unread byte of `buf`.
  pos: usize,
  /// End of the bytes currently valid in `buf`.
  filled: usize,
}

impl FrameReader {
  /// Wraps `recv` with an optional per-read timeout.
  #[inline]
  pub const fn new(recv: QuicRecvStream, read_timeout: Option<Duration>) -> Self {
    Self {
      recv,
      read_timeout,
      buf: Vec::new(),
      scratch: Vec::new(),
      pos: 0,
      filled: 0,
    }
  }

  /// Receive half, for a caller that needs `STOP_SENDING`.
  #[inline]
  pub const fn recv(&self) -> &QuicRecvStream {
    &self.recv
  }

  /// Drops the per-receive timeout once the stream may stay silent forever.
  ///
  /// An established control or QPACK stream carries frames only when the peer
  /// has something to say, so the handshake bound must not survive into the
  /// steady state. Buffered bytes and the read position are untouched.
  #[inline]
  pub fn clear_read_timeout(&mut self) {
    self.read_timeout = None;
  }

  /// Reads one frame header, or `None` on a clean end of stream.
  ///
  /// # Errors
  ///
  /// Rejects a stream that ends inside the variable-length type or length.
  pub async fn next_head(&mut self) -> Result<Option<FrameHead>> {
    let Some(first) = self.read_u8().await? else {
      return Ok(None);
    };
    let ty = self.read_var_first(first).await?;
    let first = self
      .read_u8()
      .await?
      .ok_or(Error::h3(code::H3_FRAME_ERROR, "truncated frame length"))?;
    let len = self.read_var_first(first).await?;
    Ok(Some(FrameHead { ty, len }))
  }

  /// Reads one variable-length integer, or `None` on a clean end of stream.
  ///
  /// A stream that ends before its first byte carries no value and is ignored
  /// by the caller; an end in the middle of the integer is a frame error.
  pub async fn read_var(&mut self) -> Result<Option<u64>> {
    let Some(first) = self.read_u8().await? else {
      return Ok(None);
    };
    Ok(Some(self.read_var_first(first).await?))
  }

  /// Reads exactly `len` payload bytes.
  pub async fn read_vec(&mut self, len: usize) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(len.min(64 * 1024));
    let cached = (self.filled - self.pos).min(len);
    out.extend_from_slice(&self.buf[self.pos..self.pos + cached]);
    self.pos += cached;
    if out.len() < len {
      // Receive the rest straight into the result, so the payload crosses one
      // copy instead of passing through the header buffer.
      out.resize(len, 0);
      let mut got = cached;
      while got < len {
        let n = recv_into(&self.recv, self.read_timeout, &mut out[got..]).await?;
        if n == 0 {
          return Err(Error::h3(code::H3_FRAME_ERROR, "truncated payload"));
        }
        got += n;
      }
    }
    Ok(out)
  }

  /// Reads exactly `len` payload bytes into a shared buffer.
  ///
  /// A payload above the inline capacity adopts the receive vector without a
  /// second copy, so a HEADERS block can back zero-copy field strings.
  pub async fn read_buf(&mut self, len: usize) -> Result<LocalBuf> {
    Ok(LocalBuf::from_vec(self.read_vec(len).await?))
  }

  /// Reads up to `max` payload bytes.
  ///
  /// Bytes already cached after the last frame header return at once, so a
  /// payload the caller had buffered never waits for the peer. Returns an empty
  /// slice at a clean end of stream. The slice borrows the reader, so a caller
  /// consumes it before the next read.
  pub async fn read_some(&mut self, max: usize) -> Result<&[u8]> {
    let cached = (self.filled - self.pos).min(max);
    if cached > 0 {
      let start = self.pos;
      self.pos += cached;
      return Ok(&self.buf[start..start + cached]);
    }
    // The header buffer is empty, so receive into the reusable chunk buffer.
    // Zero-fill only when it grows: a shorter chunk reuses the existing bytes
    // and only `n` of them are visible to the caller.
    if self.scratch.len() < max {
      self.scratch.resize(max, 0);
    }
    let n = recv_into(&self.recv, self.read_timeout, &mut self.scratch[..max]).await?;
    Ok(&self.scratch[..n])
  }

  /// Reads one byte, or `None` at a clean end of stream.
  async fn read_u8(&mut self) -> Result<Option<u8>> {
    if self.pos == self.filled && self.fill().await? == 0 {
      return Ok(None);
    }
    let byte = self.buf[self.pos];
    self.pos += 1;
    Ok(Some(byte))
  }

  /// Refills the buffer, returning the bytes received or 0 at end of stream.
  async fn fill(&mut self) -> Result<usize> {
    self.buf.resize(READ_CHUNK, 0);
    let cnt = recv_into(&self.recv, self.read_timeout, &mut self.buf).await?;
    self.pos = 0;
    self.filled = cnt;
    Ok(cnt)
  }

  /// Completes a variable-length integer whose first byte was read.
  async fn read_var_first(&mut self, first: u8) -> Result<u64> {
    let width = 1usize << (first >> 6);
    let mut val = u64::from(first & 0x3f);
    for _ in 1..width {
      let byte = self
        .read_u8()
        .await?
        .ok_or(Error::h3(code::H3_FRAME_ERROR, "truncated varint"))?;
      val = (val << 8) | u64::from(byte);
    }
    Ok(val)
  }
}

/// Receives into `buf`, honoring the read timeout.
async fn recv_into(
  recv: &QuicRecvStream,
  read_timeout: Option<Duration>,
  buf: &mut [u8],
) -> Result<usize> {
  match read_timeout {
    None => Ok(recv.recv(buf).await?),
    Some(dur) => match timeout(dur, recv.recv(buf)).await {
      Ok(res) => Ok(res?),
      Err(_) => Err(Error::h3(code::H3_INTERNAL_ERROR, "read timeout")),
    },
  }
}
