//! Shared corpus for the byte-level HTTP/1.1 grammar.

use hio_http_base::grammar::{has_bad_ctl, has_bad_field_ctl, is_tchar, is_token, trim_ows};
use hio_http1::{FrameErr, check_trailer, field_split, find_byte, find_colon, find_lf};

#[test]
fn tchar_covers_the_rfc9110_token_set() {
  for byte in u8::MIN..=u8::MAX {
    let expect = matches!(
      byte,
      b'!'
        | b'#'
        | b'$'
        | b'%'
        | b'&'
        | b'\''
        | b'*'
        | b'+'
        | b'-'
        | b'.'
        | b'^'
        | b'_'
        | b'`'
        | b'|'
        | b'~'
        | b'0'..=b'9'
        | b'A'..=b'Z'
        | b'a'..=b'z'
    );
    assert_eq!(is_tchar(byte), expect, "byte {byte:#04x}");
  }
  assert!(is_token(b"GET"));
  assert!(is_token(b"x-foo_bar"));
  assert!(!is_token(b""));
  assert!(!is_token(b"a b"));
  assert!(!is_token(b"a:b"));
  assert!(!is_token(b"a\r\nb"));
}

#[test]
fn control_byte_classes_reject_del_and_allow_tab_only_in_values() {
  for byte in u8::MIN..=u8::MAX {
    assert_eq!(
      has_bad_ctl(&[byte]),
      byte < 0x20 || byte == 0x7F,
      "byte {byte:#04x}"
    );
    assert_eq!(
      has_bad_field_ctl(&[byte]),
      (byte < 0x20 && byte != b'\t') || byte == 0x7F,
      "byte {byte:#04x}"
    );
  }
  assert!(has_bad_ctl(b"tab\tvalue"));
  assert!(!has_bad_field_ctl(b"tab\tvalue"));
  assert!(has_bad_field_ctl(b"bad\r\nvalue"));
  assert!(!has_bad_field_ctl(b"plain value"));
}

#[test]
fn byte_search_helpers_agree_on_offsets() {
  let raw = b"a:b\nc";
  assert_eq!(find_byte(raw, b':'), Some(1));
  assert_eq!(find_colon(raw), Some(1));
  assert_eq!(find_lf(raw), Some(3));
  assert_eq!(find_byte(raw, b'z'), None);
}

#[test]
fn field_split_trims_ows_and_validates_the_name() {
  let field = field_split(b"Content-Type:  text/plain \t").unwrap();
  assert_eq!(field.name, b"Content-Type");
  assert_eq!(field.val, b"text/plain");
  assert_eq!(
    &b"Content-Type:  text/plain \t"[field.colon + 1 + field.val_start..][..field.val.len()],
    b"text/plain"
  );

  assert!(matches!(
    field_split(b" folded"),
    Err(FrameErr::Smuggling(_))
  ));
  assert!(matches!(
    field_split(b"nocolon"),
    Err(FrameErr::Protocol(_))
  ));
  assert!(matches!(
    field_split(b": empty"),
    Err(FrameErr::Smuggling(_))
  ));
  assert!(matches!(
    field_split(b"bad name: value"),
    Err(FrameErr::InvalidHeader(_))
  ));
}

#[test]
fn trim_ows_strips_only_space_and_tab() {
  assert_eq!(trim_ows(b" \t value \t "), b"value");
  assert_eq!(trim_ows(b" \t "), b"");
  assert_eq!(trim_ows(b""), b"");
  assert_eq!(trim_ows(b"\r\n"), b"\r\n");
}

#[test]
fn trailers_may_not_reframe_or_reroute_the_message() {
  assert!(check_trailer(b"x-trace: 1").is_ok());
  for line in [
    b"Content-Length: 1".as_slice(),
    b"content-length: 1",
    b"transfer-encoding: chunked",
    b"host: example.com",
    b"Host: example.com",
    b"connection: close",
    b"keep-alive: timeout=5",
    b"proxy-connection: keep-alive",
    b"upgrade: h2c",
    b"te: trailers",
  ] {
    assert!(
      matches!(check_trailer(line), Err(FrameErr::Smuggling(_))),
      "trailer must reject {line:?}"
    );
  }
}
