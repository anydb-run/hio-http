//! Response field filtering.

use super::{lower_field_name, response_field_ok};

#[test]
fn response_filter_lowercases_and_rejects_forbidden_fields() {
  assert_eq!(lower_field_name("X-Test"), "x-test");
  assert_eq!(lower_field_name("x-test"), "x-test");
  assert!(response_field_ok("x-test", "v"));
  assert!(response_field_ok("set-cookie", "a=b"));
  assert!(!response_field_ok("connection", "close"));
  assert!(!response_field_ok("keep-alive", "timeout=5"));
  assert!(!response_field_ok("te", "trailers"));
  assert!(!response_field_ok("content-length", "5"));
  assert!(!response_field_ok(":status", "200"));
  assert!(!response_field_ok("x-test", "a\nb"));
}
