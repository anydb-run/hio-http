//! Zero-copy HTTP/1.1 framing.
//!
//! The byte-level scanner kernel, token grammar, span types, chunked decoder and
//! connection read state live in `hio_http1`, shared with the server. A parsed head keeps one
//! reference-counted `LocalBuf` window and up to eight spans inline, so no
//! field name or value is copied into a `String` or a `Vec`.
//!
//! The connection carries the pre-read window across the head, the body and the
//! next keep-alive message. A body view borrows the bytes already received, and
//! the chunked decoder validates size lines and trailers in place, so a body is
//! never coalesced into an intermediate allocation.

/// Borrowed name and value of one header field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeaderRef<'a> {
  /// Header name.
  pub name: &'a str,
  /// Trimmed header value.
  pub val: &'a str,
}

pub(crate) use self::encode::HeadSpec;
pub use self::{
  conn::H1Conn,
  head::{Head, Version},
};

mod conn;
mod encode;
mod head;
mod scan;
