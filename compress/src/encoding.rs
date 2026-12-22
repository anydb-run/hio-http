//! HTTP content-coding tokens and `Content-Encoding` list parsing.
//!
//! The `Encoding` value is independent of the compiled codec set: a build
//! without the Zstandard codec still parses and reports `Encoding::Zstd`, so
//! wire behaviour never shifts with a feature flag.

use alloc::vec::Vec;
use core::{fmt, mem};

use crate::error::CompressError;

/// Codings that transform the representation, best first.
///
/// This slice is the single source of truth for the transform set: token
/// parsing scans it instead of repeating each literal, so a new algorithm
/// costs one row rather than another arm in two separate matches.
const TRANSFORM_LI: [Encoding; 3] = [Encoding::Zstd, Encoding::Br, Encoding::Gzip];

/// One HTTP content coding.
///
/// `Custom` carries a caller-supplied static token, so an out-of-tree codec
/// can join negotiation without changing this enum. Equality for `Custom`
/// compares the token case-insensitively, as HTTP does; a custom token never
/// equals a built-in variant even when the bytes match.
#[derive(Clone, Copy, Debug)]
pub enum Encoding {
  /// No transformation.
  Identity,
  /// Zstandard, RFC 8878.
  Zstd,
  /// Brotli, RFC 7932.
  Br,
  /// gzip, RFC 1952.
  Gzip,
  /// A token implemented outside this crate.
  Custom(&'static str),
}

impl Encoding {
  /// The canonical lowercase token.
  #[must_use]
  pub const fn as_token(self) -> &'static str {
    match self {
      Self::Identity => "identity",
      Self::Zstd => "zstd",
      Self::Br => "br",
      Self::Gzip => "gzip",
      Self::Custom(token) => token,
    }
  }

  /// Maps a built-in token, ignoring ASCII case.
  ///
  /// A custom token is not representable from a borrowed slice because the
  /// enum stores a `'static` string; construct [`Encoding::Custom`] directly
  /// for those. The scan reads [`Self::as_token`], so the token text is
  /// written once for both directions.
  #[must_use]
  pub fn from_token(token: &[u8]) -> Option<Self> {
    if token.eq_ignore_ascii_case(Self::Identity.as_token().as_bytes()) {
      return Some(Self::Identity);
    }
    TRANSFORM_LI
      .iter()
      .copied()
      .find(|encoding| token.eq_ignore_ascii_case(encoding.as_token().as_bytes()))
  }

  /// Whether this coding transforms the representation.
  #[must_use]
  pub const fn is_compress(self) -> bool {
    !matches!(self, Self::Identity)
  }

  /// The relative server preference, higher first.
  ///
  /// Custom codecs sit below the built-ins; the value is only a default and
  /// callers pass their own order to negotiation.
  #[must_use]
  pub const fn priority(self) -> u16 {
    match self {
      Self::Zstd => 300,
      Self::Br => 200,
      Self::Gzip => 100,
      Self::Identity => 0,
      Self::Custom(_) => 0,
    }
  }
}

impl PartialEq for Encoding {
  fn eq(&self, other: &Self) -> bool {
    match (self, other) {
      (Self::Custom(left), Self::Custom(right)) => left.eq_ignore_ascii_case(right),
      // Every other variant compares by identity, so a new coding needs no arm
      // here: the discriminant is the equality.
      _ => mem::discriminant(self) == mem::discriminant(other),
    }
  }
}

impl Eq for Encoding {}

impl fmt::Display for Encoding {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(self.as_token())
  }
}

/// Whether `src` is one non-empty RFC 9110 token.
#[must_use]
pub fn is_token(src: &[u8]) -> bool {
  !src.is_empty() && src.iter().all(|byte| is_tchar(*byte))
}

/// Whether `byte` belongs to the RFC 9110 `tchar` set.
#[must_use]
pub const fn is_tchar(byte: u8) -> bool {
  matches!(
    byte,
    b'!' | b'#'
      | b'$'
      | b'%'
      | b'&'
      | b'\''
      | b'*'
      | b'+'
      | b'-'
      | b'.'
      | b'^'
      | b'_'
      | b'`'
      | b'|'
      | b'~'
      | b'0'..=b'9'
      | b'A'..=b'Z'
      | b'a'..=b'z'
  )
}

