//! HTTP/1.1 response connection and request encoder.
//!
//! The read window and the body state machine come from `hio_http1`; this file
//! keeps only the response-specific parts: the status-line scan, the `Connection`
//! fold and the request-head encoder.

use core::mem;
use std::time::Duration;

use hio_buf::{IoPair, LocalBuf, LocalBufMut, WriteRentExt};
use hio_http1::{BodyMode, BodyReader, H1Cfg, HeadScan};
use hio_trait::{AsyncReadRent, AsyncWriteRentVec, IoBuf};

use super::{
  encode::{HeadSpec, encode_head_spec},
  head::Head,
  scan::HeadParse,
};
use crate::{
  MAX_INFO_CNT, TXT_INFO_FLOOD,
  error::{ReqError, Result},
};

/// Largest fixed-length body collected into the connection read window.
///
/// Collecting into the window returns a zero-copy split of the block the
/// connection already owns, and the next response on the same keep-alive
/// connection reuses that block instead of allocating one of its own. A body
/// above this cap streams into an owned buffer, so an idle connection never
/// pins a read window larger than this.
const BODY_WINDOW_MAX: usize = 256 * 1024;
/// Smallest refill the owned-body fallback requests from the transport.
///
/// A body above [`BODY_WINDOW_MAX`] grows its owned buffer in steps of at least
/// this many bytes, so a small `read_chunk` does not turn it into many syscalls.
const BODY_READ_MIN: usize = 64 * 1024;

/// HTTP/1.1 connection over one borrowed-aside stream.
///
/// The connection owns the stream and the shared body reader. A caller reads
/// one head, streams the body through [`H1Conn::read_body_chunk`] and
/// [`H1Conn::consume_body`], and may then read the next head from the same
/// connection when the previous message was persistent.
pub struct H1Conn<S> {
  /// Transport.
  io: S,
  /// Read window, body framing and read timeout.
  body: BodyReader,
  /// Reusable scratch buffer for encoding outgoing request heads.
  tx_buf: LocalBufMut,
  /// Persistence of the last parsed head.
  keep_alive: bool,
}

impl<S: AsyncReadRent + AsyncWriteRentVec> H1Conn<S> {
  /// Wraps `io` with the default limits.
  #[inline]
  pub fn new(io: S) -> Self {
    Self::with_cfg(io, H1Cfg::new())
  }

  /// Wraps `io` with explicit limits.
  pub fn with_cfg(io: S, cfg: H1Cfg) -> Self {
    Self {
      io,
      body: BodyReader::new(cfg),
      tx_buf: LocalBufMut::new(),
      keep_alive: false,
    }
  }

  /// Sets the per-read idle timeout applied to subsequent transport reads.
  #[inline]
  pub const fn set_read_timeout(&mut self, timeout: Option<Duration>) {
    self.body.set_read_timeout(timeout);
  }

  /// Returns the current per-read idle timeout.
  #[inline]
  pub const fn read_timeout(&self) -> Option<Duration> {
    self.body.read_timeout()
  }

  /// Borrows the transport for an out-of-band operation.
  #[inline]
  pub fn io(&mut self) -> &mut S {
    &mut self.io
  }

  /// Borrows the transport immutably.
  #[inline]
  pub fn io_ref(&self) -> &S {
    &self.io
  }

  /// Whether the last parsed head allows another message on this connection.
  #[inline]
  pub const fn keep_alive(&self) -> bool {
    self.keep_alive
  }

  /// Framing of the current body.
  #[inline]
  pub const fn body_mode(&self) -> BodyMode {
    self.body.body_mode()
  }

  /// Reads the next response head.
  ///
  /// `is_head` states whether the request used the HEAD method, whose response
  /// never carries a body regardless of its framing fields.
  ///
  /// The future is not cancellation-safe: dropping it while a transport read is
  /// in flight poisons the read window, and every later read returns
  /// `ConnectionAborted`,
  /// so a cancelled caller must close the connection instead of reusing it.
  ///
  /// # Errors
  ///
  /// Returns [`ReqError::UnexpectedEof`] when the peer closes before the blank
  /// line, [`ReqError::FrameTooLarge`] when the head passes a configured limit,
  /// [`ReqError::Smuggling`] on ambiguous framing, and the grammar errors of
  /// the status line and the fields.
  pub async fn read_head(&mut self, is_head: bool) -> Result<Head> {
    self.body.begin_head().map_err(ReqError::H1)?;
    let cfg = self.body.cfg();
    let mut scan = HeadScan::new(
      HeadParse::new(is_head),
      cfg.max_head_len(),
      cfg.max_header_cnt(),
    );
    loop {
      let completed = scan.feed(self.body.recv().data())?;
      let Some(meta) = completed else {
        let cnt = self.body.fill(&mut self.io).await?;
        if cnt == 0 {
          return Err(ReqError::UnexpectedEof);
        }
        continue;
      };
      let raw = self.body.recv_mut().take_head(meta.head_len);
      self.body.start(meta.body);
      self.keep_alive = meta.keep_alive;
      return Ok(Head::new(raw, meta));
    }
  }

