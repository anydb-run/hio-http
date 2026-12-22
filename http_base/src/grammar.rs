//! RFC 9110 token and field-value grammar shared by every HTTP version.

use crate::simd;

/// Connection-specific fields RFC 9113 section 8.2.2 forbids.
const HOP_FIELD_LI: [&[u8]; 5] = [
  b"connection",
  b"keep-alive",
  b"proxy-connection",
  b"transfer-encoding",
  b"upgrade",
];

/// Default ceiling of the field count of one message head or field section.
pub const DEFAULT_MAX_FIELD_CNT: usize = 128;

/// Whether `name` is one of the connection-specific fields.
#[inline]
pub fn is_hop_field(name: &[u8]) -> bool {
  HOP_FIELD_LI
    .iter()
    .any(|hop| hop.eq_ignore_ascii_case(name))
}

/// Whether a field must not appear in a trailer section, compared
/// case-insensitively so both HTTP versions share one set.
#[inline]
pub fn is_forbidden_trailer(name: &[u8]) -> bool {
  is_hop_field(name)
    || name.eq_ignore_ascii_case(b"content-length")
    || name.eq_ignore_ascii_case(b"host")
    || name.eq_ignore_ascii_case(b"te")
}

/// Whether a field must stay out of a compression dynamic table.
///
/// HPACK and QPACK send credentials and cookies without indexing and set the
/// never-indexed bit, so a compression side channel or a re-encoding
/// intermediary cannot expose them (RFC 7541 section 7.1.3, RFC 9204 section
/// 7.1.3).
#[inline]
pub fn is_sensitive_field_name(name: &[u8]) -> bool {
  matches!(
    name,
    b"authorization" | b"proxy-authorization" | b"cookie" | b"set-cookie"
  )
}

/// Compile-time membership table of the RFC 9110 `tchar` set.
const TCHAR: [bool; 256] = build_tchar();

/// Builds [`TCHAR`] once at compile time.
const fn build_tchar() -> [bool; 256] {
  let mut out = [false; 256];
  let mut i = 0usize;
  while i < 256 {
    out[i] = matches!(
      i as u8,
      b'!'
        | b'#'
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
        | b'a'..=b'z'
        | b'A'..=b'Z'
    );
    i += 1;
  }
  out
}

/// Whether one byte belongs to the RFC 9110 `tchar` set.
#[inline]
pub const fn is_tchar(byte: u8) -> bool {
  TCHAR[byte as usize]
}

/// Whether `raw` is a non-empty RFC 9110 token.
#[inline]
pub fn is_token(raw: &[u8]) -> bool {
  // The table lookup has no branch and lets the compiler vectorize the scan.
  !raw.is_empty() && raw.iter().all(|&byte| TCHAR[byte as usize])
}

/// Whether `raw` holds a forbidden control byte, HTAB included.
#[inline]
pub fn has_bad_ctl(raw: &[u8]) -> bool {
  simd::has_bad_ctl(raw)
}

/// Whether `raw` holds a forbidden control byte, allowing HTAB.
#[inline]
pub fn has_bad_field_ctl(raw: &[u8]) -> bool {
  simd::has_bad_field_ctl(raw)
}

/// Why a field value fails the shared value grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldValErr {
  /// Value holds a forbidden control byte.
  Ctl,
  /// Value is not UTF-8.
  Utf8,
}

/// Validates a field value with a single vector pass.
///
/// The control byte rule is checked first, so a value that is both malformed
/// and not UTF-8 reports [`FieldValErr::Ctl`]. `core::str::from_utf8` is only
/// called after a non-ASCII byte was seen, so the usual all-ASCII value skips
/// the encoding traversal entirely.
#[inline]
pub fn validate_field_value(raw: &[u8]) -> Result<(), FieldValErr> {
  simd::field_value_err(raw)
}

/// Why a field fails the HTTP/2 field grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum H2FieldErr {
  /// Name is empty, folded to upper case or not a token.
  Name,
  /// Value starts or ends with SP or HTAB.
  Ows,
  /// Value holds a forbidden control byte.
  Ctl,
  /// Value is not UTF-8.
  Value,
}

/// Validates one HTTP/2 field whose name and value are already text.
///
/// The `&str` type already guarantees UTF-8 for both parts, so this checks
/// only the lower-case token name, the bounded value shape and the value
/// control bytes. The request send path holds every user field as text, so it
/// never repeats the encoding check that the wire decoder needs.
#[inline]
pub fn h2_field_str_err(name: &str, val: &str) -> Option<H2FieldErr> {
  h2_field_scan(name.as_bytes(), val.as_bytes())
    .or_else(|| has_bad_field_ctl(val.as_bytes()).then_some(H2FieldErr::Ctl))
}

