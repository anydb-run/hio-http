//! Request and response head model shared by the HTTP/3 server and client.
//!
//! Field names and values stay as owned bytes, because a QPACK decoder resolves
//! them from the static or dynamic table and both may outlive the frame buffer.
//! Validation follows RFC 9114 section 4.1 and RFC 9110 section 5: lowercase
//! names, pseudo-headers before regular fields, no duplicated pseudo-header and
//! no connection-specific field.

use core::str::from_utf8;

use hio_buf::LocalBuf;
use hio_http_base::grammar::{
  H2FieldErr, h2_field_err, h2_response_name_ok, is_forbidden_trailer, is_hop_field, is_token,
  parse_decimal_u64, parse_status_code, te_trailers, valid_authority, valid_path,
};
use itoa::Buffer;

use crate::error::{Error, Result};

/// One decoded header field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderField {
  /// Lowercase field name.
  pub name: LocalBuf,
  /// Field value.
  pub value: LocalBuf,
}

impl HeaderField {
  /// Builds one field from owned bytes.
  #[inline]
  pub fn new(name: impl Into<LocalBuf>, value: impl Into<LocalBuf>) -> Self {
    Self {
      name: name.into(),
      value: value.into(),
    }
  }
}

/// Validates the byte grammar of one field.
///
/// # Errors
///
/// Rejects an empty or uppercase name, a control byte in the name, and a value
/// that starts or ends with SP or HTAB or carries NUL, CR, LF or another
/// forbidden control byte. RFC 9114 section 4.1.2 treats any of them as
/// malformed.
pub fn validate_field(name: &[u8], value: &[u8]) -> Result<()> {
  let rest = name.strip_prefix(b":").unwrap_or(name);
  match h2_field_err(rest, value) {
    None => Ok(()),
    Some(H2FieldErr::Name) if rest.is_empty() => Err(Error::Head("empty field name")),
    Some(H2FieldErr::Name) => Err(Error::Head("invalid field name")),
    Some(H2FieldErr::Ows | H2FieldErr::Ctl | H2FieldErr::Value) => {
      Err(Error::Head("invalid field value"))
    }
  }
}

/// Whether `scheme` names an HTTP scheme, compared case-insensitively.
#[inline]
fn is_http_scheme(scheme: &[u8]) -> bool {
  scheme.eq_ignore_ascii_case(b"http") || scheme.eq_ignore_ascii_case(b"https")
}

/// Decoded request head.
#[derive(Debug, Clone)]
pub struct RequestHead {
  /// `:method` value.
  pub method: LocalBuf,
  /// `:scheme` value.
  pub scheme: Option<LocalBuf>,
  /// `:authority` value.
  pub authority: Option<LocalBuf>,
  /// `:path` value.
  pub path: Option<LocalBuf>,
  /// Regular fields in wire order.
  pub field_li: Vec<HeaderField>,
  /// Declared body length.
  pub content_length: Option<u64>,
}

impl RequestHead {
  /// Validates and splits one decoded field section.
  ///
  /// # Errors
  ///
  /// Rejects a missing or repeated pseudo-header, a pseudo-header after a
  /// regular field, a connection-specific field, a `te` value other than
  /// `trailers`, a malformed `content-length`, and a field count above
  /// `max_header_cnt`.
  pub fn from_field(field_li: Vec<HeaderField>, max_header_cnt: usize) -> Result<Self> {
    if field_li.len() > max_header_cnt {
      return Err(Error::Head("too many fields"));
    }
    let mut method = None;
    let mut scheme = None;
    let mut authority = None;
    let mut path = None;
    let mut regular = false;
    let mut content_length = None;
    let mut has_host = false;
    let mut header_li = Vec::with_capacity(field_li.len());
    for field in field_li {
      let HeaderField { name, value } = field;
      if let Some(rest) = name.as_slice().strip_prefix(b":") {
        if regular {
          return Err(Error::Head("pseudo-header after a regular field"));
        }
        let slot = match rest {
          b"method" => &mut method,
          b"scheme" => &mut scheme,
          b"authority" => &mut authority,
          b"path" => &mut path,
          _ => return Err(Error::Head("unknown pseudo-header")),
        };
        // Move the owned value into the slot instead of copying it.
        if slot.replace(value).is_some() {
          return Err(Error::Head("duplicate pseudo-header"));
        }
        continue;
      }
      regular = true;
      // Validate and extract `content-length`/`host` in this same pass.
      let field = HeaderField { name, value };
      validate_regular_request_field(&field, &mut content_length, &mut has_host)?;
      header_li.push(field);
    }
    let method = method.ok_or(Error::Head("missing :method"))?;
    check_request_parts(
      &method,
      scheme.as_deref(),
      authority.as_deref(),
      path.as_deref(),
      has_host,
    )?;
    Ok(Self {
      method,
      scheme,
      authority,
      path,
      field_li: header_li,
      content_length,
    })
  }

