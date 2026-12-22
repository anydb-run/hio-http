//! HTTP/3 response field encoding.

use std::borrow::Cow;

use smallvec::smallvec;

use super::build_head;
use crate::http::{HeaderLi, StatusCode, log_capture};

#[test]
fn invalid_user_field_is_dropped_and_logged() {
  log_capture::init();
  let header_li: HeaderLi = smallvec![
    (Cow::Borrowed("bad name"), Cow::Borrowed("x")),
    (Cow::Borrowed("X-Ok"), Cow::Borrowed("1")),
  ];
  let head = build_head(StatusCode::OK, &header_li, None);
  assert!(
    head
      .field_li
      .iter()
      .all(|field| field.name.as_slice() != b"bad name")
  );
  assert!(
    head
      .field_li
      .iter()
      .any(|field| field.name.as_slice() == b"x-ok")
  );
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
  build_head(StatusCode::OK, &header_li, Some(0));
  assert!(log_capture::take().is_empty());
}
