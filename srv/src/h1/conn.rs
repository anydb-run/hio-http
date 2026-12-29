//! HTTP/1.1 request connection and whole-body collection.
//!
//! The read window and the body state machine come from `hio_http1`; this file
//! keeps only the request-specific parts: the request-line scan, the `Host`
//! check and the body-size cap.

use std::time::Duration;

use hio_buf::{LocalBuf, LocalBufMut};
use hio_exec::{Deadline, timeout_at as exec_timeout_at, try_now_ns};
use hio_http1::{BodyMode, BodyReader, FrameErr, H1Cfg, HeadScan};
use hio_trait::{AsyncReadRent, AsyncWriteRentVec};

use super::{RequestHead, scan};
use crate::{
  error::{Result, SrvError},
  server::{DEFAULT_HEAD_TIMEOUT, dur_to_ns},
};

/// Smallest owned block the fixed-length body fallback allocates up front.
const BODY_ALLOC_MIN: usize = 64 * 1024;

/// HTTP/1.1 connection over one stream.
///
/// The connection owns the shared body reader. A caller reads one head, drains
/// or collects the body, and may then read the next head from the same
/// connection when the previous request was persistent.
pub struct H1Conn<S> {
  /// Transport.
  io: S,
  /// Read window, body framing and read timeout.
  body: BodyReader,
  /// Total budget from the first head byte to the complete head.
  head_timeout: Duration,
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
      head_timeout: DEFAULT_HEAD_TIMEOUT,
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

  /// Sets the total budget for receiving one complete head.
  #[inline]
  pub const fn set_head_timeout(&mut self, timeout: Duration) {
    self.head_timeout = timeout;
  }

  /// Borrows the transport for a response write or an out-of-band operation.
  #[inline]
  pub fn io_mut(&mut self) -> &mut S {
    &mut self.io
  }

  /// Borrows the transport immutably.
  #[inline]
  pub fn io_ref(&self) -> &S {
    &self.io
  }

  /// Whether the last parsed head allows another request on this connection.
  #[inline]
  pub const fn keep_alive(&self) -> bool {
    self.keep_alive
  }

  /// Framing of the current body.
  #[inline]
  pub const fn body_mode(&self) -> BodyMode {
    self.body.body_mode()
  }

  /// Reads the next request head.
  ///
  /// The future is not cancellation-safe: dropping it while a transport read is
  /// in flight poisons the read window, and every later read returns
  /// `ConnectionAborted`,
  /// so a cancelled caller must close the connection instead of reusing it.
  ///
  /// # Errors
  ///
  /// Returns [`SrvError::UnexpectedEof`] when the peer closes before the blank
  /// line, [`SrvError::HeadTooLarge`] when the head passes a configured limit,
  /// and [`SrvError::BadRequest`] on ambiguous framing or a grammar violation.
  pub async fn read_head(&mut self) -> Result<RequestHead> {
    self.body.begin_head().map_err(SrvError::BadRequest)?;
    let cfg = self.body.cfg();
    let mut scan = HeadScan::new(
      scan::HeadParse::new(),
      cfg.max_head_len(),
      cfg.max_header_cnt(),
    );
    let mut head_deadline: Option<u64> = None;
    loop {
      let completed = scan.feed(self.body.recv().data())?;
      let Some(meta) = completed else {
        // Idle waiting before the first head byte stays under the per-read
        // timeout; once a byte arrived, the remaining budget caps the whole
        // head regardless of how many reads it takes.
        if head_deadline.is_none()
          && !self.body.recv().data().is_empty()
          && let Ok(now) = try_now_ns()
        {
          // No executor means a pure synchronous read: no clock to arm.
          head_deadline = Some(now.saturating_add(dur_to_ns(self.head_timeout)));
        }
        let cnt = match head_deadline {
          Some(deadline) => {
            let now = try_now_ns().map_err(|err| SrvError::Io(err.into()))?;
            // An elapsed budget fails before the read, so a buffered socket
            // cannot serve one more round after the deadline.
            if now >= deadline {
              return Err(SrvError::Timeout);
            }
            match exec_timeout_at(Deadline::Ns(deadline), self.body.fill(&mut self.io)).await {
              Ok(res) => res?,
              Err(_) => return Err(SrvError::Timeout),
            }
          }
          None => self.body.fill(&mut self.io).await?,
        };
        if cnt == 0 {
          return Err(SrvError::UnexpectedEof);
        }
        continue;
      };
      let raw = self.body.recv_mut().take_head(meta.head_len);
      self.body.start(meta.body);
      self.keep_alive = meta.keep_alive;
      return Ok(RequestHead::new(raw, meta));
    }
  }

  /// Reads the whole request body into one owned buffer.
  ///
  /// A fixed-length body that already sits in the pre-read window is split
  /// zero-copy. A chunked body is decoded in place and copied into the result
  /// once. `max_len` bounds the decoded body; a larger body is rejected before
  /// its allocation can exhaust memory.
  ///
  /// # Errors
  ///
  /// Returns [`SrvError::BodyTooLarge`] when the body passes `max_len`,
  /// [`SrvError::UnexpectedEof`] on a short body, and
  /// [`SrvError::BadRequest`] on a malformed chunked body.
  pub async fn read_body(&mut self, max_len: usize) -> Result<LocalBuf> {
    match self.body.body_mode() {
      BodyMode::Empty => Ok(LocalBuf::new()),
      BodyMode::Length(_) => self
        .body
        .take_length_body(&mut self.io, max_len as u64, 0, BODY_ALLOC_MIN)
        .await
        .map_err(body_err),
      BodyMode::Chunked => {
        let mut out = LocalBufMut::new();
        loop {
          let cnt = {
            let Some(chunk) = self.read_body_chunk().await? else {
              break;
            };
            let cnt = chunk.len();
            if cnt > max_len.saturating_sub(out.len()) {
              return Err(SrvError::BodyTooLarge);
            }
            out.put_slice(chunk);
            cnt
          };
          self.consume_body(cnt);
        }
        Ok(out.freeze())
      }
      // A request head never frames its body by stream end.
      BodyMode::Eof => Err(SrvError::BadRequest(
        "unsupported EOF-delimited request body",
      )),
    }
  }

  /// Returns a view of the next body bytes, or `None` once the body ended.
  ///
  /// A chunked body yields one chunk at a time and never crosses a chunk
  /// boundary. The caller must hand the byte count to [`Self::consume_body`]
  /// before the next call.
  ///
  /// # Errors
  ///
  /// Returns [`SrvError::UnexpectedEof`] when a framed body ends early and
  /// [`SrvError::BadRequest`] on a malformed chunk.
  pub async fn read_body_chunk(&mut self) -> Result<Option<&[u8]>> {
    Ok(self.body.read_body_chunk(&mut self.io).await?)
  }

  /// Retires `cnt` bytes returned by [`Self::read_body_chunk`].
  ///
  /// `cnt` never exceeds the bytes of the last body view, so it is applied
  /// without another clamp.
  pub fn consume_body(&mut self, cnt: usize) {
    self.body.consume(cnt);
  }
}

/// Maps a shared body error onto the server vocabulary.
///
/// The server treats a size overflow as a body limit, not as a head limit.
fn body_err(err: FrameErr) -> SrvError {
  match err {
    FrameErr::TooLarge => SrvError::BodyTooLarge,
    other => other.into(),
  }
}