/// Validates one HTTP/2 or HTTP/3 field name and value.
///
/// RFC 9113 section 8.2.1 requires a lower-case token name and a value that
/// neither starts nor ends with an ASCII whitespace character (SP or HTAB),
/// and treats such a field as malformed. RFC 9114 section 4.1.2 and section
/// 10.3 demand the same of HTTP/3: a value is `*field-content`, whose first and
/// last character is a `field-vchar` under RFC 9110 section 5.5, so
/// surrounding OWS is not part of a legal value. The HTTP/1.1 `field-line`
/// rule allows that OWS and trims it, but neither HTTP/2 nor HTTP/3 may.
///
/// The shared text rules make every value a control-free UTF-8 string,
/// matching the HTTP/1.1 field splitter. A non-UTF-8 name also fails the token
/// check, which accepts ASCII only, so the byte entry shares the text scan and
/// adds the value encoding check on top.
#[inline]
pub fn h2_field_err(name: &[u8], val: &[u8]) -> Option<H2FieldErr> {
  h2_field_scan(name, val).or_else(|| match validate_field_value(val) {
    Ok(()) => None,
    Err(FieldValErr::Ctl) => Some(H2FieldErr::Ctl),
    Err(FieldValErr::Utf8) => Some(H2FieldErr::Value),
  })
}

/// Name and surrounding-whitespace part of the field check.
///
/// The OWS check reads only the first and the last byte, so it adds no second
/// traversal of the value.
#[inline]
fn h2_field_scan(name: &[u8], val: &[u8]) -> Option<H2FieldErr> {
  // A single pass rejects a non-tchar byte and an upper-case ASCII letter.
  if name.is_empty()
    || name
      .iter()
      .any(|&byte| !is_tchar(byte) || byte.is_ascii_uppercase())
  {
    Some(H2FieldErr::Name)
  } else if matches!(val.first(), Some(b' ' | b'\t')) || matches!(val.last(), Some(b' ' | b'\t')) {
    Some(H2FieldErr::Ows)
  } else {
    None
  }
}

/// Whether one HTTP/2 field name and value are legal.
#[inline]
fn valid_h2_field(name: &[u8], val: &[u8]) -> bool {
  h2_field_err(name, val).is_none()
}

/// Name-only part of the response field rule: no hop-by-hop field and no `te`.
///
/// RFC 9113 section 8.2.2 forbids every connection-specific field in a
/// response; the request-only `te: trailers` exception does not apply.
#[inline]
pub fn h2_response_name_ok(name: &[u8]) -> bool {
  !is_hop_field(name) && name != b"te"
}

/// Whether one HTTP/2 response field is legal.
#[inline]
pub fn h2_response_field_ok(name: &[u8], val: &[u8]) -> bool {
  valid_h2_field(name, val) && h2_response_name_ok(name)
}

/// Whether `val` is the only `te` value an HTTP/2 or HTTP/3 peer may send.
///
/// The comparison trims surrounding OWS so an HTTP/1.1 `field-line` value can
/// be checked as it appears on the wire; HTTP/2 and HTTP/3 reject that OWS
/// before the value reaches this check.
#[inline]
pub fn te_trailers(val: &[u8]) -> bool {
  trim_ows(val).eq_ignore_ascii_case(b"trailers")
}

/// Whether one HTTP/2 request field is legal.
///
/// A request additionally rejects connection-specific fields and allows `te`
/// only with the `trailers` value.
#[inline]
pub fn h2_request_field_ok(name: &[u8], val: &[u8]) -> bool {
  valid_h2_field(name, val) && !is_hop_field(name) && (name != b"te" || te_trailers(val))
}

/// Whether one HTTP/2 trailer field is legal.
///
/// A trailer section follows the same rule as a response head and additionally
/// cannot carry `content-length` or `host`, which describe the message frame
/// and routing rather than the trailer section itself.
#[inline]
pub fn h2_trailer_field_ok(name: &[u8], val: &[u8]) -> bool {
  valid_h2_field(name, val) && !is_forbidden_trailer(name)
}

/// Trims leading and trailing SP and HTAB.
pub fn trim_ows(raw: &[u8]) -> &[u8] {
  let start = raw
    .iter()
    .position(|&byte| byte != b' ' && byte != b'\t')
    .unwrap_or(raw.len());
  let end = raw
    .iter()
    .rposition(|&byte| byte != b' ' && byte != b'\t')
    .map_or(start, |pos| pos + 1);
  &raw[start..end]
}

/// Whether `byte` may appear in the host of an authority outside a percent
/// escape.
///
/// This is the RFC 3986 `unreserved` and `sub-delims` set. It excludes every
/// control byte, the space, the colon, the slash, the brackets, the `@` and the
/// percent sign, so a validated host can be copied into a request line without
/// further escaping. `hio_req::auth` validates the escapes themselves.
#[inline]
pub const fn is_host_byte(byte: u8) -> bool {
  matches!(
    byte,
    b'a'..=b'z'
      | b'A'..=b'Z'
      | b'0'..=b'9'
      | b'-'
      | b'.'
      | b'_'
      | b'~'
      | b'!'
      | b'$'
      | b'&'
      | b'\''
      | b'('
      | b')'
      | b'*'
      | b'+'
      | b','
      | b';'
      | b'='
  )
}

