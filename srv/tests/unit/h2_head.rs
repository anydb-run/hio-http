//! HTTP/2 request-head assembly: one ordered pass over pseudo and regular
//! fields.
//!
//! `build_request` hands the whole decoded block to `scan_pseudo`, so the
//! pseudo-header rules and the regular-field grammar and folding share a single
//! traversal. These tests pin the rejection reasons that traversal owns and the
//! synthetic head a legal request produces.

use hio_h2::hpack::HpackField;

use crate::{h1::RequestHead, h2::head::build_request, test_alloc::alloc_in};

/// Builds one HPACK field.
fn field(name: &str, val: &str) -> HpackField {
  HpackField {
    name: name.as_bytes().to_vec().into(),
    val: val.as_bytes().to_vec().into(),
  }
}

/// Assembles one header list through the HTTP/2 receive path.
fn build(pairs: &[(&str, &str)]) -> Option<RequestHead> {
  let field_li: Vec<HpackField> = pairs.iter().map(|&(name, val)| field(name, val)).collect();
  build_request(&field_li).map(|(head, _)| head)
}

#[test]
fn legal_request_folds_pseudo_and_regular_fields() {
  let head = build(&[
    (":method", "GET"),
    (":scheme", "https"),
    (":authority", "example.com"),
    (":path", "/"),
    ("x-test", "v"),
    ("content-length", "5"),
  ])
  .expect("legal head");
  assert_eq!(head.header("x-test"), Some("v"));
  assert_eq!(head.header("content-length"), Some("5"));
  assert_eq!(head.header("host"), Some("example.com"));
}

#[test]
fn connect_never_substitutes_host_for_authority() {
  for target in ["example.com:443", "*"] {
    let head = build(&[
      (":method", "CONNECT"),
      (":authority", target),
      ("host", "proxy"),
    ])
    .expect("CONNECT head");
    assert_eq!(head.authority(), Some(target));
  }
}

#[test]
fn pseudo_header_after_a_regular_field_is_rejected() {
  assert!(
    build(&[
      (":method", "GET"),
      (":scheme", "https"),
      (":path", "/"),
      ("x-test", "v"),
      (":authority", "example.com"),
    ])
    .is_none()
  );
}

#[test]
fn duplicate_and_unknown_pseudo_headers_are_rejected() {
  assert!(
    build(&[
      (":method", "GET"),
      (":method", "POST"),
      (":scheme", "https"),
      (":path", "/"),
      (":authority", "example.com"),
    ])
    .is_none()
  );
  assert!(
    build(&[
      (":method", "GET"),
      (":protocol", "websocket"),
      (":scheme", "https"),
      (":path", "/"),
      (":authority", "example.com"),
    ])
    .is_none()
  );
}

#[test]
fn duplicate_and_empty_folded_fields_are_rejected() {
  let base = [
    (":method", "GET"),
    (":scheme", "https"),
    (":path", "/"),
    ("content-length", "5"),
    ("host", "example.com"),
  ];
  for extra in [
    ("content-length", "6"),
    ("content-length", "5"),
    ("host", "example.com"),
    ("host", ""),
  ] {
    let mut pairs = base.to_vec();
    pairs.push(extra);
    assert!(build(&pairs).is_none(), "accepted {extra:?}");
  }
}

#[test]
fn illegal_authority_pair_allocates_nothing() {
  // `:authority` disagrees with `host`: rejection must not reach `HeadBuild`.
  let field_li: Vec<HpackField> = [
    (":method", "GET"),
    (":scheme", "https"),
    (":path", "/"),
    (":authority", "a.example"),
    ("host", "b.example"),
    ("x-test", "v"),
  ]
  .into_iter()
  .map(|(name, val)| field(name, val))
  .collect();
  let (out, allocs) = alloc_in(|| build_request(&field_li));
  assert!(out.is_none(), "the pair must be rejected");
  assert_eq!(allocs, 0, "rejection must not allocate the head buffer");
}

#[test]
fn missing_authority_and_host_allocates_nothing() {
  let field_li: Vec<HpackField> = [
    (":method", "GET"),
    (":scheme", "https"),
    (":path", "/"),
    ("x-test", "v"),
  ]
  .into_iter()
  .map(|(name, val)| field(name, val))
  .collect();
  let (out, allocs) = alloc_in(|| build_request(&field_li));
  assert!(out.is_none(), "the head must be rejected");
  assert_eq!(allocs, 0, "rejection must not allocate the head buffer");
}

#[test]
fn legal_request_allocates_the_head_once() {
  let field_li: Vec<HpackField> = [
    (":method", "GET"),
    (":scheme", "https"),
    (":path", "/"),
    (":authority", "example.com"),
    ("x-test", "v"),
    ("x-other", "w"),
  ]
  .into_iter()
  .map(|(name, val)| field(name, val))
  .collect();
  let (out, allocs) = alloc_in(|| build_request(&field_li));
  assert!(out.is_some(), "the head must be accepted");
  assert_eq!(allocs, 1, "the head buffer is the only allocation");
}
