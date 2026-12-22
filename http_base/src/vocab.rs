//! HTTP method and status-code vocabulary shared by the client, the server and
//! every protocol layer.
//!
//! [`Method`] names only the methods the router can match; an arbitrary RFC
//! 9110 token stays [`Method::Other`] and its wire spelling is carried by the
//! message that received it. [`StatusCode`] owns the canonical reason table and
//! the class predicates so the request and response sides never disagree.

use core::fmt::{Display, Formatter, Result as FmtResult};

use crate::grammar::bodyless_status;

/// Request method.
///
/// Only the methods a router can match are named; any other RFC 9110 token
/// becomes [`Method::Other`]. The exact token is kept by the peer that parsed
/// it, so this enum stays `Copy` and allocation free.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
  /// `GET`.
  Get,
  /// `POST`.
  Post,
  /// `PUT`.
  Put,
  /// `DELETE`.
  Delete,
  /// `HEAD`.
  Head,
  /// `OPTIONS`.
  Options,
  /// `PATCH`.
  Patch,
  /// Any other method token.
  Other,
}

impl Method {
  /// Maps a wire method token to its enum variant.
  #[inline]
  pub fn from_bytes(raw: &[u8]) -> Self {
    match raw {
      b"GET" => Self::Get,
      b"POST" => Self::Post,
      b"PUT" => Self::Put,
      b"DELETE" => Self::Delete,
      b"HEAD" => Self::Head,
      b"OPTIONS" => Self::Options,
      b"PATCH" => Self::Patch,
      _ => Self::Other,
    }
  }

  /// Wire spelling of a named method, or an empty string for [`Method::Other`].
  #[inline]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Get => "GET",
      Self::Post => "POST",
      Self::Put => "PUT",
      Self::Delete => "DELETE",
      Self::Head => "HEAD",
      Self::Options => "OPTIONS",
      Self::Patch => "PATCH",
      Self::Other => "",
    }
  }

  /// Whether the method asks the server to omit the response body.
  #[inline]
  pub const fn is_head(self) -> bool {
    matches!(self, Self::Head)
  }

  /// Whether repeating the method cannot change server state.
  ///
  /// RFC 9110 section 9.2.2 makes `PUT` and `DELETE` idempotent while `POST`
  /// and an unknown extension method are not.
  #[inline]
  pub const fn is_idempotent(self) -> bool {
    matches!(
      self,
      Self::Get | Self::Head | Self::Put | Self::Delete | Self::Options
    )
  }
}

impl Display for Method {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.write_str(self.as_str())
  }
}

/// Response status code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StatusCode(u16);

