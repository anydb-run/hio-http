//! Shared authority, path and field-value grammar used by both HTTP/2 endpoints.

use core::str::from_utf8;

use hio_http_base::grammar::{
  FieldValErr, H2FieldErr, PortErr, h2_field_err, has_bad_ctl, has_bad_field_ctl,
  scheme_prefix_len, split_port, valid_authority, valid_path, validate_field_value,
};

/// Lengths around the 128-bit, 256-bit and 512-bit vector widths.
const BOUNDARY_LEN_LI: [usize; 13] = [0, 1, 7, 15, 16, 17, 31, 32, 33, 63, 64, 65, 200];

/// Byte offsets that straddle every vector width the scanners may use.
const PROBE_OFFSET_LI: [usize; 12] = [0, 1, 7, 14, 15, 16, 30, 31, 32, 62, 63, 64];

/// Stride over the byte domain. Miri interprets every operation, so it checks
/// a sparse sample; the native run covers every byte and every offset.
const BYTE_STRIDE: usize = if cfg!(miri) { 16 } else { 1 };

/// Scalar oracle of the control-byte rule.
fn scalar_bad_ctl(byte: u8, allow_tab: bool) -> bool {
  (byte < 0x20 && !(allow_tab && byte == b'\t')) || byte == 0x7f
}

fn scalar_has_bad_ctl(raw: &[u8], allow_tab: bool) -> bool {
  raw.iter().any(|&byte| scalar_bad_ctl(byte, allow_tab))
}

/// Scalar oracle of the fused value rule, control bytes before encoding.
fn scalar_value_err(raw: &[u8]) -> Result<(), FieldValErr> {
  if scalar_has_bad_ctl(raw, true) {
    Err(FieldValErr::Ctl)
  } else if from_utf8(raw).is_err() {
    Err(FieldValErr::Utf8)
  } else {
    Ok(())
  }
}

/// Deterministic mixed content: control bytes, ASCII and non-ASCII bytes.
fn sample(len: usize, seed: u8) -> Vec<u8> {
  (0..len)
    .map(|idx| seed.wrapping_add((idx as u8).wrapping_mul(37)))
    .collect()
}

#[test]
fn authority_accepts_host_set_and_authority_delimiters() {
  for raw in [
    b"example.com".as_slice(),
    b"user:pass@example.com",
    b"[2001:db8::1]:8443",
    b"host%20name",
  ] {
    assert!(valid_authority(raw), "{raw:?}");
  }
  for raw in [
    b"".as_slice(),
    b"exa mple.com",
    b"exa\tmple.com",
    b"exa<mple.com",
    b"host\\name",
    b"host\x7f",
  ] {
    assert!(!valid_authority(raw), "{raw:?}");
  }
}

#[test]
fn path_accepts_absolute_and_asterisk_forms() {
  for raw in [b"/".as_slice(), b"/a/b?c=d", b"*", b"/%20"] {
    assert!(valid_path(raw), "{raw:?}");
  }
  for raw in [
    b"".as_slice(),
    b"foo",
    b"/a b",
    b"/a\tb",
    b"/a\rb",
    b"/\xff",
    b"/\xc3\xa9",
    b"/a\x7fb",
  ] {
    assert!(!valid_path(raw), "{raw:?}");
  }
}

#[test]
fn scanners_match_scalar_across_every_length() {
  for len in 0..=200usize {
    for seed in [0u8, 0x1f, 0x41, 0x7e, 0x80, 0xff] {
      let raw = sample(len, seed);
      assert_eq!(
        has_bad_ctl(&raw),
        scalar_has_bad_ctl(&raw, false),
        "has_bad_ctl len {len} seed {seed:#04x}"
      );
      assert_eq!(
        has_bad_field_ctl(&raw),
        scalar_has_bad_ctl(&raw, true),
        "has_bad_field_ctl len {len} seed {seed:#04x}"
      );
      assert_eq!(
        validate_field_value(&raw),
        scalar_value_err(&raw),
        "validate_field_value len {len} seed {seed:#04x}"
      );
    }
  }
}

