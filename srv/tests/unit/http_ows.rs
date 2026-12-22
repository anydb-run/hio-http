//! Synthetic request-head OWS trimming and the HTTP/2 and HTTP/3 field
//! grammar.
//!
//! RFC 9113 section 8.2.1 and RFC 9114 section 4.1.2 forbid a field value that
//! starts or ends with SP or HTAB, while the HTTP/1.1 `field-line` rule allows
//! that OWS and trims it. Only the HTTP/1.1-shaped synthetic head trims.

use hio_h2::hpack::HpackField;
use hio_h3::{HeaderField, RequestHead as H3Head};

use crate::{
  h1::{HeadBuild, RequestHead},
  h2::head::build_request as build_h2,
  http::Version,
};

/// Pseudo-header prefix of a plain `GET https://example.com/` request.
const PSEUDO_LI: [(&str, &str); 4] = [
  (":method", "GET"),
  (":scheme", "https"),
  (":authority", "example.com"),
  (":path", "/"),
];

/// One legal field whose value carries surrounding OWS.
const OWS_FIELD_LI: [(&str, &str); 7] = [
  ("x-test", "  v  "),
  ("x-test", "\tv\t"),
  ("host", " example.com "),
  ("te", " trailers "),
  ("content-length", " 5 "),
  ("content-length", "5 "),
  ("content-length", " 5"),
];

/// Builds one HTTP/2 field.
fn hpack(name: &str, val: &str) -> HpackField {
  HpackField {
    name: name.as_bytes().to_vec().into(),
    val: val.as_bytes().to_vec().into(),
  }
}

/// Builds one HTTP/3 field.
fn h3_field(name: &str, val: &str) -> HeaderField {
  HeaderField::new(name.as_bytes().to_vec(), val.as_bytes().to_vec())
}

/// Decodes a request field section through the HTTP/2 receive path.
fn decode_h2(extra: &[(&str, &str)]) -> Option<RequestHead> {
  let mut field_li: Vec<HpackField> = PSEUDO_LI
    .iter()
    .map(|&(name, val)| hpack(name, val))
    .collect();
  field_li.extend(extra.iter().map(|&(name, val)| hpack(name, val)));
  build_h2(&field_li).map(|(head, _)| head)
}

/// Decodes a request field section through the HTTP/3 receive path.
fn decode_h3(extra: &[(&str, &str)]) -> Option<H3Head> {
  let mut field_li: Vec<HeaderField> = PSEUDO_LI
    .iter()
    .map(|&(name, val)| h3_field(name, val))
    .collect();
  field_li.extend(extra.iter().map(|&(name, val)| h3_field(name, val)));
  H3Head::from_field(field_li, usize::MAX).ok()
}

#[test]
fn synthetic_head_trims_the_value_span() {
  let mut out = HeadBuild::new(b"GET", b"/", 0);
  out.push_field(b"x-test", b"  v  ");
  let head = out.finish(None, false, Version::Http2, None);
  assert_eq!(head.header("x-test"), Some("v"));
}

#[test]
fn h2_rejects_surrounding_ows() {
  for (name, val) in OWS_FIELD_LI {
    assert!(
      decode_h2(&[(name, val)]).is_none(),
      "h2 accepted {name}: {val:?}"
    );
  }
}

#[test]
fn h3_rejects_surrounding_ows() {
  for (name, val) in OWS_FIELD_LI {
    assert!(
      decode_h3(&[(name, val)]).is_none(),
      "h3 accepted {name}: {val:?}"
    );
  }
}

#[test]
fn h2_and_h3_agree_without_ows() {
  let extra = [("host", "example.com"), ("te", "trailers"), ("x-test", "v")];
  let h2 = decode_h2(&extra).expect("h2 head");
  let h3 = decode_h3(&extra).expect("h3 head");
  assert_eq!(h2.header("host"), Some("example.com"));
  assert_eq!(h3.header("host"), Some(b"example.com".as_slice()));
  assert_eq!(h2.header("x-test"), Some("v"));
  assert_eq!(h3.header("x-test"), Some(b"v".as_slice()));
  assert_eq!(h2.header("te"), Some("trailers"));
  assert_eq!(h3.header("te"), Some(b"trailers".as_slice()));
  for name in ["host", "te", "x-test"] {
    assert_eq!(
      h2.header(name).map(str::as_bytes),
      h3.header(name),
      "field {name}"
    );
  }
}
