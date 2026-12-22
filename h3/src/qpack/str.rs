//! RFC 9204 section 4.1 string literals with the HTTP Huffman coding.
//!
//! The huffman tables and the fast decoder live in `hio_http_base`; this module only
//! chooses the shorter representation, writes the length prefix and maps a
//! decode failure to a QPACK error. Encoding appends the Huffman bytes into the
//! caller's target buffer and decoding returns the `LocalBuf` the decoder
//! allocated, so neither direction copies the string twice.

use hio_buf::{LocalBuf, LocalBufMut};
use hio_http_base::huffman::{huffman_decode, huffman_encode_into, huffman_len};
use hio_quic::{Error as QuicError, varint::Reader};

use super::int;
use crate::error::{Error, Result};

/// Largest decoded string this stack accepts from the peer.
pub const MAX_STRING_LEN: usize = 1024 * 1024;

/// Appends `val` as a prefix-length string.
///
/// `prefix` is the number of low bits left for the length, `huff_bit` marks the
/// Huffman flag, and `first` carries any flag bits the caller already set.
#[inline]
pub fn put(out: &mut LocalBufMut, val: &[u8], prefix: u8, huff_bit: u8, first: u8) {
  let coded_len = huffman_len(val);
  if coded_len < val.len() {
    int::put(out, coded_len as u64, prefix, first | huff_bit);
    huffman_encode_into(out, val);
  } else {
    int::put(out, val.len() as u64, prefix, first);
    out.put_slice(val);
  }
}

/// Reads one string whose first byte is already consumed.
///
/// A length above [`MAX_STRING_LEN`], above `max`, or one no `usize` can hold is
/// a QPACK error; a length that simply runs past the buffered bytes means the
/// caller holds only part of the instruction and stays an input truncation.
#[inline]
pub fn read(
  reader: &mut Reader<'_>,
  first: u8,
  prefix: u8,
  huff_bit: u8,
  max: usize,
  backing: Option<&LocalBuf>,
) -> Result<LocalBuf> {
  read_span(reader, first, prefix, huff_bit, max)?.decode(max, backing)
}

/// Reads one string including its first byte.
#[inline]
pub fn read_next(
  reader: &mut Reader<'_>,
  prefix: u8,
  huff_bit: u8,
  max: usize,
  backing: Option<&LocalBuf>,
) -> Result<LocalBuf> {
  let first = reader.u8()?;
  read(reader, first, prefix, huff_bit, max, backing)
}

/// Raw span of one string literal.
pub(super) struct Span<'a> {
  /// Bytes of the literal body.
  raw: &'a [u8],
  /// Offset of the body within the decoded block.
  start: usize,
  /// Whether the body is Huffman coded.
  huff: bool,
}

/// Resolves the raw span of one string and whether it is Huffman coded.
#[inline]
pub(super) fn read_span<'a>(
  reader: &mut Reader<'a>,
  first: u8,
  prefix: u8,
  huff_bit: u8,
  max: usize,
) -> Result<Span<'a>> {
  let len = int::read(reader, first, prefix)?;
  let len = usize::try_from(len).map_err(|_| Error::Qpack("string too long"))?;
  if len > MAX_STRING_LEN || len > max {
    return Err(Error::Qpack("string too long"));
  }
  if len > reader.remaining() {
    return Err(Error::Quic(QuicError::Short));
  }
  let start = reader.pos();
  Ok(Span {
    raw: reader.slice(len)?,
    start,
    huff: first & huff_bit != 0,
  })
}

impl Span<'_> {
  /// Materializes a literal only once its enclosing instruction is complete.
  #[inline]
  pub(super) fn decode(self, max: usize, backing: Option<&LocalBuf>) -> Result<LocalBuf> {
    if self.huff {
      huffman_decode(self.raw, max).map_err(|_| Error::Qpack("invalid huffman string"))
    } else {
      match backing {
        // A long literal views the frame block instead of copying it.
        Some(block) if self.raw.len() > LocalBuf::INLINE_CAP => {
          Ok(block.slice(self.start..self.start + self.raw.len()))
        }
        _ => Ok(LocalBuf::copy_from_slice(self.raw)),
      }
    }
  }
}
