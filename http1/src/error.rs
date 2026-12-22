//! One framing error vocabulary shared by both HTTP/1.1 directions.

use core::fmt::{self, Display, Formatter};

use hio_trait::IoError;

/// Why a shared framing step rejected the input.
///
/// Each protocol layer maps these variants onto its own error type: the client
/// keeps protocol and grammar errors apart, while the server reports every
/// client-caused variant as `BadRequest`.
#[derive(Debug)]
pub enum FrameErr {
  /// Ambiguous framing or a byte sequence that could smuggle a message.
  Smuggling(&'static str),
  /// A start-line, field-line or body-framing grammar violation.
  Protocol(&'static str),
  /// A header name or value outside the field grammar.
  InvalidHeader(&'static str),
  /// A legal peer feature this build does not decode.
  Unsupported(&'static str),
  /// A head, trailer, span or chunk line passed its configured ceiling.
  TooLarge,
  /// The peer closed the stream in the middle of a message.
  UnexpectedEof,
  /// A transport read exceeded the configured idle timeout.
  Timeout,
  /// An operating-system or socket call failed; forwarded unchanged.
  Io(IoError),
}

impl Display for FrameErr {
  fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
    match self {
      Self::Smuggling(text) => write!(f, "request smuggling risk: {text}"),
      Self::Protocol(text) => write!(f, "HTTP/1.1 protocol error: {text}"),
      Self::InvalidHeader(text) => write!(f, "invalid header: {text}"),
      Self::Unsupported(text) => write!(f, "unsupported HTTP feature: {text}"),
      Self::TooLarge => f.write_str("message framing exceeds the configured limit"),
      Self::UnexpectedEof => f.write_str("unexpected end of stream"),
      Self::Timeout => f.write_str("read timed out"),
      Self::Io(err) => Display::fmt(err, f),
    }
  }
}

impl From<IoError> for FrameErr {
  #[inline]
  fn from(err: IoError) -> Self {
    Self::Io(err)
  }
}
