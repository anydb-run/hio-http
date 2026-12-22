//! The same Accept-Encoding lists exercised over each protocol.

use super::decode;

type Case = (&'static [&'static str], Option<&'static str>);

pub const CASE_LI: &[Case] = &[
  (
    &["*", "br;q=0", "gzip;q=0", "deflate;q=0", "zstd;q=0"],
    None,
  ),
  (&["*, br;q=0, gzip;q=0, deflate;q=0, zstd;q=0"], None),
  (&["*", "br;q=0", "gzip;q=0", "deflate;q=0"], Some("zstd")),
  (
    &["*;q=0", "br;q=0", "zstd;q=0", "deflate;q=0", "gzip"],
    Some("gzip"),
  ),
];

pub fn plain() -> String {
  "a".repeat(4096)
}

pub fn check_body(expected: Option<&str>, body: &[u8]) {
  let plain = plain();
  match expected {
    Some(coding) => assert_eq!(decode(coding, body), plain.as_bytes()),
    None => assert_eq!(body, plain.as_bytes()),
  }
}
