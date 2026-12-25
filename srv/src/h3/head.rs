//! Converts a decoded HTTP/3 request head into the shared request model.
//!
//! The HTTP/3 layer already validated the QPACK field grammar and the
//! pseudo-header rules. This module folds the result into the synthetic
//! HTTP/1.1-shaped head that the router, middleware and every accessor read, so
//! HTTP/1.1, HTTP/2 and HTTP/3 share one request type. One validating pass runs
//! before the head buffer is allocated; a copy-only pass then writes it.

use hio_h3::RequestHead as H3Head;

use crate::{
  h1::{FIELD_LINE_OVERHEAD, HeadBuild, RequestHead, head_byte_from_fields},
  http::{TXT_DUP_HOST, TXT_EMPTY_HOST, Version},
};

/// Text returned when `:authority` disagrees with `host`.
const TXT_BAD_AUTHORITY: &str = "authority disagrees with host";

/// Builds the shared request head.
///
/// # Errors
///
/// Returns a static description when the field set repeats or empties `host` or
/// when `:authority` disagrees with `host`.
pub(crate) fn build_request(head: &H3Head) -> Result<RequestHead, &'static str> {
  let Some(target) = head.path.as_deref().or(head.authority.as_deref()) else {
    return Err("missing request target");
  };
  // One validating pass: `hio_h3` already checked the grammar, so this only
  // enforces the `host` rules and sizes the buffer before anything is
  // allocated.
  let mut host = None;
  let mut field_byte = 0usize;
  for field in &head.field_li {
    let name = field.name.as_slice();
    let value = field.value.as_slice();
    // The value is OWS-free, so its wire form is exactly name, value and one
    // field line.
    field_byte += name.len() + value.len() + FIELD_LINE_OVERHEAD;
    if name == b"host" {
      if host.is_some() {
        return Err(TXT_DUP_HOST);
      }
      if value.is_empty() {
        return Err(TXT_EMPTY_HOST);
      }
      host = Some(value);
    }
  }
  if let (Some(authority), Some(host)) = (head.authority.as_deref(), host)
    && !authority.eq_ignore_ascii_case(host)
  {
    return Err(TXT_BAD_AUTHORITY);
  }
  let mut out = HeadBuild::new(
    &head.method,
    target,
    head_byte_from_fields(&head.method, target, head.authority.as_deref(), field_byte),
  )
  .ok_or("request head too large")?;
  // The fields already passed validation, so this pass only copies.
  for field in &head.field_li {
    out
      .push_clean_field(field.name.as_slice(), field.value.as_slice())
      .ok_or("request head too large")?;
  }
  out
    .finish(
      head.authority.as_deref(),
      host.is_some(),
      Version::Http3,
      head.content_length,
    )
    .ok_or("request head too large")
}
