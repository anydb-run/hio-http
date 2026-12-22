//! Synthetic head allocation: one block from `new` through `finish`.
//!
//! The write pass trims values, so the exact byte total comes from a length-only
//! pre-scan. These tests pin the reservation and the end-to-end allocation
//! decomposition of a finished head: the buffer allocates once, and only a
//! spilled span table adds a second allocation.

use crate::{
  h1::{HeadBuild, head_byte},
  http::Version,
  test_alloc::alloc_in,
};

/// Method of the measured head.
const METHOD: &[u8] = b"POST";
/// Target of the measured head.
const TARGET: &[u8] = b"/api/v1/items?x=1";
/// Authority that supplies the synthesized `host` line.
const AUTHORITY: &[u8] = b"example.com";

/// One borrowed name/value pair.
type Pair<'a> = (&'a [u8], &'a [u8]);

/// Eight regular fields, the inline span capacity.
const FIELD_8: [Pair<'_>; 8] = [
  (b"accept", b"*/*"),
  (b"content-type", b"application/json"),
  (b"x-request-id", b"0123456789abcdef"),
  (b"user-agent", b"hio-client/1.0"),
  (b"accept-encoding", b"gzip, deflate, br"),
  (b"x-trace", b"trace-0123456789"),
  (b"cache-control", b"no-cache"),
  (b"authorization", b"Bearer token-value"),
];

/// Eight regular fields including an explicit `host`.
const FIELD_8_HOST: [Pair<'_>; 8] = [
  (b"host", AUTHORITY),
  (b"accept", b"*/*"),
  (b"content-type", b"application/json"),
  (b"x-request-id", b"0123456789abcdef"),
  (b"user-agent", b"hio-client/1.0"),
  (b"accept-encoding", b"gzip, deflate, br"),
  (b"x-trace", b"trace-0123456789"),
  (b"cache-control", b"no-cache"),
];

/// Ten regular fields including an explicit `host`, past the inline span list.
const FIELD_10: [Pair<'_>; 10] = [
  (b"host", AUTHORITY),
  (b"accept", b"*/*"),
  (b"content-type", b"application/json"),
  (b"x-request-id", b"0123456789abcdef"),
  (b"user-agent", b"hio-client/1.0"),
  (b"accept-encoding", b"gzip, deflate, br"),
  (b"x-trace", b"trace-0123456789"),
  (b"cache-control", b"no-cache"),
  (b"authorization", b"Bearer token-value"),
  (b"x-forwarded-for", b"192.0.2.1, 192.0.2.2"),
];

/// Bytes a synthetic `host` line takes.
const HOST_LINE: usize = 8;

/// Completes one head and reports its allocation count and backing length.
fn finish(field_li: &[Pair<'_>], authority: Option<&[u8]>, host_present: bool) -> (usize, usize) {
  let byte = head_byte(METHOD, TARGET, authority, field_li.iter().copied());
  alloc_in(|| {
    let mut out = HeadBuild::new(METHOD, TARGET, byte);
    for &(name, val) in field_li {
      out.push_field(name, val);
    }
    let head = out.finish(authority, host_present, Version::Http2, None);
    head.raw.len()
  })
}

#[test]
fn explicit_host_finishes_in_one_allocation() {
  let byte = head_byte(
    METHOD,
    TARGET,
    Some(AUTHORITY),
    FIELD_8_HOST.iter().copied(),
  );
  let (raw_byte, allocs) = finish(&FIELD_8_HOST, Some(AUTHORITY), true);
  // The reserved `host` line stays unused, so the head is one short line smaller.
  assert_eq!(raw_byte + AUTHORITY.len() + HOST_LINE, byte);
  assert_eq!(allocs, 1, "the finished head must allocate once");
}

#[test]
fn synthesized_host_spills_the_span_table() {
  let byte = head_byte(METHOD, TARGET, Some(AUTHORITY), FIELD_8.iter().copied());
  let (raw_byte, allocs) = finish(&FIELD_8, Some(AUTHORITY), false);
  // The synthesized `host` is the ninth span, so the span table spills.
  assert_eq!(raw_byte, byte, "the head must fill the reservation exactly");
  assert_eq!(allocs, 2, "only the span table may add an allocation");
}

#[test]
fn ten_fields_add_one_span_table_allocation() {
  let byte = head_byte(METHOD, TARGET, Some(AUTHORITY), FIELD_10.iter().copied());
  let (raw_byte, allocs) = finish(&FIELD_10, Some(AUTHORITY), true);
  // The reserved `host` line stays unused, so the head is one short line smaller.
  assert_eq!(raw_byte + AUTHORITY.len() + HOST_LINE, byte);
  assert_eq!(allocs, 2, "only the span table may add an allocation");
}
