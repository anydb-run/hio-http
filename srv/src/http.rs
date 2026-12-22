//! Protocol vocabulary shared by the parser, router and response writer.

use std::borrow::Cow;

#[cfg(any(feature = "h2", feature = "h3"))]
use hio_http_base::grammar::h2_field_str_err;
#[cfg(any(test, feature = "h2", feature = "h3"))]
use hio_http_base::grammar::h2_response_field_ok;
use smallvec::SmallVec;

/// Text returned for a duplicate `host` field.
#[cfg(feature = "h3")]
pub(crate) const TXT_DUP_HOST: &str = "duplicate host field";
/// Text returned for an empty `host` field.
#[cfg(feature = "h3")]
pub(crate) const TXT_EMPTY_HOST: &str = "empty host field";

/// One response header field.
pub type HeaderPair = (Cow<'static, str>, Cow<'static, str>);

/// Response header list with inline storage for the common few fields.
pub type HeaderLi = SmallVec<[HeaderPair; 8]>;

/// Lower-cases a field name only when it contains uppercase bytes.
#[cfg(any(test, feature = "h2", feature = "h3"))]
pub(crate) fn lower_field_name(name: &str) -> Cow<'_, str> {
  if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
    Cow::Owned(name.to_ascii_lowercase())
  } else {
    Cow::Borrowed(name)
  }
}

/// Whether a handler field may be written on an HTTP/2 or HTTP/3 response.
///
/// `name` is already lower-cased. Framing fields are owned by the writer and
/// connection-specific fields are forbidden by RFC 9113 section 8.2.2.
#[cfg(any(test, feature = "h2", feature = "h3"))]
pub(crate) fn response_field_ok(name: &str, val: &str) -> bool {
  name != "content-length" && h2_response_field_ok(name.as_bytes(), val.as_bytes())
}

/// Reports a user field that the response encoder drops as syntactically
/// invalid.
///
/// A malformed name or value is a handler bug, not a framing decision, so the
/// encoder keeps sending the rest of the response but leaves a trace instead of
/// silently swallowing the field. Framing and connection-specific fields are
/// dropped by design and never reach this helper.
pub(crate) fn drop_invalid_field(name: &str) {
  log::warn!("dropping invalid response field: {name}");
}

/// Lower-cases and validates one response field for HTTP/2 or HTTP/3.
///
/// Returns the lower-cased name to encode, or `None` when the field is
/// forbidden. A syntactically invalid field is logged and dropped; a
/// connection-specific or framing field is dropped silently.
#[cfg(any(feature = "h2", feature = "h3"))]
pub(crate) fn keep_response_field<'a>(name: &'a str, val: &'a str) -> Option<Cow<'a, str>> {
  let name = lower_field_name(name);
  if !response_field_ok(&name, val) {
    if h2_field_str_err(&name, val).is_some() {
      drop_invalid_field(&name);
    }
    return None;
  }
  Some(name)
}

/// Protocol version of a parsed request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Version {
  /// HTTP/1.0.
  Http10,
  /// HTTP/1.1.
  Http11,
  /// HTTP/2.
  Http2,
  /// HTTP/3.
  Http3,
}

pub(crate) use hio_http_base::vocab::{Method, StatusCode};

/// Negotiated content coding carried into a response writer.
#[cfg(feature = "compress")]
pub(crate) use crate::compress::RespCompress;

/// No-op placeholder when the `compress` feature is off.
#[cfg(not(feature = "compress"))]
#[derive(Clone, Copy, Debug)]
pub(crate) struct RespCompress {
  /// Makes the placeholder a data type, so `Default` is the idiomatic
  /// constructor instead of a unit-struct literal at every call site.
  _priv: (),
}

#[cfg(not(feature = "compress"))]
impl RespCompress {
  /// Keeps the opt-out flag, which has no effect without the feature.
  pub(crate) const fn with_no_compress(self, _no_compress: bool) -> Self {
    self
  }
}

#[cfg(not(feature = "compress"))]
impl Default for RespCompress {
  /// Compression unavailable: the placeholder is already the identity value.
  fn default() -> Self {
    Self { _priv: () }
  }
}

/// Keeps a status inside the final-response range.
///
/// One helper serves the HTTP/1.1 writer and the HTTP/2 head encoder, so both
/// transports clamp a handler status the same way. A 1xx response is not a
/// final response, and this server has no interim-response API, so it becomes
/// an internal error instead of desynchronizing the client.
#[inline]
pub(crate) fn clamp_status(status: StatusCode) -> StatusCode {
  if (200..=599).contains(&status.as_u16()) {
    status
  } else {
    StatusCode::INTERNAL_SERVER_ERROR
  }
}

#[cfg(all(test, feature = "h2", feature = "h3"))]
#[path = "../tests/unit/http_ows.rs"]
mod ows_test;

#[cfg(test)]
#[path = "../tests/unit/http_field.rs"]
mod field_test;

#[cfg(test)]
#[path = "../tests/unit/log_capture.rs"]
pub(crate) mod log_capture;
