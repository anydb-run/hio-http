//! Connection read state shared by the client and server connections.
//!
//! A head parser is direction-specific, but everything that follows it is not:
//! the pre-read window, the body framing, the chunked decoder, the read timeout
//! and the retire/refill transitions are the same state machine in both
//! directions. [`BodyReader`] owns exactly that state so a flow-control or
//! timeout fix lands once, while each connection keeps its own start-line
//! parser and its own whole-body collection policy.

use std::time::Duration;

use hio_buf::{LocalBuf, LocalBufMut};
use hio_http_base::grammar::DEFAULT_MAX_FIELD_CNT;
use hio_trait::AsyncReadRent;

use crate::{
  FrameErr, Recv,
  chunk::{ChunkCfg, ChunkDecoder},
  recv::read_into,
};

/// Default ceiling of one message head, trailer section included.
pub const DEFAULT_MAX_HEAD_LEN: usize = 64 * 1024;
/// Default read size requested from the transport.
pub(crate) const DEFAULT_READ_CHUNK: usize = 8 * 1024;

/// Text of a new head requested before the previous body was drained.
const TXT_BODY_NOT_DRAINED: &str = "previous body was not drained";

/// Framing of the body that follows a head.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyMode {
  /// No body follows.
  Empty,
  /// Exactly the given number of bytes follow.
  Length(u64),
  /// A `Transfer-Encoding: chunked` body follows.
  Chunked,
  /// The body lasts until the peer closes the stream.
  Eof,
}

/// Parser limits of one connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct H1Cfg {
  /// Largest accepted message head, trailer section included.
  max_head_len: usize,
  /// Largest accepted field count of one head or trailer section.
  max_header_cnt: usize,
  /// Bytes requested from the transport per read.
  read_chunk: usize,
}

impl H1Cfg {
  /// Limits with the crate defaults.
  #[inline]
  pub const fn new() -> Self {
    Self {
      max_head_len: DEFAULT_MAX_HEAD_LEN,
      max_header_cnt: DEFAULT_MAX_FIELD_CNT,
      read_chunk: DEFAULT_READ_CHUNK,
    }
  }

  /// Replaces the head-size ceiling.
  #[inline]
  pub const fn with_max_head_len(mut self, len: usize) -> Self {
    self.max_head_len = len;
    self
  }

  /// Replaces the field-count ceiling.
  #[inline]
  pub const fn with_max_header_cnt(mut self, cnt: usize) -> Self {
    self.max_header_cnt = cnt;
    self
  }

  /// Replaces the read size; zero is promoted to one byte so a read never
  /// reports a false end of input.
  #[inline]
  pub const fn with_read_chunk(mut self, len: usize) -> Self {
    self.read_chunk = if len == 0 { 1 } else { len };
    self
  }

  /// Largest accepted message head.
  #[inline]
  pub const fn max_head_len(&self) -> usize {
    self.max_head_len
  }

  /// Largest accepted field count.
  #[inline]
  pub const fn max_header_cnt(&self) -> usize {
    self.max_header_cnt
  }

  /// Bytes requested from the transport per read.
  #[inline]
  pub const fn read_chunk(&self) -> usize {
    self.read_chunk
  }
}

impl Default for H1Cfg {
  #[inline]
  fn default() -> Self {
    Self::new()
  }
}

/// Body framing and read window of one HTTP/1.1 connection.
///
/// The struct owns the bytes a head parser leaves behind, so a connection keeps
/// only its transport, its direction-specific head parser and its persistence
/// flag next to it.
pub struct BodyReader {
  /// Pre-read window.
  recv: Recv,
  /// Parser limits.
  cfg: H1Cfg,
  /// Framing of the current body.
  mode: BodyMode,
  /// Bytes left in a fixed-length body.
  rem: u64,
  /// Chunked decoder state.
  chunk: ChunkDecoder,
  /// Per-read idle timeout for transport reads, `None` waits indefinitely.
  read_timeout: Option<Duration>,
}