  /// Validates a head built by the client before it reaches the wire.
  ///
  /// # Errors
  ///
  /// Rejects an invalid pseudo-header, a connection-specific field, a malformed
  /// `content-length` and a `content-length` field that disagrees with
  /// [`RequestHead::content_length`].
  pub fn validate(&self) -> Result<()> {
    // Borrow the same rule set the receiver uses, so a head this side accepts
    // can never be rejected by the peer.
    let mut content_length = None;
    let mut has_host = false;
    for field in &self.field_li {
      validate_regular_request_field(field, &mut content_length, &mut has_host)?;
    }
    if content_length != self.content_length {
      return Err(Error::Head("inconsistent content-length"));
    }
    check_request_parts(
      &self.method,
      self.scheme.as_deref(),
      self.authority.as_deref(),
      self.path.as_deref(),
      has_host,
    )
  }

  /// Request method as UTF-8, or empty if the field was constructed with non-UTF-8 bytes.
  #[inline]
  pub fn method_str(&self) -> &str {
    from_utf8(&self.method).unwrap_or_default()
  }

  /// Request path as UTF-8, or `/` for a CONNECT request.
  #[inline]
  pub fn path_str(&self) -> &str {
    self
      .path
      .as_deref()
      .and_then(|path| from_utf8(path).ok())
      .unwrap_or("/")
  }

  /// First regular field named `name`.
  #[inline]
  pub fn header(&self, name: &str) -> Option<&[u8]> {
    self
      .field_li
      .iter()
      .find(|field| field.name.as_slice() == name.as_bytes())
      .map(|field| field.value.as_slice())
  }

  /// Every regular field named `name`.
  pub fn header_all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a [u8]> + 'a {
    self
      .field_li
      .iter()
      .filter(move |field| field.name.as_slice() == name.as_bytes())
      .map(|field| field.value.as_slice())
  }
}

/// Rejects one regular field that RFC 9114 forbids.
fn check_regular(field: &HeaderField) -> Result<()> {
  let name = field.name.as_slice();
  if is_hop_field(name) {
    return Err(Error::Head("connection-specific field"));
  }
  if name == b"te" && !te_trailers(&field.value) {
    return Err(Error::Head("te must be trailers"));
  }
  Ok(())
}

/// Validates one regular request field and records its framing and authority
/// contributions in the same pass.
fn validate_regular_request_field(
  field: &HeaderField,
  content_length: &mut Option<u64>,
  has_host: &mut bool,
) -> Result<()> {
  let name = field.name.as_slice();
  if name.starts_with(b":") {
    return Err(Error::Head("pseudo-header after a regular field"));
  }
  validate_field(name, &field.value)?;
  check_regular(field)?;
  if name == b"content-length" {
    if content_length.is_some() {
      return Err(Error::Head("duplicate content-length"));
    }
    *content_length =
      Some(parse_decimal_u64(&field.value).ok_or(Error::Head("invalid content-length"))?);
  } else if name == b"host" && !field.value.is_empty() {
    *has_host = true;
  }
  Ok(())
}

/// Checks the pseudo-header structure of a split request.
fn check_request_parts(
  method: &[u8],
  scheme: Option<&[u8]>,
  authority: Option<&[u8]>,
  path: Option<&[u8]>,
  has_host: bool,
) -> Result<()> {
  // `is_token` and `valid_path` cover the other pseudo-header values, so
  // `:authority` is the only one that needs the byte grammar check directly.
  // `valid_authority` also rejects control bytes and non-UTF-8 bytes.
  if let Some(authority) = authority
    && !valid_authority(authority)
  {
    return Err(Error::Head("invalid :authority"));
  }
  if !is_token(method) {
    return Err(Error::Head("invalid :method"));
  }
  if method == b"CONNECT" {
    // A present `:authority` is already non-empty because `valid_authority`
    // rejected the empty form above.
    if authority.is_none() || scheme.is_some() || path.is_some() {
      return Err(Error::Head("malformed CONNECT request"));
    }
    return Ok(());
  }
  let scheme = scheme.ok_or(Error::Head("missing :scheme"))?;
  if !is_token(scheme) {
    return Err(Error::Head("invalid :scheme"));
  }
  let path = path.ok_or(Error::Head("missing :path"))?;
  // `valid_path` only admits printable ASCII, so a validated path always
  // renders as UTF-8.
  if !valid_path(path) {
    return Err(Error::Head("invalid :path"));
  }
  if is_http_scheme(scheme) && !has_authority(authority, has_host) {
    return Err(Error::Head("missing :authority"));
  }
  Ok(())
}

/// Whether the request names a non-empty authority through `:authority` or
/// `host`.
///
/// [`validate_regular_request_field`] validates every field before this runs,
/// so a recorded `host` is already non-empty and OWS-free.
#[inline]
fn has_authority(authority: Option<&[u8]>, has_host: bool) -> bool {
  authority.is_some_and(|value| !value.is_empty()) || has_host
}

/// Decoded response head.
#[derive(Debug, Clone)]
pub struct ResponseHead {
  /// `:status` value.
  pub status: u16,
  /// Regular fields in wire order.
  pub field_li: Vec<HeaderField>,
}

