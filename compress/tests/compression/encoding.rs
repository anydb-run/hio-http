//! Token parsing and `Encoding` equality.

use hio_compress::{
  CompressError, Encoding, is_token, parse_content_encoding_field_li, parse_content_encoding_li,
};

#[test]
fn custom_equality_is_token_case_insensitive_but_never_matches_builtin() {
  assert_eq!(Encoding::Custom("X-Foo"), Encoding::Custom("x-foo"));
  assert_ne!(Encoding::Custom("zstd"), Encoding::Zstd);
  assert_ne!(Encoding::Custom("gzip"), Encoding::Gzip);
  assert_ne!(Encoding::Zstd, Encoding::Br);
}

#[test]
fn parses_list_with_ows_in_one_pass() {
  let mut out = Vec::new();
  parse_content_encoding_li(b" gzip ,\tbr,zstd ", 4, &mut out).unwrap();
  assert_eq!(out, [Encoding::Gzip, Encoding::Br, Encoding::Zstd]);
}

#[test]
fn rejects_layer_overflow_and_bad_tokens() {
  let mut out = Vec::new();
  assert_eq!(
    parse_content_encoding_li(b"gzip,br,zstd", 2, &mut out),
    Err(CompressError::TooManyLayer)
  );
  out.clear();
  assert_eq!(
    parse_content_encoding_li(b"gzip,,br", 2, &mut out),
    Err(CompressError::InvalidCoding)
  );
  out.clear();
  assert_eq!(
    parse_content_encoding_li(b"gzip, compress", 2, &mut out),
    Err(CompressError::UnsupportedEncoding)
  );
  out.clear();
  assert_eq!(
    parse_content_encoding_li(b"", 2, &mut out),
    Err(CompressError::InvalidCoding)
  );
}

#[test]
fn token_check_rejects_empty_and_separators() {
  assert!(is_token(b"zstd"));
  assert!(is_token(b"x-foo.bar"));
  assert!(!is_token(b""));
  assert!(!is_token(b"gzip, br"));
  assert!(!is_token(b"a b"));
}

#[test]
fn field_li_merges_every_repeated_field_in_wire_order() {
  let mut out = [Encoding::Identity; 2];
  // RFC 9110 lets `Content-Encoding` repeat: both fields belong to one chain.
  assert_eq!(
    parse_content_encoding_field_li([&b"gzip"[..], &b"br"[..]], &mut out),
    Ok(2)
  );
  assert_eq!(out, [Encoding::Gzip, Encoding::Br]);

  // The buffer length is the total cap, so a coding past it is rejected rather
  // than dropped from the chain.
  let mut one = [Encoding::Identity; 1];
  assert_eq!(
    parse_content_encoding_field_li([&b"gzip"[..], &b"br"[..]], &mut one),
    Err(CompressError::TooManyLayer)
  );
  let mut none: [Encoding; 0] = [];
  assert_eq!(
    parse_content_encoding_field_li([&b"gzip"[..]], &mut none),
    Err(CompressError::TooManyLayer)
  );
  // No field at all means no coding.
  assert_eq!(
    parse_content_encoding_field_li([&b""[..]; 0], &mut out),
    Ok(0)
  );
}
