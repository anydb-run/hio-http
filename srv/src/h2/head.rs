//! HTTP/2 request-head validation and response-head encoding.

use std::borrow::Cow;

use hio_buf::{LocalBuf, LocalBufMut};
use hio_h2::hpack::{HpackEncoder, HpackField};
use hio_http_base::{
  field::{scan_pseudo, validate_request_pseudo},
  grammar::{h2_request_field_ok, parse_decimal_u64},
};
use itoa::Buffer;
use smallvec::SmallVec;

use crate::{
  h1::{FIELD_LINE_OVERHEAD, HeadBuild, RequestHead, head_byte_from_fields},
  http::{HeaderLi, StatusCode, Version, keep_response_field},
};

#[cfg(test)]
#[path = "../../tests/unit/h2_head.rs"]
mod tests;

/// A validated request head and its declared `content-length`, if any.
pub(super) type HeadWithLen = (RequestHead, Option<u64>);

/// Decodes one validated request head into the shared request model.
///
/// The pseudo-header set is checked against RFC 9113 section 8.3 and the
/// regular fields are folded into a synthetic HTTP/1.1-shaped head, so the
/// router, middleware and every accessor keep sharing one head type. The
/// decoded field list is already bounded, so the synthetic form carries no
/// second byte ceiling: its framing overhead must not reject a head that fits
/// the advertised limit.
pub(crate) fn build_request(field_li: &[HpackField]) -> Option<HeadWithLen> {
  // One validating pass over the whole block: the scanner owns the pseudo-header
  // order and duplicate rules, and the closure validates, folds and sizes each
  // regular field, so nothing is allocated before every check passed.
  let mut content_len = None;
  let mut host = None;
  let mut field_byte = 0usize;
  let pseudo = scan_pseudo(
    field_li
      .iter()
      .map(|field| (field.name.as_slice(), field.val.as_slice())),
    |name, val| {
      if !h2_request_field_ok(name, val) {
        return Err(());
      }
      // `h2_request_field_ok` rejects surrounding OWS, so the wire form of the
      // field is exactly its name, value and one field line.
      field_byte += name.len() + val.len() + FIELD_LINE_OVERHEAD;
      if name == b"content-length" {
        if content_len.is_some() {
          return Err(());
        }
        content_len = Some(parse_decimal_u64(val).ok_or(())?);
      } else if name == b"host" {
        // `h2_request_field_ok` already rejected surrounding OWS, so the value
        // is used as is and only the empty form is unusable.
        if host.is_some() || val.is_empty() {
          return Err(());
        }
        host = Some(val);
      }
      Ok(())
    },
  )
  .ok()?;

  let method = validate_request_pseudo(&pseudo).ok()?;
  let target = pseudo.path.or(pseudo.authority)?;

  // Reject an illegal `host`/`:authority` pair before the head buffer exists.
  if method != b"CONNECT" {
    if let Some(authority) = pseudo.authority {
      if let Some(host) = host
        && !authority.eq_ignore_ascii_case(host)
      {
        return None;
      }
    } else if host.is_none() {
      // RFC 9113 section 8.3.1: a request with an authority component carries
      // `:authority`; a `Host` field is the only accepted substitute.
      return None;
    }
  }

  // `scan_pseudo` already rejected every pseudo-header after a regular field,
  // so the regular suffix needs no per-field `:` filter and no second scan.
  let pseudo_cnt = field_li
    .iter()
    .take_while(|field| field.name.first() == Some(&b':'))
    .count();
  let mut out = HeadBuild::new(
    method,
    target,
    head_byte_from_fields(method, target, pseudo.authority, field_byte),
  );
  for field in &field_li[pseudo_cnt..] {
    out.push_clean_field(field.name.as_slice(), field.val.as_slice());
  }

  Some((
    out.finish(
      pseudo.authority,
      host.is_some(),
      Version::Http2,
      content_len,
    ),
    content_len,
  ))
}

/// Per-field overhead of the RFC 9113 section 6.5.2 header-list size.
const FIELD_OVERHEAD: usize = 32;

/// Size of the `:status` field, whose value is always three digits.
const STATUS_SIZE: usize = ":status".len() + 3 + FIELD_OVERHEAD;

/// Size of the `content-length` field before its decimal digits are added.
const CONTENT_LEN_BASE: usize = "content-length".len() + FIELD_OVERHEAD;

/// One filtered response field: a lower-cased name and its borrowed value.
type EncField<'a> = (Cow<'a, str>, &'a str);

/// Encodes one response head, `:status` first and regular fields after it.
///
/// A field the HTTP/2 grammar forbids is dropped instead of corrupting the
/// connection, matching the HTTP/1.1 writer. Every `set-cookie` stays its own
/// field so a client receives each cookie separately.
///
/// Returns `None` when the head exceeds the peer's
/// `SETTINGS_MAX_HEADER_LIST_SIZE`. The size is computed with the exact filter
/// the encoder applies, before any `encode_header` call: dropping a block after
/// encoding would leave dynamic-table entries the peer never decodes and
/// desynchronise every later stream.
pub(super) fn encode_response(
  encoder: &mut HpackEncoder,
  status: StatusCode,
  header_li: &HeaderLi,
  content_len: Option<u64>,
  peer_max_head: usize,
) -> Option<LocalBuf> {
  // RFC 9113 section 6.5.2 counts every emitted field, `:status` included.
  let mut size = STATUS_SIZE;
  // Filter, lower-case and validate each field exactly once, then encode the
  // surviving fields. A second filter pass would rescan every name and value
  // and reallocate each upper-case name for a copy that is immediately freed.
  let mut field_li: SmallVec<[EncField<'_>; 8]> = SmallVec::with_capacity(header_li.len());
  for (name, val) in header_li {
    let val = val.as_ref();
    let Some(name) = keep_response_field(name.as_ref(), val) else {
      continue;
    };
    size += name.len() + val.len() + FIELD_OVERHEAD;
    if size > peer_max_head {
      return None;
    }
    field_li.push((name, val));
  }
  let mut num = Buffer::new();
  let mut len_buf = Buffer::new();
  let clen = content_len
    .filter(|_| !status.is_bodyless())
    .map(|len| len_buf.format(len));
  if let Some(text) = clen {
    size += CONTENT_LEN_BASE + text.len();
    if size > peer_max_head {
      return None;
    }
  }
  let mut dst = LocalBufMut::new();
  encoder.encode_header(&mut dst, ":status", num.format(status.as_u16()));
  for (name, val) in field_li {
    encoder.encode_header(&mut dst, &name, val);
  }
  if let Some(text) = clen {
    encoder.encode_header(&mut dst, "content-length", text);
  }
  Some(dst.freeze())
}
