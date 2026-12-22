//! HTTP/3 request-head assembly: every check runs before the head buffer
//! allocates.
//!
//! `hio_h3` already validated the field grammar, so `build_request` only owns
//! the `host` rules and the `:authority` agreement. These tests pin that a
//! rejected head reaches none of the `HeadBuild` allocations.

use hio_h3::{HeaderField, RequestHead as H3Head};

use super::build_request;
use crate::test_alloc::alloc_in;

/// Builds one decoded HTTP/3 head from borrowed pairs.
fn head(pairs: &[(&str, &str)]) -> H3Head {
  let field_li: Vec<HeaderField> = pairs
    .iter()
    .map(|&(name, val)| HeaderField::new(name.as_bytes().to_vec(), val.as_bytes().to_vec()))
    .collect();
  H3Head::from_field(field_li, usize::MAX).expect("valid HTTP/3 head")
}

#[test]
fn authority_host_conflict_allocates_nothing() {
  let decoded = head(&[
    (":method", "GET"),
    (":scheme", "https"),
    (":path", "/"),
    (":authority", "a.example"),
    ("host", "b.example"),
    ("x-test", "v"),
  ]);
  let (out, allocs) = alloc_in(|| build_request(&decoded));
  assert!(out.is_err(), "the pair must be rejected");
  assert_eq!(allocs, 0, "rejection must not allocate the head buffer");
}

#[test]
fn duplicate_or_empty_host_allocates_nothing() {
  for extra in [("host", "example.com"), ("host", "")] {
    let decoded = head(&[
      (":method", "GET"),
      (":scheme", "https"),
      (":path", "/"),
      (":authority", "example.com"),
      ("host", "example.com"),
      extra,
      ("x-test", "v"),
    ]);
    let (out, allocs) = alloc_in(|| build_request(&decoded));
    assert!(out.is_err(), "accepted {extra:?}");
    assert_eq!(allocs, 0, "rejection must not allocate the head buffer");
  }
}

#[test]
fn legal_request_allocates_the_head_once() {
  let decoded = head(&[
    (":method", "GET"),
    (":scheme", "https"),
    (":path", "/"),
    (":authority", "example.com"),
    ("x-test", "v"),
  ]);
  let (out, allocs) = alloc_in(|| build_request(&decoded));
  assert!(out.is_ok(), "the head must be accepted");
  assert_eq!(allocs, 1, "the head buffer is the only allocation");
}
