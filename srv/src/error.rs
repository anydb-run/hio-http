//! Server error type.

use core::result::Result as CoreResult;

use hio_trait::IoError;
use thiserror::Error;

use crate::http::StatusCode;

/// Error reported by the HTTP/1.1 server.
#[derive(Debug, Error)]
pub enum SrvError {
  /// Transport failure.
  #[error(transparent)]
  Io(#[from] IoError),
  /// A request line or field violated the HTTP/1.1 grammar or anti-smuggling
  /// rules.
  #[error("bad request: {0}")]
  BadRequest(&'static str),
  /// The request head passed the configured ceiling.
  #[error("request head too large")]
  HeadTooLarge,
  /// The request body passed the configured ceiling.
  #[error("request body too large")]
  BodyTooLarge,
  /// A transfer coding other than `chunked` was requested.
  #[error("unsupported transfer coding: {0}")]
  Unsupported(&'static str),
  /// The peer closed the connection before the message was complete.
  #[error("unexpected end of input")]
  UnexpectedEof,
  /// A transport read exceeded the configured idle timeout.
  #[error("read timed out")]
  Timeout,
  /// A content-coding backend failed while writing a response.
  #[cfg(feature = "compress")]
  #[error(transparent)]
  Compress(#[from] hio_compress::CompressError),
}

/// Maps the shared HTTP/1.1 framing error onto the server vocabulary.
impl From<hio_http1::FrameErr> for SrvError {
  fn from(err: hio_http1::FrameErr) -> Self {
    use hio_http1::FrameErr;
    match err {
      FrameErr::Smuggling(text) | FrameErr::Protocol(text) | FrameErr::InvalidHeader(text) => {
        Self::BadRequest(text)
      }
      FrameErr::Unsupported(text) => Self::Unsupported(text),
      FrameErr::TooLarge => Self::HeadTooLarge,
      FrameErr::UnexpectedEof => Self::UnexpectedEof,
      FrameErr::Timeout => Self::Timeout,
      FrameErr::Io(err) => Self::Io(err),
    }
  }
}

impl SrvError {
  /// Whether the request itself caused the error, so the server should answer
  /// with a status instead of closing silently.
  #[inline]
  pub const fn is_client_error(&self) -> bool {
    matches!(
      self,
      Self::BadRequest(_)
        | Self::HeadTooLarge
        | Self::BodyTooLarge
        | Self::Unsupported(_)
        | Self::Timeout
    )
  }

  /// Status code the server answers this error with.
  #[inline]
  pub const fn status(&self) -> StatusCode {
    match self {
      Self::BadRequest(_) | Self::UnexpectedEof => StatusCode::BAD_REQUEST,
      Self::HeadTooLarge => StatusCode::HEADER_TOO_LARGE,
      Self::BodyTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
      Self::Unsupported(_) => StatusCode::NOT_IMPLEMENTED,
      Self::Timeout => StatusCode::REQUEST_TIMEOUT,
      Self::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
      #[cfg(feature = "compress")]
      Self::Compress(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
  }
}

/// Result alias of the server crate.
pub type Result<T> = CoreResult<T, SrvError>;
