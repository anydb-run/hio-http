//! RFC 9110 `Accept-Encoding` negotiation cases.

use hio_compress::{Encoding, negotiate::negotiate_iter, negotiate_accept_encoding};

const PREF: &[Encoding] = &[Encoding::Zstd, Encoding::Br, Encoding::Gzip];

fn pick(header: &[u8]) -> Option<Encoding> {
  negotiate_accept_encoding(&[header], PREF)
}

#[test]
fn iterator_accepts_a_late_wildcard_override() {
  let field_li = ["*", "br;q=0", "gzip;q=0", "deflate;q=0", "zstd;q=0"];
  assert_eq!(
    negotiate_iter(field_li.into_iter().map(str::as_bytes), PREF),
    None
  );
}

#[test]
fn chrome_order_selects_zstd() {
  assert_eq!(pick(b"gzip, deflate, br, zstd"), Some(Encoding::Zstd));
}

#[test]
fn explicit_weight_beats_server_order() {
  assert_eq!(
    pick(b"gzip;q=1.0, br;q=0.8, zstd;q=0.7"),
    Some(Encoding::Gzip)
  );
}

#[test]
fn wildcard_rejection_accepts_nothing() {
  assert_eq!(pick(b"*;q=0"), None);
  assert_eq!(pick(b"zstd;q=0, *;q=0"), None);
}

#[test]
fn zero_weight_rejects_only_that_coding() {
  assert_eq!(pick(b"zstd;q=0, *"), Some(Encoding::Br));
  assert_eq!(pick(b"zstd;q=0, br;q=0, gzip;q=0"), None);
}

#[test]
fn wildcard_falls_back_to_server_preference() {
  let pref = &[Encoding::Gzip, Encoding::Br];
  assert_eq!(
    negotiate_accept_encoding(&[b"*"], pref),
    Some(Encoding::Gzip)
  );
}

#[test]
fn case_and_ows_are_ignored() {
  assert_eq!(pick(b" GZIP ; q=0.5 ,\t BR ; q=0.5 "), Some(Encoding::Br));
  assert_eq!(pick(b" ZSTD "), Some(Encoding::Zstd));
}

#[test]
fn multiple_fields_share_one_list() {
  assert_eq!(
    negotiate_accept_encoding(&[b"gzip;q=0.5", b"br;q=0.9"], PREF),
    Some(Encoding::Br)
  );
}

#[test]
fn malformed_weights_are_skipped() {
  assert_eq!(pick(b"gzip;q=-0.1, zstd;q=1.001"), None);
  assert_eq!(pick(b"gzip;q=0.1234, br;q=1.0000"), None);
  assert_eq!(pick(b"gzip;q=00.5, br"), Some(Encoding::Br));
  assert_eq!(pick(b"gzip;q=0.000"), None);
  assert_eq!(pick(b"gzip;q=1.000"), Some(Encoding::Gzip));
  assert_eq!(pick(b"gzip;q=0."), None);
  assert_eq!(pick(b"gzip;q=1."), Some(Encoding::Gzip));
}

#[test]
fn unknown_coding_and_params_skip_the_element() {
  assert_eq!(pick(b"deflate, br"), Some(Encoding::Br));
  assert_eq!(pick(b"gzip;foo=1, br"), Some(Encoding::Br));
  assert_eq!(pick(b"gzip;q=0.5;q=0.6"), None);
}

#[test]
fn no_header_or_no_preference_returns_none() {
  assert_eq!(negotiate_accept_encoding(&[], PREF), None);
  assert_eq!(negotiate_accept_encoding(&[b"gzip"], &[]), None);
}
