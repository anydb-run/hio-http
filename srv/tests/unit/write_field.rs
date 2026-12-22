//! HTTP/1.1 response field encoding.

use std::{borrow::Cow, str::from_utf8};

use smallvec::smallvec;

use super::{Framing, RespMeta, encode_head};
use crate::http::{HeaderLi, RespCompress, StatusCode, Version, log_capture};

fn meta() -> RespMeta {
  RespMeta {
    version: Version::Http11,
    is_head: false,
    req_keep_alive: true,
    keep_alive: true,
    compress: RespCompress::default(),
  }
}

fn framing() -> Framing {
  Framing {
    bodyless: false,
    keep: true,
    chunked: false,
  }
}

#[test]
fn invalid_user_field_is_dropped_and_logged() {
  log_capture::init();
  let header_li: HeaderLi = smallvec![
    (Cow::Borrowed("bad name"), Cow::Borrowed("x")),
    (Cow::Borrowed("x-ok"), Cow::Borrowed("1")),
  ];
  let out = encode_head(StatusCode::OK, &header_li, Some(0), meta(), framing()).expect("head");
  let head = from_utf8(out.as_slice()).expect("head text");
  assert!(!head.contains("bad name"));
  assert!(head.contains("x-ok: 1\r\n"));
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
  let out = encode_head(StatusCode::OK, &header_li, Some(0), meta(), framing()).expect("head");
  let head = from_utf8(out.as_slice()).expect("head text");
  assert!(head.contains("Content-Length: 0\r\n"));
  assert!(head.contains("Connection: keep-alive\r\n"));
  assert!(log_capture::take().is_empty());
}