  /// Reads the next final response head, skipping 1xx interim responses.
  ///
  /// A `101 Switching Protocols` head is surfaced instead of skipped because
  /// the caller has to leave HTTP/1.1 framing after it.
  ///
  /// A dropped future poisons the read window like [`H1Conn::read_head`] and
  /// forces the connection to be closed.
  pub async fn read_final_head(&mut self, is_head: bool) -> Result<Head> {
    let mut info_cnt = 0usize;
    loop {
      let head = self.read_head(is_head).await?;
      if head.status() == 101 || !(100..200).contains(&head.status()) {
        return Ok(head);
      }
      info_cnt += 1;
      if info_cnt > MAX_INFO_CNT {
        return Err(ReqError::H1(TXT_INFO_FLOOD));
      }
    }
  }

  /// Returns a view of the next body bytes, or `None` once the body ended.
  ///
  /// The view borrows the pre-read window, so the caller must hand the byte
  /// count to [`H1Conn::consume_body`] before the next call. A chunked body
  /// yields one chunk at a time and never crosses a chunk boundary.
  ///
  /// The future is not cancellation-safe: dropping it while a transport read is
  /// in flight poisons the read window, and every later read returns
  /// `ConnectionAborted`,
  /// so a cancelled caller must close the connection instead of reusing it.
  ///
  /// # Errors
  ///
  /// Returns [`ReqError::UnexpectedEof`] when a framed body ends early,
  /// [`ReqError::H1`] on a malformed chunk, and [`ReqError::FrameTooLarge`] when
  /// a chunk-size line or the trailer section passes its limit.
  pub async fn read_body_chunk(&mut self) -> Result<Option<&[u8]>> {
    Ok(self.body.read_body_chunk(&mut self.io).await?)
  }

  /// Retires `cnt` bytes returned by [`H1Conn::read_body_chunk`].
  ///
  /// `cnt` never exceeds the bytes of the last body view, so it is applied
  /// without another clamp.
  pub fn consume_body(&mut self, cnt: usize) {
    self.body.consume(cnt);
  }

  /// Collects a fixed-length or empty body directly into one owned buffer.
  ///
  /// When the pre-read window already holds every remaining byte, the slice is
  /// split zero-copy. A body up to [`BODY_WINDOW_MAX`] otherwise fills the same
  /// window, which keeps the returned split zero-copy and lets the next response
  /// reuse the block. A larger body grows as it arrives, so a peer that
  /// advertises a huge `Content-Length` but sends little cannot force a large
  /// allocation. Returns `Ok(None)` for chunked or EOF-framed bodies so the
  /// caller falls back to streaming collection.
  pub(crate) async fn try_take_body_buf(&mut self) -> Result<Option<LocalBuf>> {
    match self.body.body_mode() {
      BodyMode::Empty | BodyMode::Length(_) => {
        let alloc_min = self.body.cfg().read_chunk().max(BODY_READ_MIN);
        Ok(Some(
          self
            .body
            .take_length_body(&mut self.io, u32::MAX as u64, BODY_WINDOW_MAX, alloc_min)
            .await?,
        ))
      }
      BodyMode::Chunked | BodyMode::Eof => Ok(None),
    }
  }

  /// Encodes one request head directly into the reusable scratch buffer, sends
  /// it in full, and flushes the transport.
  pub(crate) async fn send_head_with<'a, I>(&mut self, spec: HeadSpec<'a, I>) -> Result<()>
  where
    I: IntoIterator<Item = (&'a str, &'a str)>,
  {
    let mut buf = mem::take(&mut self.tx_buf);
    buf.clear();
    if let Err(err) = encode_head_spec(&mut buf, spec) {
      self.tx_buf = buf;
      return Err(err);
    }
    let (res, buf) = self.io.write_all(buf).await;
    self.tx_buf = buf;
    res?;
    self.io.flush().await?;
    Ok(())
  }

  /// Encodes one request head directly into the reusable scratch buffer, writes
  /// head + body as a single scatter pair, and flushes the transport.
  pub(crate) async fn send_request_with<'a, I, B: IoBuf>(
    &mut self,
    spec: HeadSpec<'a, I>,
    body: B,
  ) -> Result<()>
  where
    I: IntoIterator<Item = (&'a str, &'a str)>,
  {
    let mut buf = mem::take(&mut self.tx_buf);
    buf.clear();
    if let Err(err) = encode_head_spec(&mut buf, spec) {
      self.tx_buf = buf;
      return Err(err);
    }
    let (res, _, pair) = self.io.write_vec_all(IoPair::new(buf, body)).await;
    self.tx_buf = pair.into_inner().0;
    res?;
    self.io.flush().await?;
    Ok(())
  }
}
