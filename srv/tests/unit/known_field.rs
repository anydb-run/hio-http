//! Length dispatch of every known request field.

use hio_buf::LocalBuf;
use hio_http1::HeadScan;

use super::{
  ACCEPT_ENCODING, CONNECTION, CONTENT_ENCODING, CONTENT_LEN, COOKIE, EXPECT, HOST, HeadParse,
  KNOWN_FIELD_CNT, Known, ORIGIN, TRANSFER_ENCODING, known_field,
};
use crate::h1::{DEFAULT_MAX_FIELD_CNT, DEFAULT_MAX_HEAD_LEN, RequestHead};

/// One known request field: wire name, slot and semantic class predicate.
struct KnownField {
  /// Wire name in lower case.
  name: &'static str,
  /// Slot the dispatch must return.
  slot: usize,
  /// Predicate matching the semantic class the dispatch must return.
  kind: fn(Known) -> bool,
}

/// Every known request field.
///
/// The table length is the slot count, so adding a known field without a row
/// fails to compile.
const KNOWN_FIELD_LI: [KnownField; KNOWN_FIELD_CNT] = [
  KnownField {
    name: "host",
    slot: HOST,
    kind: |kind| matches!(kind, Known::Host),
  },
  KnownField {
    name: "cookie",
    slot: COOKIE,
    kind: |kind| matches!(kind, Known::Other),
  },
  KnownField {
    name: "origin",
    slot: ORIGIN,
    kind: |kind| matches!(kind, Known::Other),
  },
  KnownField {
    name: "expect",
    slot: EXPECT,
    kind: |kind| matches!(kind, Known::Other),
  },
  KnownField {
    name: "connection",
    slot: CONNECTION,
    kind: |kind| matches!(kind, Known::Connection),
  },
  KnownField {
    name: "content-length",
    slot: CONTENT_LEN,
    kind: |kind| matches!(kind, Known::ContentLen),
  },
  KnownField {
    name: "transfer-encoding",
    slot: TRANSFER_ENCODING,
    kind: |kind| matches!(kind, Known::TransferEncoding),
  },
  KnownField {
    name: "accept-encoding",
    slot: ACCEPT_ENCODING,
    kind: |kind| matches!(kind, Known::Other),
  },
  KnownField {
    name: "content-encoding",
    slot: CONTENT_ENCODING,
    kind: |kind| matches!(kind, Known::Other),
  },
];

/// `name` with the first byte upper-cased and the rest left alone.
fn mixed_case(name: &str) -> String {
  let mut out = String::with_capacity(name.len());
  out.push_str(&name[..1].to_ascii_uppercase());
  out.push_str(&name[1..]);
  out
}

#[test]
fn known_field_maps_every_name_in_every_case() {
  let mut seen = [false; KNOWN_FIELD_CNT];
  for field in KNOWN_FIELD_LI {
    assert!(
      !seen[field.slot],
      "{} reuses slot {}",
      field.name, field.slot
    );
    seen[field.slot] = true;
    for variant in [
      field.name.to_owned(),
      field.name.to_ascii_uppercase(),
      mixed_case(field.name),
    ] {
      let Some((got, kind)) = known_field(variant.as_bytes()) else {
        panic!("{variant} is not dispatched");
      };
      assert_eq!(got, field.slot, "{variant} lands in the wrong slot");
      assert!((field.kind)(kind), "{variant} has the wrong class");
    }
  }
  assert!(seen.iter().all(|&hit| hit), "a known slot is unreachable");
}

#[test]
fn known_field_rejects_names_that_share_a_known_length() {
  for name in [
    "",
    "hosts",
    "cooki",
    "cookie!",
    "origin!",
    "expect!",
    "connexion",
    "content-lengt",
    "transfer-encodin",
    "accept-encodin",
    "content-encodin",
  ] {
    assert!(known_field(name.as_bytes()).is_none(), "{name} matched");
  }
}

/// Parses one complete HTTP/1.1 request head into its request model.
fn parse(raw: &[u8]) -> RequestHead {
  let mut scan = HeadScan::new(
    HeadParse::new(),
    DEFAULT_MAX_HEAD_LEN,
    DEFAULT_MAX_FIELD_CNT,
  );
  let meta = scan.feed(raw).expect("valid head").expect("complete head");
  RequestHead::new(LocalBuf::copy_from_slice(&raw[..meta.head_len]), meta)
}

#[test]
fn target_authority_takes_precedence_over_host() {
  let head = parse(b"GET http://example.org:80/a?b HTTP/1.1\r\nHost: proxy\r\n\r\n");
  assert_eq!(head.authority(), Some("example.org:80"));
  let head = parse(b"CONNECT [::1]:443 HTTP/1.1\r\nHost: proxy\r\n\r\n");
  assert_eq!(head.authority(), Some("[::1]:443"));
  let head = parse(b"OPTIONS * HTTP/1.1\r\nHost: proxy\r\n\r\n");
  assert_eq!(head.authority(), Some("proxy"));
}

/// Every value `name` has when the whole field list is scanned.
fn full_scan<'a>(head: &'a RequestHead, name: &str) -> Vec<&'a str> {
  head
    .field_li()
    .filter(|(field, _)| field.eq_ignore_ascii_case(name))
    .map(|(_, val)| val)
    .collect()
}

#[test]
fn header_all_starts_at_the_known_index() {
  // Repeated known fields sit first, in the middle and last; unknown fields of
  // every position interleave with them.
  let head = parse(
    b"GET / HTTP/1.1\r\norigin: a\r\nX-A: 1\r\nHost: x\r\nCookie: c\r\n\
      origin: b\r\nX-B: 2\r\ncookie: d\r\nExpect: 100-continue\r\n\r\n",
  );
  for name in [
    "origin",
    "cookie",
    "host",
    "expect",
    "connection",
    "content-length",
    "transfer-encoding",
    "x-a",
    "X-B",
    "missing",
  ] {
    assert_eq!(
      head.header_all(name).collect::<Vec<_>>(),
      full_scan(&head, name),
      "field {name}"
    );
  }
  assert_eq!(head.header_all("origin").collect::<Vec<_>>(), ["a", "b"]);
  assert_eq!(head.header_all("cookie").collect::<Vec<_>>(), ["c", "d"]);
  assert_eq!(head.header_all("host").collect::<Vec<_>>(), ["x"]);
  assert_eq!(head.header_all("ORIGIN").collect::<Vec<_>>(), ["a", "b"]);
}

#[test]
fn header_all_is_empty_for_an_absent_known_field() {
  // `cookie` and `expect` share the length of the absent `origin`, so a lookup
  // that ignored the known index would still have to compare them.
  let head =
    parse(b"GET / HTTP/1.1\r\nHost: x\r\nCookie: c\r\nExpect: 100-continue\r\nX-A: 1\r\n\r\n");
  for name in ["origin", "Origin", "ORIGIN", "connection", "content-length"] {
    assert_eq!(
      head.header_all(name).count(),
      0,
      "{name} must have no value"
    );
  }
  assert_eq!(head.header_all("cookie").collect::<Vec<_>>(), ["c"]);
}