impl ResponseHead {
  /// Builds an empty head with `status`.
  #[inline]
  pub fn new(status: u16) -> Self {
    Self {
      status,
      field_li: Vec::new(),
    }
  }

  /// Appends one regular field.
  #[inline]
  pub fn header(mut self, name: impl Into<LocalBuf>, value: impl Into<LocalBuf>) -> Self {
    self.field_li.push(HeaderField::new(name, value));
    self
  }

  /// Validates a head built by the server before it reaches the wire.
  ///
  /// # Errors
  ///
  /// Rejects an out-of-range `:status`, an uppercase or malformed field name,
  /// a value carrying CR, LF or NUL, a connection-specific field, a duplicated
  /// `content-length` and a `content-length` value that is not a decimal.
  pub fn validate(&self) -> Result<()> {
    if !(100..=599).contains(&self.status) {
      return Err(Error::Head(":status out of range"));
    }
    // The receiver parser is the single rule set; the sender must never emit a
    // head the same parser would reject.
    let mut content_length = None;
    for field in &self.field_li {
      if field.name.as_slice().starts_with(b":") {
        return Err(Error::Head("invalid response pseudo-header"));
      }
      check_response_field(field, &mut content_length)?;
    }
    Ok(())
  }

  /// Builds the QPACK field list, with `:status` first.
  pub fn into_field_li(self) -> Vec<HeaderField> {
    let mut field_li = Vec::with_capacity(self.field_li.len() + 1);
    let mut num = Buffer::new();
    field_li.push(HeaderField::new(
      LocalBuf::from_static(b":status"),
      LocalBuf::copy_from_slice(num.format(self.status).as_bytes()),
    ));
    field_li.extend(self.field_li);
    field_li
  }
}

/// Splits a decoded response field section into status and regular fields.
///
/// # Errors
///
/// Rejects a missing or repeated `:status`, another pseudo-header, a status
/// outside 100..=599, a repeated `content-length` and a field count above
/// `max_header_cnt`. Connection-specific fields are rejected.
pub fn response_from_field(
  field_li: Vec<HeaderField>,
  max_header_cnt: usize,
) -> Result<(u16, Vec<HeaderField>)> {
  let (status, header_li, _) = response_parts_from_field(field_li, max_header_cnt)?;
  Ok((status, header_li))
}

/// Status, regular fields and declared body length of one response section.
pub(crate) type ResponseParts = (u16, Vec<HeaderField>, Option<u64>);

/// Splits a decoded response field section and reports its declared body
/// length through the third tuple item.
pub(crate) fn response_parts_from_field(
  field_li: Vec<HeaderField>,
  max_header_cnt: usize,
) -> Result<ResponseParts> {
  if field_li.len() > max_header_cnt {
    return Err(Error::Head("too many fields"));
  }
  let mut status = None;
  let mut regular = false;
  let mut header_li = Vec::with_capacity(field_li.len());
  let mut content_length = None;
  for field in field_li {
    if let Some(rest) = field.name.strip_prefix(b":") {
      if regular || rest != b"status" {
        return Err(Error::Head("invalid response pseudo-header"));
      }
      validate_field(&field.name, &field.value)?;
      let code = parse_status_code(&field.value).ok_or(Error::Head("invalid :status"))?;
      if status.replace(code).is_some() {
        return Err(Error::Head("duplicate :status"));
      }
      continue;
    }
    regular = true;
    check_response_field(&field, &mut content_length)?;
    header_li.push(field);
  }
  Ok((
    status.ok_or(Error::Head("missing :status"))?,
    header_li,
    content_length,
  ))
}

/// Rejects one regular response field that RFC 9114 forbids and records a
/// `content-length` occurrence.
fn check_response_field(field: &HeaderField, content_length: &mut Option<u64>) -> Result<()> {
  validate_field(&field.name, &field.value)?;
  if !h2_response_name_ok(&field.name) {
    return Err(Error::Head("connection-specific response field"));
  }
  if field.name.as_slice() == b"content-length" {
    if content_length.is_some() {
      return Err(Error::Head("duplicate content-length"));
    }
    *content_length =
      Some(parse_decimal_u64(&field.value).ok_or(Error::Head("invalid content-length"))?);
  }
  Ok(())
}

/// Validates one trailer section and returns its regular fields.
///
/// # Errors
///
/// Rejects a pseudo-header, a framing field, a connection-specific field and a
/// field count above `max_header_cnt`.
pub fn trailer_from_field(
  field_li: Vec<HeaderField>,
  max_header_cnt: usize,
) -> Result<Vec<HeaderField>> {
  if field_li.len() > max_header_cnt {
    return Err(Error::Head("too many trailer fields"));
  }
  for field in &field_li {
    if field.name.first() == Some(&b':') {
      return Err(Error::Head("pseudo-header in trailers"));
    }
    validate_field(&field.name, &field.value)?;
    if is_forbidden_trailer(&field.name) {
      return Err(Error::Head("field forbidden in trailers"));
    }
  }
  Ok(field_li)
}
