//! Failure vocabulary of the HTTP/3 and QPACK stack.
//!
//! A local failure that must reach the peer carries the RFC 9114 application
//! error code in [`Error::code`]; a failure that only affects one stream keeps a
//! static description so the hot path formats nothing.

use core::result::Result as CoreResult;

use hio_quic::Error as QuicError;
use thiserror::Error as ThisError;

use crate::code;

/// Why an HTTP/3 operation failed.
#[derive(Debug, ThisError)]
pub enum Error {
  /// The QUIC transport failed; forwarded unchanged.
  #[error(transparent)]
  Quic(#[from] hio_quic::Error),
  /// A connection or stream violation with the RFC 9114 error code to send.
  #[error("http/3 error {code:#x}: {reason}")]
  H3 {
    /// Application error code.
    code: u64,
    /// Static description.
    reason: &'static str,
  },
  /// A malformed QPACK instruction or field section.
  #[error("qpack error: {0}")]
  Qpack(&'static str),
  /// The field section waits for a QPACK insert count.
  #[error("qpack field section blocked on insert count {0}")]
  Blocked(u64),
  /// A malformed request or response head.
  #[error("malformed http/3 head: {0}")]
  Head(&'static str),
  /// The stream or connection is closed.
  #[error("stream closed")]
  Closed,
}

/// Convenience alias shared by the crate.
pub type Result<T> = CoreResult<T, Error>;

impl From<hio_quic::CoreError> for Error {
  #[inline]
  fn from(err: hio_quic::CoreError) -> Self {
    Self::Quic(err.into())
  }
}

impl Error {
  /// Builds a connection error with an RFC 9114 code.
  #[inline]
  pub const fn h3(code: u64, reason: &'static str) -> Self {
    Self::H3 { code, reason }
  }

  /// RFC 9114 application error code the peer should observe, when there is
  /// one.
  #[inline]
  pub fn code(&self) -> Option<u64> {
    match self {
      Self::H3 { code, .. } => Some(*code),
      Self::Qpack(_) => Some(code::QPACK_DECOMPRESSION_FAILED),
      Self::Head(_) => Some(code::H3_MESSAGE_ERROR),
      Self::Quic(err) => err.transport_code(),
      Self::Blocked(_) | Self::Closed => None,
    }
  }

  /// Whether the failure closes the whole connection instead of one stream.
  #[inline]
  pub fn is_connection(&self) -> bool {
    match self {
      // RFC 9114 section 4.1.2 makes a malformed message and a cancelled
      // request stream-level failures.
      Self::H3 { code, .. } => !matches!(
        *code,
        code::H3_MESSAGE_ERROR
          | code::H3_REQUEST_REJECTED
          | code::H3_REQUEST_CANCELLED
          | code::H3_REQUEST_INCOMPLETE
      ),
      // A malformed head only ends the stream that carried it.
      Self::Head(_) => false,
      // A peer that resets or stops one stream only ends that stream.
      Self::Quic(QuicError::StreamReset(_) | QuicError::StreamStop(_)) => false,
      Self::Blocked(_) | Self::Closed => false,
      _ => true,
    }
  }
}
