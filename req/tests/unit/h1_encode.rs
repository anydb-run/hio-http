//! HTTP/1.1 request-head encoding rejects injected bytes.

use hio_buf::LocalBufMut;

use super::{HeadSpec, encode_head_spec};
use crate::error::ReqError;

/// Encodes one request head expected to be rejected.
fn encode_err(method: &str, target: &str, header_li: &[(&str, &str)]) -> crate::Result<()> {
  let mut dst = LocalBufMut::new();
  encode_head_spec(
    &mut dst,
    HeadSpec {
      method,
      target,
      host: None,
      content_len: None,
      header_li: header_li.iter().copied(),
    },
  )
}

#[test]
fn encoder_rejects_injection() {
  assert!(matches!(
    encode_err("GE T", "/", &[]),
    Err(ReqError::InvalidMethod)
  ));
  assert!(matches!(
    encode_err("GET", "/ x", &[]),
    Err(ReqError::InvalidHeader(_))
  ));
  assert!(matches!(
    encode_err("GET", "/", &[("X Y", "v")]),
    Err(ReqError::InvalidHeader(_))
  ));
  assert!(matches!(
    encode_err("GET", "/", &[("X", "a\r\nY: b")]),
    Err(ReqError::Smuggling(_))
  ));
}

#[test]
fn encoder_matches_h2_path_grammar() {
  // Raw non-ASCII bytes are not a legal origin-form path; the same request
  // through the H2 channel is rejected by `valid_path`.
  assert!(matches!(
    encode_err("GET", "/café", &[]),
    Err(ReqError::InvalidHeader(_))
  ));
  assert!(encode_err("GET", "/%C3%A9", &[]).is_ok());
  // A target that does not start with `/` or `*` is rejected too.
  assert!(matches!(
    encode_err("GET", "", &[]),
    Err(ReqError::InvalidHeader(_))
  ));
  assert!(encode_err("GET", "*", &[]).is_ok());
}