#[test]
fn scanners_match_scalar_for_every_byte_at_every_probe_offset() {
  for len in BOUNDARY_LEN_LI {
    for offset in PROBE_OFFSET_LI {
      if offset >= len {
        continue;
      }
      for byte in (u8::MIN..=u8::MAX).step_by(BYTE_STRIDE) {
        let mut raw = vec![b'a'; len];
        raw[offset] = byte;
        assert_eq!(
          has_bad_ctl(&raw),
          scalar_has_bad_ctl(&raw, false),
          "has_bad_ctl len {len} offset {offset} byte {byte:#04x}"
        );
        assert_eq!(
          has_bad_field_ctl(&raw),
          scalar_has_bad_ctl(&raw, true),
          "has_bad_field_ctl len {len} offset {offset} byte {byte:#04x}"
        );
        assert_eq!(
          validate_field_value(&raw),
          scalar_value_err(&raw),
          "validate_field_value len {len} offset {offset} byte {byte:#04x}"
        );
      }
    }
  }
}

#[test]
fn multibyte_utf8_straddling_a_vector_boundary_is_accepted() {
  for pad in 0..=70usize {
    let mut raw = vec![b'a'; pad];
    raw.extend_from_slice("\u{20ac}".as_bytes());
    raw.extend_from_slice(b"tail");
    assert_eq!(scalar_value_err(&raw), Ok(()), "scalar pad {pad}");
    assert_eq!(validate_field_value(&raw), Ok(()), "simd pad {pad}");

    let mut broken = vec![b'a'; pad];
    broken.extend_from_slice(b"\xff");
    broken.extend_from_slice(b"tail");
    assert_eq!(
      validate_field_value(&broken),
      Err(FieldValErr::Utf8),
      "simd pad {pad}"
    );
    assert_eq!(
      validate_field_value(&broken),
      scalar_value_err(&broken),
      "scalar pad {pad}"
    );
  }
}

#[test]
fn fused_value_error_prefers_control_over_utf8() {
  assert_eq!(validate_field_value(b"plain value"), Ok(()));
  assert_eq!(validate_field_value(b"tab\tvalue"), Ok(()));
  assert_eq!(
    validate_field_value("caf\u{e9}".as_bytes()),
    Ok(()),
    "valid multi-byte UTF-8"
  );
  assert_eq!(validate_field_value(b"del\x7fvalue"), Err(FieldValErr::Ctl));
  assert_eq!(validate_field_value(b"cr\rvalue"), Err(FieldValErr::Ctl));
  assert_eq!(validate_field_value(b"nul\0value"), Err(FieldValErr::Ctl));
  assert_eq!(
    validate_field_value(b"bad\xffvalue"),
    Err(FieldValErr::Utf8)
  );
  assert_eq!(
    validate_field_value(b"\xff\r"),
    Err(FieldValErr::Ctl),
    "a control byte wins even when the encoding error comes first"
  );
  assert_eq!(validate_field_value(b"\r\xff"), Err(FieldValErr::Ctl));

  assert_eq!(
    h2_field_err(b"x-test", b"bad\xffvalue"),
    Some(H2FieldErr::Value)
  );
  assert_eq!(h2_field_err(b"x-test", b"\xff\r"), Some(H2FieldErr::Ctl));
  assert_eq!(h2_field_err(b"x-test", "caf\u{e9}".as_bytes()), None);
}

#[test]
fn scheme_prefix_is_case_insensitive_and_length_exact() {
  assert_eq!(scheme_prefix_len(b"http://x"), Some(7));
  assert_eq!(scheme_prefix_len(b"HTTP://x"), Some(7));
  assert_eq!(scheme_prefix_len(b"https://x"), Some(8));
  assert_eq!(scheme_prefix_len(b"HtTpS://x"), Some(8));
  assert_eq!(scheme_prefix_len(b"ftp://x"), None);
  assert_eq!(scheme_prefix_len(b"http:/"), None);
  assert_eq!(scheme_prefix_len(b""), None);
}

#[test]
fn port_split_preserves_host_and_checks_bounds() {
  assert_eq!(split_port("[::1]:65535"), Ok(("[::1]", Some(65535))));
  assert_eq!(split_port("A.example."), Ok(("A.example.", None)));
  for (raw, err) in [
    ("[::1", PortErr::Unclosed),
    ("[::1]x", PortErr::Suffix),
    ("host:", PortErr::Digit),
    ("host:+1", PortErr::Digit),
    ("host:65536", PortErr::Range),
    ("host:0", PortErr::Zero),
  ] {
    assert_eq!(split_port(raw), Err(err));
  }
}
