//! RFC 7541 HPACK codec with a strictly bounded dynamic table.
//!
//! The static table is a compile-time array and every lookup the encoder needs
//! is a `match`, so encoding a common field never scans or allocates. The
//! Huffman decoder drives a 12-bit `FAST_TABLE` DFA that decodes one or two
//! symbols per lookup and falls back to a canonical bit walk for longer codes,
//! which validates padding, rejects an embedded EOS symbol and caps the expanded
//! size so a small block cannot inflate into a header bomb.
//!
//! The dynamic table keeps entry bytes inside one `LocalBufMut` and only rings
//! compact descriptors, so a header entry costs no `String` allocation. A
//! 256-bucket name-hash chain over entry names makes both the exact and the
//! name-only lookup a single walk, and its size never exceeds
//! [`MAX_DYNAMIC_TABLE_SIZE`], the value advertised in the HTTP/2
//! `SETTINGS_HEADER_TABLE_SIZE` parameter.
//!
//! [`HpackDecoder::decode`] always consumes the whole block, even after a
//! decoded field list passed the caller ceiling, because a shared dynamic table
//! must stay in step with the peer. The ceiling is the RFC 9113 section 6.5.2
//! header list size: every field counts its name and value plus
//! [`ENTRY_OVERHEAD`]. The caller learns that the list was dropped through
//! [`DecodedBlock::oversize`] and fails only the affected stream.

use core::{
  error::Error,
  fmt::{Display, Formatter, Result as FmtResult},
  result::Result as CoreResult,
};

use hio_http_base::{grammar::h2_trailer_field_ok, huffman::HuffmanError};

pub use self::codec::{DecodedBlock, HpackDecoder, HpackEncoder, HpackField};

mod codec;
mod table;

/// Largest dynamic table this codec accepts or advertises.
pub const MAX_DYNAMIC_TABLE_SIZE: usize = 4096;

/// Per-entry overhead RFC 7541 assigns to every dynamic table entry.
pub const ENTRY_OVERHEAD: usize = 32;

/// Malformed HPACK input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HpackError(pub &'static str);

impl Display for HpackError {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.write_str(self.0)
  }
}

impl Error for HpackError {}

impl From<HuffmanError> for HpackError {
  #[inline]
  fn from(err: HuffmanError) -> Self {
    Self(err.text())
  }
}

/// Result alias of the HPACK codec.
pub type Result<T> = CoreResult<T, HpackError>;

/// Whether every field of a trailer section is legal.
///
/// A trailer section never carries a pseudo-header, and RFC 9113 section 8.2.2
/// forbids the framing and connection-specific fields the shared rule rejects.
#[inline]
pub fn trailer_ok(field_li: &[HpackField]) -> bool {
  field_li.iter().all(|field| {
    field.name.first() != Some(&b':')
      && h2_trailer_field_ok(field.name.as_slice(), field.val.as_slice())
  })
}

#[cfg(test)]
#[path = "../../tests/unit/hpack.rs"]
mod tests;
