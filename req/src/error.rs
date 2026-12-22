//! Failure vocabulary of the HTTP client layer.
//!
//! Every layer of `hio_req` reports through one enum: URL construction, HTTP/1.1
//! framing, HPACK and HTTP/2 protocols, the connection pool, and the DNS, TLS
//! and JSON dependencies. A dependency failure is forwarded unchanged, so the
//! original error kind survives to the caller.

use core::result::Result as StdResult;
use std::io::{Error as StdIoError, ErrorKind};

use hio_dns::DnsError;
use hio_exec::ExecError;
use hio_trait::IoError;
use thiserror::Error as ThisError;

/// Result type shared by every entry point of `hio_req`.
pub type Result<T, E = ReqError> = StdResult<T, E>;

/// Why a request, a connection or a protocol exchange failed.
#[derive(Debug, ThisError)]
pub enum ReqError {
  /// A URL is malformed or carries a forbidden component.
  #[error("invalid URL: {0}")]
  InvalidUrl(&'static str),
  /// An HTTP method token is empty or contains a forbidden byte.
  #[error("invalid HTTP method")]
  InvalidMethod,
  /// A header name or value violates the field grammar.
  #[error("invalid header: {0}")]
  InvalidHeader(&'static str),
  /// A status line carries a malformed three-digit code.
  #[error("invalid HTTP status")]
  InvalidStatus,
  /// The message opens the door to request/response smuggling.
  ///
  /// Raised for ambiguous framing (two conflicting `Content-Length` fields, a
  /// `Transfer-Encoding` next to `Content-Length`, an obs-fold line, a bare CR,
  /// or any other control byte that could terminate a field early).
  #[error("request smuggling risk: {0}")]
  Smuggling(&'static str),
  /// HTTP/1.1 framing, chunk decoding or grammar error.
  #[error("HTTP/1.1 protocol error: {0}")]
  H1(&'static str),
  /// A legal peer feature this build cannot decode, such as a transfer coding
  /// other than `chunked`; the message framing itself is unambiguous.
  #[error("unsupported HTTP feature: {0}")]
  Unsupported(&'static str),
  /// HTTP/2 frame, stream or connection error.
  #[error("HTTP/2 error (code {code}): {detail}")]
  H2 {
    /// HTTP/2 error code carried by `RST_STREAM` or `GOAWAY`, or zero when the
    /// failure is local.
    code: u32,
    /// Short description of the violated rule.
    detail: &'static str,
  },
  /// The message framing (head, trailer or chunk-size line) exceeds a limit.
  #[error("message framing exceeds the configured limit")]
  FrameTooLarge,
  /// The redirect chain exceeded the configured hop limit.
  #[error("too many redirects")]
  TooManyRedirect,
  /// HTTPS was requested by a build without the `tls` feature.
  #[error("HTTPS requires the `tls` feature")]
  TlsDisabled,
  /// No default client is installed on the current thread.
  #[error("no default client is installed on this thread")]
  NoDefaultClient,
  /// A deadline elapsed before the exchange finished.
  #[error("request timed out")]
  Timeout,
  /// The peer closed the stream in the middle of a message.
  #[error("unexpected end of stream")]
  UnexpectedEof,
  /// An operating-system or socket call failed; forwarded unchanged.
  #[error(transparent)]
  Io(#[from] StdIoError),
  /// Name resolution failed; forwarded unchanged from `hio_dns`.
  #[error(transparent)]
  Dns(#[from] DnsError),
  /// The executor rejected a task, a reclaim registration or a join;
  /// forwarded unchanged from `hio_exec`.
  #[error(transparent)]
  Exec(#[from] ExecError),
  /// The TLS layer failed; forwarded unchanged from `hio_tls`.
  #[cfg(feature = "tls")]
  #[error(transparent)]
  Tls(#[from] hio_tls::TlsError),
  /// JSON encoding or decoding failed; forwarded unchanged from `sonic-rs`.
  #[cfg(feature = "json")]
  #[error(transparent)]
  Json(#[from] sonic_rs::Error),
  /// Response content decoding failed; the original [`CompressError`] category
  /// is preserved so a caller can tell a limit breach from corrupt input.
  ///
  /// [`CompressError`]: hio_compress::CompressError
  #[cfg(feature = "compress")]
  #[error("response decompression failed")]
  Decompress(#[from] hio_compress::CompressError),
}

/// Maps the shared HTTP/1.1 framing error onto the client vocabulary.
impl From<hio_http1::FrameErr> for ReqError {
  fn from(err: hio_http1::FrameErr) -> Self {
    use hio_http1::FrameErr;
    match err {
      FrameErr::Smuggling(text) => Self::Smuggling(text),
      FrameErr::Protocol(text) => Self::H1(text),
      FrameErr::InvalidHeader(text) => Self::InvalidHeader(text),
      FrameErr::Unsupported(text) => Self::Unsupported(text),
      FrameErr::TooLarge => Self::FrameTooLarge,
      FrameErr::UnexpectedEof => Self::UnexpectedEof,
      FrameErr::Timeout => Self::Timeout,
      FrameErr::Io(err) => Self::Io(err.into()),
    }
  }
}

/// Error kind reported when a [`ReqError`] reaches `std::io`.
impl From<ReqError> for StdIoError {
  fn from(err: ReqError) -> Self {
    match err {
      ReqError::Io(err) => err,
      ReqError::Dns(err) => err.into(),
      ReqError::Exec(err) => err.into(),
      #[cfg(feature = "tls")]
      ReqError::Tls(err) => err.into(),
      #[cfg(feature = "json")]
      ReqError::Json(err) => Self::new(ErrorKind::InvalidData, err),
      // The `#[error]` text already describes the failure, so the `Display`
      // value is reused instead of repeating every message literal here.
      other => Self::new(other_kind(&other), other.to_string()),
    }
  }
}

/// `ErrorKind` of a protocol error that is not a transparent dependency one.
const fn other_kind(err: &ReqError) -> ErrorKind {
  match err {
    ReqError::InvalidUrl(_) | ReqError::InvalidHeader(_) => ErrorKind::InvalidInput,
    ReqError::InvalidMethod | ReqError::InvalidStatus => ErrorKind::InvalidInput,
    ReqError::Smuggling(_) | ReqError::H1(_) | ReqError::H2 { .. } => ErrorKind::InvalidData,
    ReqError::FrameTooLarge | ReqError::TooManyRedirect => ErrorKind::InvalidData,
    ReqError::Unsupported(_) | ReqError::TlsDisabled => ErrorKind::Unsupported,
    ReqError::NoDefaultClient => ErrorKind::NotConnected,
    ReqError::Timeout => ErrorKind::TimedOut,
    ReqError::UnexpectedEof => ErrorKind::UnexpectedEof,
    // Forwarded unchanged by the arms above.
    ReqError::Io(_) | ReqError::Dns(_) | ReqError::Exec(_) => ErrorKind::Other,
    #[cfg(feature = "tls")]
    ReqError::Tls(_) => ErrorKind::Other,
    #[cfg(feature = "json")]
    ReqError::Json(_) => ErrorKind::Other,
    #[cfg(feature = "compress")]
    ReqError::Decompress(_) => ErrorKind::InvalidData,
  }
}

/// Whether an I/O kind means a pooled connection died before it answered.
///
/// A keep-alive socket the peer timed out looks exactly like this, so a request
/// that failed with one of these kinds may be replayed on a fresh connection.
pub(crate) const fn is_stale_kind(kind: ErrorKind) -> bool {
  matches!(
    kind,
    ErrorKind::ConnectionReset
      | ErrorKind::ConnectionAborted
      | ErrorKind::BrokenPipe
      | ErrorKind::UnexpectedEof
      | ErrorKind::NotConnected
  )
}

/// Whether an I/O kind is transient enough to justify another attempt.
pub(crate) const fn is_transient_kind(kind: ErrorKind) -> bool {
  is_stale_kind(kind) || matches!(kind, ErrorKind::TimedOut)
}

impl From<ReqError> for IoError {
  #[inline]
  fn from(err: ReqError) -> Self {
    StdIoError::from(err).into()
  }
}

impl From<IoError> for ReqError {
  #[inline]
  fn from(err: IoError) -> Self {
    Self::Io(err.into())
  }
}
