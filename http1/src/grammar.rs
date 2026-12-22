//! RFC 9110 token grammar, field-line splitting and head spans.

use core::str::from_utf8_unchecked;

use hio_http_base::grammar::{FieldValErr, is_forbidden_trailer, is_token, validate_field_value};
use memchr::memchr;

use crate::{
  FrameErr,
  text::{TXT_BAD_NAME, TXT_BAD_VALUE},
};

/// Header spans kept inline before the list spills to the heap.
pub const INLINE_SPAN_CNT: usize = 8;

/// Text of a line that does not end in CRLF.
pub const TXT_BARE_LF: &str = "line is not terminated by CRLF";

/// Text of an obsolete folded header line.
const TXT_OBS_FOLD: &str = "obsolete line folding";
/// Text of a header line without a colon.
const TXT_NO_COLON: &str = "header line has no colon";
/// Text of an empty header name.
const TXT_EMPTY_NAME: &str = "empty header name";
/// Text of whitespace between a header name and its colon.
const TXT_WS_BEFORE_COLON: &str = "whitespace before the colon";
/// Text of a header value that is not UTF-8.
const TXT_VALUE_UTF8: &str = "header value is not UTF-8";
/// Text of a forbidden field inside a trailer section.
const TXT_TRAILER_FIELD: &str = "forbidden field in a trailer section";

/// Returns the index of the first `needle`.
#[inline]
pub fn find_byte(raw: &[u8], needle: u8) -> Option<usize> {
  memchr(needle, raw)
}

/// Returns the index of the first line feed.
#[inline]
pub fn find_lf(raw: &[u8]) -> Option<usize> {
  find_byte(raw, b'\n')
}

/// Returns the index of the first colon.
#[inline]
pub fn find_colon(raw: &[u8]) -> Option<usize> {
  find_byte(raw, b':')
}

/// Half-open byte range inside a backing head buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
  /// First byte.
  start: u32,
  /// One past the last byte.
  end: u32,
}

impl Span {
  /// Empty span at offset zero, used as a placeholder before parsing.
  pub const ZERO: Self = Self { start: 0, end: 0 };

  /// Builds a span, rejecting a range that no `u32` offset can address.
  #[inline]
  pub fn new(start: usize, end: usize) -> Result<Self, FrameErr> {
    let start = u32::try_from(start).map_err(|_| FrameErr::TooLarge)?;
    let end = u32::try_from(end).map_err(|_| FrameErr::TooLarge)?;
    Ok(Self { start, end })
  }

  /// Bytes of the span inside `raw`.
  ///
  /// The span indexes the buffer that produced it; pairing it with another
  /// buffer is a caller bug.
  #[inline]
  pub fn of<'a>(&self, raw: &'a [u8]) -> &'a [u8] {
    &raw[self.start as usize..self.end as usize]
  }

  /// Text of the span inside `raw` without a UTF-8 check.
  ///
  /// # Safety
  ///
  /// `raw` must be the buffer that produced this span, and the bytes inside
  /// the span must be valid UTF-8. A scanner guarantees both for every span it
  /// emits; any other pairing must prove them at the call site.
  #[inline]
  pub unsafe fn text_unchecked<'a>(&self, raw: &'a [u8]) -> &'a str {
    // SAFETY: the caller guarantees the buffer pairing and UTF-8.
    unsafe { from_utf8_unchecked(self.of(raw)) }
  }

  /// First byte offset.
  #[inline]
  pub const fn start(self) -> u32 {
    self.start
  }

  /// One past the last byte offset.
  #[inline]
  pub const fn end(self) -> u32 {
    self.end
  }
}

/// Name and value span of one parsed header field.
///
/// The spans index the backing buffer that produced them, so a field costs
/// sixteen bytes and no allocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeaderSpan {
  /// Header name.
  pub name: Span,
  /// Trimmed header value.
  pub val: Span,
}

impl HeaderSpan {
  /// Header name as a string.
  ///
  /// # Safety
  ///
  /// Same contract as [`Span::text_unchecked`].
  #[inline]
  pub unsafe fn name_unchecked<'a>(&self, raw: &'a [u8]) -> &'a str {
    // SAFETY: the caller guarantees the buffer pairing and UTF-8.
    unsafe { self.name.text_unchecked(raw) }
  }

  /// Trimmed header value as a string.
  ///
  /// # Safety
  ///
  /// Same contract as [`Span::text_unchecked`].
  #[inline]
  pub unsafe fn value_unchecked<'a>(&self, raw: &'a [u8]) -> &'a str {
    // SAFETY: the caller guarantees the buffer pairing and UTF-8.
    unsafe { self.val.text_unchecked(raw) }
  }
}

/// One header line split into its name, trimmed value and offsets.
pub struct Field<'a> {
  /// Colon offset inside the line.
  pub colon: usize,
  /// Validated header name.
  pub name: &'a [u8],
  /// Trimmed header value.
  pub val: &'a [u8],
  /// Offset of the trimmed value inside the raw value.
  pub val_start: usize,
}

/// Splits and validates one field line.
pub fn field_split(line: &[u8]) -> Result<Field<'_>, FrameErr> {
  if matches!(line.first(), Some(b' ' | b'\t')) {
    return Err(FrameErr::Smuggling(TXT_OBS_FOLD));
  }
  let Some(colon) = find_colon(line) else {
    return Err(FrameErr::Protocol(TXT_NO_COLON));
  };
  let name = &line[..colon];
  if name.is_empty() {
    return Err(FrameErr::Smuggling(TXT_EMPTY_NAME));
  }
  if matches!(name.last(), Some(b' ' | b'\t')) {
    return Err(FrameErr::Smuggling(TXT_WS_BEFORE_COLON));
  }
  if !is_token(name) {
    return Err(FrameErr::InvalidHeader(TXT_BAD_NAME));
  }
  let raw_val = &line[colon + 1..];
  let val_start = raw_val
    .iter()
    .position(|&byte| byte != b' ' && byte != b'\t')
    .unwrap_or(raw_val.len());
  // Trim the trailing OWS from the already-trimmed front instead of rescanning
  // the leading run a second time.
  let rest = &raw_val[val_start..];
  let val_end = rest
    .iter()
    .rposition(|&byte| byte != b' ' && byte != b'\t')
    .map_or(0, |pos| pos + 1);
  let val = &rest[..val_end];
  match validate_field_value(val) {
    Ok(()) => {}
    Err(FieldValErr::Ctl) => return Err(FrameErr::Smuggling(TXT_BAD_VALUE)),
    Err(FieldValErr::Utf8) => return Err(FrameErr::InvalidHeader(TXT_VALUE_UTF8)),
  }
  Ok(Field {
    colon,
    name,
    val,
    val_start,
  })
}

/// Validates one trailer field.
///
/// A trailer section may not reframe or reroute the message, so framing, hop
/// and routing fields are rejected through [`is_forbidden_trailer`], the same
/// case-insensitive set HTTP/2 uses for its trailer sections.
pub fn check_trailer(line: &[u8]) -> Result<(), FrameErr> {
  let field = field_split(line)?;
  let name = field.name;
  if is_forbidden_trailer(name) {
    return Err(FrameErr::Smuggling(TXT_TRAILER_FIELD));
  }
  Ok(())
}