/// Whether `raw` is a non-empty authority component.
///
/// The byte set is [`is_host_byte`] plus the authority delimiters
/// `% : @ [ ]`; no whitespace or control byte can pass.
#[inline]
pub fn valid_authority(raw: &[u8]) -> bool {
  !raw.is_empty()
    && raw
      .iter()
      .all(|&byte| is_host_byte(byte) || matches!(byte, b'%' | b':' | b'@' | b'[' | b']'))
}

/// Malformed port or bracket delimiter in a host authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortErr {
  /// Missing closing IPv6 bracket.
  Unclosed,
  /// Unexpected text after a closing bracket.
  Suffix,
  /// Empty or non-decimal port.
  Digit,
  /// Port exceeds the wire range.
  Range,
  /// Port zero is reserved.
  Zero,
}

impl PortErr {
  /// Description for a URL parsing error.
  pub const fn text(self) -> &'static str {
    match self {
      Self::Unclosed => "IPv6 literal is missing its closing bracket",
      Self::Suffix => "unexpected text after the IPv6 host",
      Self::Digit => "port must be decimal digits",
      Self::Range => "port is out of range",
      Self::Zero => "port must not be zero",
    }
  }
}

/// Host slice and optional explicit port of one authority.
pub type HostPort<'a> = (&'a str, Option<u16>);

/// Splits `host[:port]`, retaining IPv6 brackets. Callers validate the host
/// according to their own grammar (URL reg-name, DNS domain or IP address).
///
/// # Errors
///
/// Returns [`PortErr`] for malformed brackets or an invalid explicit port.
pub fn split_port(authority: &str) -> Result<HostPort<'_>, PortErr> {
  let (host, raw) = if authority.starts_with('[') {
    let close = authority.find(']').ok_or(PortErr::Unclosed)?;
    let (host, tail) = authority.split_at(close + 1);
    if tail.is_empty() {
      return Ok((host, None));
    }
    (host, tail.strip_prefix(':').ok_or(PortErr::Suffix)?)
  } else if let Some(pair) = authority.rsplit_once(':') {
    pair
  } else {
    return Ok((authority, None));
  };
  if raw.is_empty() || !raw.as_bytes().iter().all(u8::is_ascii_digit) {
    return Err(PortErr::Digit);
  }
  let port = raw.parse::<u16>().map_err(|_| PortErr::Range)?;
  if port == 0 {
    return Err(PortErr::Zero);
  }
  Ok((host, Some(port)))
}

/// Whether `raw` is a legal HTTP/2 or HTTP/3 `:path` value.
///
/// A path is either the asterisk form or an absolute path whose bytes are all
/// printable ASCII. SP, HTAB, control bytes and every non-ASCII byte are
/// rejected in one pass, so a validated target always renders as UTF-8.
#[inline]
pub fn valid_path(raw: &[u8]) -> bool {
  (raw == b"*" || raw.first() == Some(&b'/')) && raw.iter().all(|&byte| matches!(byte, 0x21..=0x7e))
}

/// Parses a non-empty decimal `u64`, rejecting a non-digit byte and overflow.
#[inline]
pub fn parse_decimal_u64(raw: &[u8]) -> Option<u64> {
  if raw.is_empty() {
    return None;
  }
  let mut val = 0u64;
  for &byte in raw {
    if !byte.is_ascii_digit() {
      return None;
    }
    val = val
      .checked_mul(10)
      .and_then(|cur| cur.checked_add(u64::from(byte - b'0')))?;
  }
  Some(val)
}

/// Length of an ASCII case-insensitive `http://` or `https://` prefix.
///
/// The client URL parser and the server absolute-form target splitter both
/// need the same prefix rule, so it lives here instead of in each layer.
#[inline]
pub fn scheme_prefix_len(raw: &[u8]) -> Option<usize> {
  const HTTP: &[u8] = b"http://";
  const HTTPS: &[u8] = b"https://";
  if raw.len() >= HTTP.len() && raw[..HTTP.len()].eq_ignore_ascii_case(HTTP) {
    Some(HTTP.len())
  } else if raw.len() >= HTTPS.len() && raw[..HTTPS.len()].eq_ignore_ascii_case(HTTPS) {
    Some(HTTPS.len())
  } else {
    None
  }
}

/// Parses a strict three-digit HTTP status code in `100..=599`.
///
/// Neither a leading zero nor a shorter or longer value is accepted.
#[inline]
pub fn parse_status_code(raw: &[u8]) -> Option<u16> {
  let [a, b, c] = *raw else {
    return None;
  };
  if !(a.is_ascii_digit() && b.is_ascii_digit() && c.is_ascii_digit()) {
    return None;
  }
  let code = 100 * u16::from(a - b'0') + 10 * u16::from(b - b'0') + u16::from(c - b'0');
  (100..=599).contains(&code).then_some(code)
}

/// Whether a status code never carries response content.
#[inline]
pub const fn bodyless_status(code: u16) -> bool {
  code < 200 || matches!(code, 204 | 205 | 304)
}
