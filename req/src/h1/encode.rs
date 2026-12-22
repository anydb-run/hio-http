//! Request-head encoding and write helpers.

use hio_buf::LocalBufMut;
use hio_http_base::grammar::{has_bad_field_ctl, is_token, valid_path};
use hio_http1::text::{TXT_BAD_NAME, TXT_BAD_TARGET, TXT_BAD_VALUE};
use itoa::Buffer;

use crate::error::{ReqError, Result};

/// Fast check whether `method` is a standard uppercase HTTP method token.
#[inline]
fn is_valid_method(method: &str) -> bool {
  matches!(
    method,
    "GET" | "POST" | "PUT" | "DELETE" | "HEAD" | "PATCH" | "OPTIONS"
  ) || is_token(method.as_bytes())
}

/// Borrowed HTTP/1.1 request head specification for direct formatting into a
/// reusable buffer.
pub(crate) struct HeadSpec<'a, I> {
  /// HTTP method token.
  pub method: &'a str,
  /// Origin-form request target.
  pub target: &'a str,
  /// Optional synthesized `host` header `(name, optional_port)`.
  pub host: Option<(&'a str, Option<u16>)>,
  /// Optional synthesized `content-length` value.
  pub content_len: Option<u64>,
  /// Forwarded caller headers (already filtered for conflicts).
  pub header_li: I,
}

/// Writes one request line, optional synthesized `host` / `content-length`,
/// and field iterator into `dst` with zero intermediate heap allocations.
pub(crate) fn encode_head_spec<'a, I>(dst: &mut LocalBufMut, spec: HeadSpec<'a, I>) -> Result<()>
where
  I: IntoIterator<Item = (&'a str, &'a str)>,
{
  let HeadSpec {
    method,
    target,
    host,
    content_len,
    header_li,
  } = spec;
  if !is_valid_method(method) {
    return Err(ReqError::InvalidMethod);
  }
  if !valid_path(target.as_bytes()) {
    return Err(ReqError::InvalidHeader(TXT_BAD_TARGET));
  }
  dst.reserve(method.len() + target.len() + 64);
  dst.put_slice(method.as_bytes());
  dst.put_u8(b' ');
  dst.put_slice(target.as_bytes());
  dst.put_slice(b" HTTP/1.1\r\n");
  let mut num = Buffer::new();
  if let Some((host_name, port)) = host {
    if has_bad_field_ctl(host_name.as_bytes()) {
      return Err(ReqError::Smuggling(TXT_BAD_VALUE));
    }
    dst.put_slice(b"host: ");
    dst.put_slice(host_name.as_bytes());
    if let Some(port) = port {
      dst.put_u8(b':');
      dst.put_slice(num.format(port).as_bytes());
    }
    dst.put_slice(b"\r\n");
  }
  if let Some(len) = content_len {
    dst.put_slice(b"content-length: ");
    dst.put_slice(num.format(len).as_bytes());
    dst.put_slice(b"\r\n");
  }
  for (name, val) in header_li {
    if !is_token(name.as_bytes()) {
      return Err(ReqError::InvalidHeader(TXT_BAD_NAME));
    }
    if has_bad_field_ctl(val.as_bytes()) {
      return Err(ReqError::Smuggling(TXT_BAD_VALUE));
    }
    dst.put_slice(name.as_bytes());
    dst.put_slice(b": ");
    dst.put_slice(val.as_bytes());
    dst.put_slice(b"\r\n");
  }
  dst.put_slice(b"\r\n");
  Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/h1_encode.rs"]
mod test;