/// Trims RFC 9110 optional whitespace.
#[must_use]
pub fn trim_ows(src: &[u8]) -> &[u8] {
  let start = src
    .iter()
    .position(|byte| !matches!(byte, b' ' | b'\t'))
    .unwrap_or(src.len());
  let end = src
    .iter()
    .rposition(|byte| !matches!(byte, b' ' | b'\t'))
    .map_or(start, |idx| idx + 1);
  &src[start..end]
}

/// Parses one `Content-Encoding` field value into `out`.
///
/// The field is one comma-separated token list applied in order. Parsing is a
/// single pass over `src`; an empty element, a non-token, an unknown coding or
/// more than `max_layer` elements is rejected. `identity` is accepted and
/// reported like any other coding.
///
/// # Errors
///
/// Returns [`CompressError::InvalidCoding`] for empty elements or non-tokens,
/// [`CompressError::UnsupportedEncoding`] for an unknown coding and
/// [`CompressError::TooManyLayer`] past `max_layer`. `out` may already hold
/// the elements parsed before the failure.
pub fn parse_content_encoding_li(
  src: &[u8],
  max_layer: u8,
  out: &mut Vec<Encoding>,
) -> Result<(), CompressError> {
  for_each_coding(src, |coding| {
    if out.len() >= usize::from(max_layer) {
      return Err(CompressError::TooManyLayer);
    }
    out.push(coding);
    Ok(())
  })
}

/// Parses one `Content-Encoding` field value into a caller-owned buffer,
/// returning the number of codings written.
///
/// The buffered form lets a caller that already bounds the layer count (a
/// client decoding a response, a server decoding a request) skip the heap and
/// pass a sub-slice to append the next field value.
///
/// # Errors
///
/// The same errors as [`parse_content_encoding_li`], plus
/// [`CompressError::TooManyLayer`] when the list is longer than `out`.
pub fn parse_content_encoding_buf(
  src: &[u8],
  max_layer: u8,
  out: &mut [Encoding],
) -> Result<usize, CompressError> {
  let mut cnt = 0usize;
  for_each_coding(src, |coding| {
    if cnt >= usize::from(max_layer) || cnt == out.len() {
      return Err(CompressError::TooManyLayer);
    }
    out[cnt] = coding;
    cnt += 1;
    Ok(())
  })?;
  Ok(cnt)
}

/// Parses every value of one `Content-Encoding` field into `out`, in wire
/// order, returning the number of codings written.
///
/// RFC 9110 allows a field to repeat, so a caller that merges the field must
/// feed every value instead of the first one only. `out`'s length is the total
/// layer cap: a coding past it fails with [`CompressError::TooManyLayer`]
/// rather than being dropped, so a truncated chain is never decoded as if it
/// were complete.
///
/// # Errors
///
/// The same errors as [`parse_content_encoding_buf`], where the layer cap is
/// `out.len()`.
pub fn parse_content_encoding_field_li<'a>(
  val_li: impl IntoIterator<Item = &'a [u8]>,
  out: &mut [Encoding],
) -> Result<usize, CompressError> {
  let mut cnt = 0usize;
  for val in val_li {
    cnt += parse_content_encoding_buf(val, u8::MAX, &mut out[cnt..])?;
  }
  Ok(cnt)
}

/// Visits every coding of one `Content-Encoding` field value in order.
///
/// Both public parsers run this same pass, so the grammar is written once and
/// the storage decision (heap or fixed array) stays with the caller.
fn for_each_coding(
  src: &[u8],
  mut sink: impl FnMut(Encoding) -> Result<(), CompressError>,
) -> Result<(), CompressError> {
  if src.is_empty() {
    return Err(CompressError::InvalidCoding);
  }
  let mut start = 0;
  for idx in 0..=src.len() {
    if idx != src.len() && src[idx] != b',' {
      continue;
    }
    let item = trim_ows(&src[start..idx]);
    let coding = match Encoding::from_token(item) {
      Some(coding) => coding,
      None if is_token(item) => return Err(CompressError::UnsupportedEncoding),
      None => return Err(CompressError::InvalidCoding),
    };
    sink(coding)?;
    start = idx + 1;
  }
  Ok(())
}
