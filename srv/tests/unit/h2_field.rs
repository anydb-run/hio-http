//! HTTP/2 response field encoding.

use std::borrow::Cow;

use hio_h2::hpack::HpackEncoder;
use smallvec::smallvec;

use super::head::encode_response;
use crate::http::{HeaderLi, StatusCode, log_capture};

fn contains(hay: &[u8], needle: &[u8]) -> bool {
  hay.windows(needle.len()).any(|window| window == needle)
}

#[test]
fn invalid_user_field_is_dropped_and_logged() {
  log_capture::init();
  let header_li: HeaderLi = smallvec![
    (Cow::Borrowed("bad name"), Cow::Borrowed("x")),
    (Cow::Borrowed("X-Ok"), Cow::Borrowed("1")),
  ];
  let mut encoder = HpackEncoder::new();
  let out = encode_response(&mut encoder, StatusCode::OK, &header_li, None, usize::MAX)
    .expect("encoded head");
  assert!(!contains(out.as_slice(), b"bad name"));
  assert!(contains(out.as_slice(), b"x-ok"));
  let warn_li = log_capture::take();
  assert_eq!(warn_li.len(), 1);
  assert!(warn_li[0].contains("bad name"));
}

#[test]
fn framing_field_is_dropped_without_a_warning() {
  log_capture::init();
  let header_li: HeaderLi = smallvec![
    (Cow::Borrowed("content-length"), Cow::Borrowed("99")),
    (Cow::Borrowed("connection"), Cow::Borrowed("close")),
  ];
  let mut encoder = HpackEncoder::new();
  encode_response(
    &mut encoder,
    StatusCode::OK,
    &header_li,
    Some(0),
    usize::MAX,
  )
  .expect("encoded head");
  assert!(log_capture::take().is_empty());
}