impl BodyReader {
  /// Creates a reader with explicit limits and an empty body.
  #[inline]
  pub fn new(cfg: H1Cfg) -> Self {
    Self {
      recv: Recv::new(),
      cfg,
      mode: BodyMode::Empty,
      rem: 0,
      chunk: ChunkDecoder::new(),
      read_timeout: None,
    }
  }

  /// Sets the per-read idle timeout applied to subsequent transport reads.
  #[inline]
  pub const fn set_read_timeout(&mut self, timeout: Option<Duration>) {
    self.read_timeout = timeout;
  }

  /// Returns the current per-read idle timeout.
  #[inline]
  pub const fn read_timeout(&self) -> Option<Duration> {
    self.read_timeout
  }

  /// Parser limits of the connection.
  #[inline]
  pub const fn cfg(&self) -> H1Cfg {
    self.cfg
  }

  /// Framing of the current body.
  #[inline]
  pub const fn body_mode(&self) -> BodyMode {
    self.mode
  }

  /// Borrows the read window for a head scan.
  #[inline]
  pub fn recv(&self) -> &Recv {
    &self.recv
  }

  /// Borrows the read window mutably, so a head scan can split off the head.
  #[inline]
  pub fn recv_mut(&mut self) -> &mut Recv {
    &mut self.recv
  }

  /// Arms the reader for a head that was just parsed.
  ///
  /// Resets the fixed-length counter and starts the chunked decoder for a
  /// chunked body, so both directions enter the body from the same state.
  #[inline]
  pub fn start(&mut self, mode: BodyMode) {
    self.mode = mode;
    self.rem = match mode {
      BodyMode::Length(len) => len,
      _ => 0,
    };
    if mode == BodyMode::Chunked {
      self.chunk.start_chunked();
    }
  }

