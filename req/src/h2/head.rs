//! Decoded response head and header-list validation.

use core::{
  convert::Infallible,
  fmt::{Debug, Formatter, Result as FmtResult},
  result::Result as StdResult,
  str::from_utf8_unchecked,
};

use hio_h2::hpack::HpackField;
use hio_http_base::{
  field::{FieldErr, PseudoReqErr, scan_pseudo, validate_request_pseudo},
  grammar::{h2_response_field_ok, parse_decimal_u64, parse_status_code},
};
use smallvec::SmallVec;

use super::TXT_BAD_HEAD;
use crate::{
  error::{ReqError, Result},
  h1::HeaderRef,
};

/// Second copy of a pseudo-header.
const TXT_DUP_PSEUDO: &str = "duplicate pseudo-header";
/// Malformed `:authority` pseudo-header.
const TXT_BAD_AUTHORITY: &str = "invalid :authority";

/// Field name as text.
///
/// Every field that reaches a [`H2Head`] passed [`h2_response_field_ok`] or
/// the shared trailer rule, which require UTF-8, so the conversion cannot fail.
#[inline]
pub(crate) fn field_name(field: &HpackField) -> &str {
  // SAFETY: the field grammar validated the name as a UTF-8 token.
  unsafe { from_utf8_unchecked(field.name.as_slice()) }
}

/// Field value as text.
///
/// Every field that reaches a [`H2Head`] passed [`h2_response_field_ok`] or
/// the shared trailer rule, which require UTF-8, so the conversion cannot fail.
#[inline]
pub(crate) fn field_val(field: &HpackField) -> &str {
  // SAFETY: the field grammar validated the value as UTF-8.
  unsafe { from_utf8_unchecked(field.val.as_slice()) }
}

/// Decoded response head of one HTTP/2 stream.
///
/// Pseudo-headers other than `:status` are rejected, so `status()` is the only
/// pseudo value a caller ever needs. Every regular field is a [`LocalBuf`](hio_buf::LocalBuf);
/// a value longer than the inline payload is a zero-copy view of the read-ahead
/// block the header was decoded from, so it keeps that block alive.
pub struct H2Head {
  /// Three-digit status code.
  status: u16,
  /// Regular header fields in wire order.
  field_li: SmallVec<[HpackField; 16]>,
}

impl H2Head {
  /// Three-digit status code.
  #[inline]
  pub const fn status(&self) -> u16 {
    self.status
  }

  /// Regular header fields in wire order.
  #[inline]
  pub fn field_li(&self) -> &[HpackField] {
    &self.field_li
  }

  /// First value of the field named `name`, compared case-insensitively.
  pub fn header(&self, name: &str) -> Option<&[u8]> {
    self.find(name).map(|field| field.val.as_slice())
  }

  /// Text of the first field named `name`.
  ///
  /// Reuses `field_val`, whose UTF-8 invariant comes from
  /// [`h2_response_field_ok`]; no second check is needed.
  pub fn header_str(&self, name: &str) -> Option<&str> {
    self.find(name).map(field_val)
  }

  /// First field named `name`, compared case-insensitively.
  #[inline]
  fn find(&self, name: &str) -> Option<&HpackField> {
    self
      .field_li
      .iter()
      .find(|field| field.name.as_slice().eq_ignore_ascii_case(name.as_bytes()))
  }
}

impl Debug for H2Head {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.debug_struct("H2Head")
      .field("status", &self.status)
      .field("field_cnt", &self.field_li.len())
      .finish()
  }
}

/// A validated response head and its declared content length, if any.
pub(super) type HeadWithLen = (H2Head, Option<u64>);

/// Extracts the response head and length in one pass.
///
/// `:status` is the only pseudo-header a response may carry and every
/// pseudo-header must precede the regular ones, so `:status` is necessarily the
/// first field. Validating in place and then removing that leading field reuses
/// the original allocation instead of filling a second vector.
pub(super) fn build_head(
  mut field_li: SmallVec<[HpackField; 16]>,
) -> StdResult<HeadWithLen, &'static str> {
  let status = match field_li.first() {
    Some(field) if field.name.as_slice() == b":status" => {
      parse_status_code(field.val.as_slice()).ok_or(TXT_BAD_HEAD)?
    }
    _ => return Err(TXT_BAD_HEAD),
  };
  // A `:` byte is not a field-name token, so `h2_response_field_ok` also rejects
  // any stray pseudo-header left after `:status`.
  let mut content_len = None;
  for field in &field_li[1..] {
    let name = field.name.as_slice();
    let val = field.val.as_slice();
    if !h2_response_field_ok(name, val) {
      return Err(TXT_BAD_HEAD);
    }
    if name == b"content-length" {
      if content_len.is_some() {
        return Err(TXT_BAD_HEAD);
      }
      content_len = Some(parse_decimal_u64(val).ok_or(TXT_BAD_HEAD)?);
    }
  }
  // The rest of the list is already the regular fields in wire order.
  field_li.remove(0);
  Ok((H2Head { status, field_li }, content_len))
}

/// Whether a request header list carries the mandatory pseudo-headers.
///
/// Regular fields reach this point already filtered and validated by the
/// sender, so only pseudo-header ordering and semantics are checked here.
/// Returns whether the method is `HEAD`, whose response never carries content.
pub(super) fn valid_request(header_li: &[HeaderRef<'_>]) -> Result<bool> {
  let pseudo = scan_pseudo(
    header_li
      .iter()
      .map(|field| (field.name.as_bytes(), field.val.as_bytes())),
    |_, _| Ok::<(), Infallible>(()),
  )
  .map_err(|err| match err {
    FieldErr::Order => ReqError::InvalidHeader("pseudo-header after a regular field"),
    FieldErr::Duplicate => ReqError::InvalidHeader(TXT_DUP_PSEUDO),
    FieldErr::Unknown => ReqError::InvalidHeader("unknown pseudo-header"),
    FieldErr::Regular(never) => match never {},
  })?;
  let method = validate_request_pseudo(&pseudo).map_err(pseudo_err)?;
  Ok(method == b"HEAD")
}

/// Maps a shared pseudo-header failure to this client's error.
fn pseudo_err(err: PseudoReqErr) -> ReqError {
  match err {
    PseudoReqErr::MissingMethod => ReqError::InvalidHeader("missing :method"),
    PseudoReqErr::BadMethod => ReqError::InvalidMethod,
    PseudoReqErr::MissingScheme => ReqError::InvalidHeader("missing :scheme"),
    PseudoReqErr::BadScheme => ReqError::InvalidHeader("invalid :scheme"),
    PseudoReqErr::MissingPath => ReqError::InvalidHeader("missing :path"),
    PseudoReqErr::BadPath => ReqError::InvalidHeader("invalid :path"),
    PseudoReqErr::MissingAuthority => ReqError::InvalidHeader("missing :authority"),
    PseudoReqErr::BadAuthority => ReqError::InvalidHeader(TXT_BAD_AUTHORITY),
    PseudoReqErr::BadConnect => ReqError::InvalidHeader("invalid CONNECT pseudo-headers"),
  }
}
