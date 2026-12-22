//! RFC 9114 frame identifiers and reserved classification.

use hio_h3::{
  CANCEL_PUSH, DATA, GOAWAY, HEADERS, MAX_PUSH_ID, PUSH_PROMISE, SETTINGS, is_defined,
  is_h2_reserved,
};

#[test]
fn every_defined_frame_is_recognized() {
  for ty in [
    DATA,
    HEADERS,
    CANCEL_PUSH,
    SETTINGS,
    PUSH_PROMISE,
    GOAWAY,
    MAX_PUSH_ID,
  ] {
    assert!(is_defined(ty), "frame {ty:#x} must be defined");
  }
  assert!(!is_defined(0x21));
  assert!(!is_defined(0x1f * 7 + 0x21));
}

#[test]
fn http2_reserved_frames_are_rejected() {
  for ty in [0x2, 0x6, 0x8, 0x9] {
    assert!(is_h2_reserved(ty));
    assert!(!is_defined(ty));
  }
  assert!(!is_h2_reserved(DATA));
  assert!(!is_h2_reserved(HEADERS));
}