  /// Rejects a head read that would abandon an undrained body.
  ///
  /// On success the reader is ready for the next head scan.
  ///
  /// # Errors
  ///
  /// Returns the text of the undrained-body error when the previous body still
  /// owes bytes; the connection maps it onto its own error vocabulary.
  #[inline]
  pub fn begin_head(&mut self) -> Result<(), &'static str> {
    if self.mode != BodyMode::Empty {
      return Err(TXT_BODY_NOT_DRAINED);
    }
    self.rem = 0;
    self.chunk.reset();
    Ok(())
  }

  /// Returns a view of the next body bytes, or `None` once the body ended.
  ///
  /// The view borrows the pre-read window, so the caller must hand the byte
  /// count to [`BodyReader::consume`] before the next call. A chunked body
  /// yields one chunk at a time and never crosses a chunk boundary.
  ///
  /// # Errors
  ///
  /// Returns [`FrameErr::UnexpectedEof`] when a framed body ends early,
  /// [`FrameErr::Protocol`] on a malformed chunk, and [`FrameErr::TooLarge`]
  /// when a chunk-size line or the trailer section passes its limit.
  pub async fn read_body_chunk<S: AsyncReadRent>(
    &mut self,
    io: &mut S,
  ) -> Result<Option<&[u8]>, FrameErr> {
    match self.mode {
      BodyMode::Empty => Ok(None),
      BodyMode::Length(_) => {
        if self.rem == 0 {
          self.mode = BodyMode::Empty;
          return Ok(None);
        }
        Ok(Some(
          self
            .recv
            .body_view(io, self.rem, self.cfg.read_chunk, self.read_timeout)
            .await?,
        ))
      }
      BodyMode::Eof => {
        if self.recv.avail() == 0 {
          if self.recv.eof() {
            self.mode = BodyMode::Empty;
            return Ok(None);
          }
          self.fill(io).await?;
          if self.recv.avail() == 0 {
            self.mode = BodyMode::Empty;
            return Ok(None);
          }
        }
        Ok(Some(self.recv.data()))
      }
      BodyMode::Chunked => {
        let cfg = self.chunk_cfg();
        let chunk = self.chunk.next_chunk(&mut self.recv, io, cfg).await?;
        if chunk.is_none() {
          self.mode = BodyMode::Empty;
        }
        Ok(chunk)
      }
    }
  }

  /// Retires `cnt` bytes returned by [`BodyReader::read_body_chunk`].
  ///
  /// `cnt` never exceeds the bytes of the last view, so it is applied without
  /// another clamp.
  pub fn consume(&mut self, cnt: usize) {
    self.recv.consume(cnt);
    match self.mode {
      BodyMode::Length(_) => {
        self.rem = self.rem.saturating_sub(cnt as u64);
        if self.rem == 0 {
          self.mode = BodyMode::Empty;
        }
      }
      BodyMode::Chunked => self.chunk.consume(cnt as u64),
      _ => {}
    }
  }

  /// Collects a fixed-length or empty body into one buffer.
  ///
  /// `max_len` bounds the body, `window_max` is the largest body that is
  /// collected through the connection read window (zero disables the window
  /// path), and `alloc_min` is the smallest owned block growth.
  ///
  /// When the read window already holds every remaining byte, the slice is
  /// split zero-copy. A body up to `window_max` otherwise fills the same
  /// window, which keeps the returned split zero-copy and lets the next
  /// keep-alive message reuse the block. A larger body grows as it arrives, so
  /// a peer that advertises a huge `Content-Length` but sends little cannot
  /// force a large allocation.
  ///
  /// # Errors
  ///
  /// Returns [`FrameErr::TooLarge`] when the body passes `max_len` and
  /// [`FrameErr::UnexpectedEof`] when the peer closes early.
  pub async fn take_length_body<S: AsyncReadRent>(
    &mut self,
    io: &mut S,
    max_len: u64,
    window_max: usize,
    alloc_min: usize,
  ) -> Result<LocalBuf, FrameErr> {
    if self.rem == 0 {
      self.mode = BodyMode::Empty;
      return Ok(LocalBuf::new());
    }
    if self.rem > max_len {
      return Err(FrameErr::TooLarge);
    }
    let rem = self.rem as usize;
    if self.recv.avail() < rem && rem <= window_max {
      while self.recv.avail() < rem {
        let need = rem - self.recv.avail();
        if self.recv.fill(io, need, self.read_timeout).await? == 0 {
          self.recv.mark_eof();
          return Err(FrameErr::UnexpectedEof);
        }
      }
    }
    if self.recv.avail() >= rem {
      let frozen = self.recv.take_head(rem);
      self.rem = 0;
      self.mode = BodyMode::Empty;
      return Ok(frozen);
    }
    let mut out = LocalBufMut::with_cap(rem.min(alloc_min));
    let avail = self.recv.avail();
    if avail > 0 {
      out.put_slice(self.recv.data());
      self.recv.consume(avail);
      self.rem -= avail as u64;
    }
    while self.rem > 0 {
      if out.remaining_mut() == 0 {
        let need = (self.rem as usize).min(alloc_min.max(1));
        out.reserve(need);
      }
      let start = out.len();
      let want = (self.rem as usize).min(out.remaining_mut());
      let end = start + want;
      let cnt = read_into(io, &mut out, start, end, self.read_timeout).await?;
      if cnt == 0 {
        self.recv.mark_eof();
        return Err(FrameErr::UnexpectedEof);
      }
      self.rem -= cnt as u64;
    }
    self.mode = BodyMode::Empty;
    Ok(out.freeze())
  }

  /// Fills the read window once.
  ///
  /// A head read never compacts, so the line cursor of the scan stays valid
  /// while the head spans several reads.
  pub async fn fill<S: AsyncReadRent>(&mut self, io: &mut S) -> Result<usize, FrameErr> {
    self
      .recv
      .fill(io, self.cfg.read_chunk, self.read_timeout)
      .await
  }

  /// Chunk-decoder limits derived from the connection limits and timeout.
  #[inline]
  const fn chunk_cfg(&self) -> ChunkCfg {
    ChunkCfg {
      max_head_len: self.cfg.max_head_len,
      max_header_cnt: self.cfg.max_header_cnt,
      read_chunk: self.cfg.read_chunk,
      read_timeout: self.read_timeout,
    }
  }
}
