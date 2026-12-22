//! Failure kinds reported by the content-coding boundary.
//!
//! Every variant names an externally observable boundary: a peer's frame or
//! header broke a limit, or a local configuration is unusable. Backend
//! failures are collapsed into one variant because the message of a
//! third-party codec is not part of this crate's contract.

use thiserror::Error;

/// A content-coding failure.
///
/// The type stays small enough for `clippy.toml`'s `large-error-threshold`,
/// so a `Result` return never pays for a boxed payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
#[non_exhaustive]
pub enum CompressError {
  /// A frame declares or a configuration requests a window beyond the limit.
  #[error("compression window exceeds the allowed size")]
  WindowTooLarge,
  /// Decoding would produce more bytes than the caller allowed.
  #[error("decompressed output exceeds the allowed size")]
  OutputLimitExceeded,
  /// The compressed input is malformed or truncated.
  #[error("compressed data is corrupt")]
  CorruptData,
  /// The encoding is not implemented by the selected codec set.
  #[error("unsupported content encoding")]
  UnsupportedEncoding,
  /// A configuration value is outside its documented range.
  #[error("invalid codec configuration")]
  InvalidCfg,
  /// A coding token, list element or layer count is invalid.
  #[error("invalid content-coding syntax")]
  InvalidCoding,
  /// A coding list nests more layers than the caller accepts.
  #[error("too many content-coding layers")]
  TooManyLayer,
  /// The third-party codec rejected the operation.
  #[error("compression backend failed")]
  Backend,
}
