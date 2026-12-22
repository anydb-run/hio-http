//! RFC 7541 §5.1 and RFC 9204 §4.1 prefixed integers.
//!
//! The first byte carries the high flag bits plus the low `prefix` bits of the
//! value. When the value does not fit, those bits are all ones and the excess
//! continues in seven-bit groups. HPACK and QPACK share this one implementation
//! so a bit-width or overflow fix cannot land in one protocol and miss the other.

use core::{
  error::Error,
  fmt::{Display, Formatter, Result as FmtResult},
};

use hio_buf::LocalBufMut;

/// Truncated prefixed integer.
const TXT_TRUNC: &str = "truncated prefixed integer";
/// Prefixed integer no longer fits in `u64`.
const TXT_OVERFLOW: &str = "prefixed integer overflow";

/// Why a prefixed integer is malformed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrefixIntErr {
  /// The continuation ran out of bytes.
  Truncated,
  /// The continuation shifted beyond `u64`.
  Overflow,
}

impl PrefixIntErr {
  /// Static description of the failure.
  #[inline]
  pub const fn text(self) -> &'static str {
    match self {
      Self::Truncated => TXT_TRUNC,
      Self::Overflow => TXT_OVERFLOW,
    }
  }
}

impl Display for PrefixIntErr {
  #[inline]
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.write_str(self.text())
  }
}

impl Error for PrefixIntErr {}

/// Destination of the bytes an integer or string encoder emits.
///
/// The encoders write into a `LocalBufMut` when a Huffman string must land in
/// its final allocation, or into a `Vec` when the decoder queues small
/// instructions.
pub trait ByteSink {
  /// Appends one byte.
  fn put_byte(&mut self, byte: u8);
}

impl ByteSink for Vec<u8> {
  #[inline]
  fn put_byte(&mut self, byte: u8) {
    self.push(byte);
  }
}

impl ByteSink for LocalBufMut {
  #[inline]
  fn put_byte(&mut self, byte: u8) {
    self.put_u8(byte);
  }
}

/// Appends `val` with the low `prefix` bits of `first`.
///
/// `prefix` must be in `1..=8`; the caller owns the flag contract, so a value
/// outside it is a bug rather than malformed wire input.
#[inline]
pub fn encode(out: &mut impl ByteSink, val: u64, prefix: u8, first: u8) {
  debug_assert!((1..=8).contains(&prefix), "prefix must be 1..=8");
  let mask = (1_u16 << prefix) - 1;
  if val < u64::from(mask) {
    out.put_byte(first | val as u8);
    return;
  }
  out.put_byte(first | mask as u8);
  let mut rest = val - u64::from(mask);
  while rest >= 0x80 {
    out.put_byte((rest as u8 & 0x7f) | 0x80);
    rest >>= 7;
  }
  out.put_byte(rest as u8);
}

/// Reads a prefixed integer whose first byte is already consumed.
///
/// `next` yields the continuation bytes in order. Each group is bounded before
/// it is shifted, because `checked_shl` rejects only an oversized shift amount,
/// not a value losing its high bits.
#[inline]
pub fn decode(
  mut next: impl FnMut() -> Option<u8>,
  first: u8,
  prefix: u8,
) -> Result<u64, PrefixIntErr> {
  debug_assert!((1..=8).contains(&prefix), "prefix must be 1..=8");
  let mask = u64::from((1_u16 << prefix) - 1);
  let mut val = u64::from(first) & mask;
  if val < mask {
    return Ok(val);
  }
  let mut shift = 0_u32;
  loop {
    let byte = next().ok_or(PrefixIntErr::Truncated)?;
    let part = u64::from(byte & 0x7f);
    if shift >= u64::BITS || part > u64::MAX >> shift {
      return Err(PrefixIntErr::Overflow);
    }
    // A digit fits its own shift window, but the running total already carries
    // the mask plus every earlier digit, so the sum itself must be checked.
    val = val
      .checked_add(part << shift)
      .ok_or(PrefixIntErr::Overflow)?;
    if byte & 0x80 == 0 {
      return Ok(val);
    }
    shift += 7;
  }
}