impl StatusCode {
  /// `200 OK`.
  pub const OK: Self = Self(200);
  /// `201 Created`.
  pub const CREATED: Self = Self(201);
  /// `202 Accepted`.
  pub const ACCEPTED: Self = Self(202);
  /// `204 No Content`.
  pub const NO_CONTENT: Self = Self(204);
  /// `301 Moved Permanently`.
  pub const MOVED_PERMANENTLY: Self = Self(301);
  /// `302 Found`.
  pub const FOUND: Self = Self(302);
  /// `304 Not Modified`.
  pub const NOT_MODIFIED: Self = Self(304);
  /// `307 Temporary Redirect`.
  pub const TEMPORARY_REDIRECT: Self = Self(307);
  /// `308 Permanent Redirect`.
  pub const PERMANENT_REDIRECT: Self = Self(308);
  /// `400 Bad Request`.
  pub const BAD_REQUEST: Self = Self(400);
  /// `401 Unauthorized`.
  pub const UNAUTHORIZED: Self = Self(401);
  /// `403 Forbidden`.
  pub const FORBIDDEN: Self = Self(403);
  /// `404 Not Found`.
  pub const NOT_FOUND: Self = Self(404);
  /// `405 Method Not Allowed`.
  pub const METHOD_NOT_ALLOWED: Self = Self(405);
  /// `408 Request Timeout`.
  pub const REQUEST_TIMEOUT: Self = Self(408);
  /// `409 Conflict`.
  pub const CONFLICT: Self = Self(409);
  /// `413 Payload Too Large`.
  pub const PAYLOAD_TOO_LARGE: Self = Self(413);
  /// `415 Unsupported Media Type`.
  pub const UNSUPPORTED_MEDIA_TYPE: Self = Self(415);
  /// `417 Expectation Failed`.
  pub const EXPECTATION_FAILED: Self = Self(417);
  /// `422 Unprocessable Entity`.
  pub const UNPROCESSABLE_ENTITY: Self = Self(422);
  /// `429 Too Many Requests`.
  pub const TOO_MANY_REQUESTS: Self = Self(429);
  /// `431 Request Header Fields Too Large`.
  pub const HEADER_TOO_LARGE: Self = Self(431);
  /// `500 Internal Server Error`.
  pub const INTERNAL_SERVER_ERROR: Self = Self(500);
  /// `501 Not Implemented`.
  pub const NOT_IMPLEMENTED: Self = Self(501);
  /// `502 Bad Gateway`.
  pub const BAD_GATEWAY: Self = Self(502);
  /// `503 Service Unavailable`.
  pub const SERVICE_UNAVAILABLE: Self = Self(503);
  /// `504 Gateway Timeout`.
  pub const GATEWAY_TIMEOUT: Self = Self(504);

  /// Builds a status from its numeric code.
  #[inline]
  pub const fn from_u16(code: u16) -> Self {
    Self(code)
  }

  /// Numeric code.
  #[inline]
  pub const fn as_u16(self) -> u16 {
    self.0
  }

  /// Whether the code is in the `2xx` class.
  #[inline]
  pub const fn is_success(self) -> bool {
    self.0 >= 200 && self.0 < 300
  }

  /// Whether the code forbids a response body.
  #[inline]
  pub const fn is_bodyless(self) -> bool {
    bodyless_status(self.0)
  }

  /// Canonical reason phrase.
  #[inline]
  pub const fn reason(self) -> &'static str {
    match self.0 {
      100 => "Continue",
      101 => "Switching Protocols",
      200 => "OK",
      201 => "Created",
      202 => "Accepted",
      203 => "Non-Authoritative Information",
      204 => "No Content",
      205 => "Reset Content",
      206 => "Partial Content",
      301 => "Moved Permanently",
      302 => "Found",
      303 => "See Other",
      304 => "Not Modified",
      307 => "Temporary Redirect",
      308 => "Permanent Redirect",
      400 => "Bad Request",
      401 => "Unauthorized",
      403 => "Forbidden",
      404 => "Not Found",
      405 => "Method Not Allowed",
      406 => "Not Acceptable",
      408 => "Request Timeout",
      409 => "Conflict",
      410 => "Gone",
      411 => "Length Required",
      412 => "Precondition Failed",
      413 => "Payload Too Large",
      414 => "URI Too Long",
      415 => "Unsupported Media Type",
      416 => "Range Not Satisfiable",
      417 => "Expectation Failed",
      418 => "I'm a teapot",
      422 => "Unprocessable Entity",
      425 => "Too Early",
      426 => "Upgrade Required",
      428 => "Precondition Required",
      429 => "Too Many Requests",
      431 => "Request Header Fields Too Large",
      451 => "Unavailable For Legal Reasons",
      500 => "Internal Server Error",
      501 => "Not Implemented",
      502 => "Bad Gateway",
      503 => "Service Unavailable",
      504 => "Gateway Timeout",
      505 => "HTTP Version Not Supported",
      _ => "Unknown",
    }
  }
}

impl Display for StatusCode {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    Display::fmt(&self.0, f)
  }
}

impl From<u16> for StatusCode {
  #[inline]
  fn from(code: u16) -> Self {
    Self(code)
  }
}

impl From<StatusCode> for u16 {
  #[inline]
  fn from(code: StatusCode) -> Self {
    code.0
  }
}
