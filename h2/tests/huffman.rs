//! RFC 7541 Appendix C Huffman encoder/decoder paths.

use hio_http_base::huffman::{huffman_decode, huffman_encode, huffman_len};

/// RFC 7541 Appendix C.4.1 encoded form of `www.example.com`.
const EXAMPLE_CODE: [u8; 12] = [
  0xf1, 0xe3, 0xc2, 0xe5, 0xf2, 0x3a, 0x6b, 0xa0, 0xab, 0x90, 0xf4, 0xff,
];

#[test]
fn encode_matches_rfc_example() {
  let out = huffman_encode(b"www.example.com");
  assert_eq!(out.as_slice(), &EXAMPLE_CODE);
}

#[test]
fn decode_matches_rfc_example() {
  let out = huffman_decode(&EXAMPLE_CODE, 64).unwrap();
  assert_eq!(out.as_slice(), b"www.example.com");
}

#[test]
fn fast_table_decodes_two_symbols_in_order() {
  // "aa" is two five-bit codes followed by six one-bits of padding, which fits
  // the 12-bit fast path and must come out in encode order.
  let out = huffman_decode(&[0x18, 0xFF], 8).unwrap();
  assert_eq!(out.as_slice(), b"aa");
}

#[test]
fn padding_longer_than_seven_bits_is_rejected() {
  // One 'a' code (00011) followed by eight one-bits of padding.
  let err = huffman_decode(&[0x1F, 0xF8], 8).expect_err("pad");
  assert!(err.to_string().contains("padding"), "{err}");
}

#[test]
fn embedded_eos_is_rejected() {
  // Thirty or more one-bits spell the EOS symbol inside the string.
  let err = huffman_decode(&[0xFF, 0xFF, 0xFF, 0xFF], 8).expect_err("eos");
  assert!(err.to_string().contains("EOS"), "{err}");
}

#[test]
fn arbitrary_payload_round_trips_with_known_length() {
  let case_li: [&[u8]; 4] = [
    b"www.example.com",
    b"no-cache",
    b"custom-key: custom-value",
    &[0x00, 0x01, 0x7f, 0x80, 0xfe, 0xff],
  ];
  for raw in case_li {
    let code = huffman_encode(raw);
    assert_eq!(code.len(), huffman_len(raw), "length for {raw:?}");
    let back = huffman_decode(code.as_slice(), 1 << 20).expect("decode");
    assert_eq!(back.as_slice(), raw, "round trip for {raw:?}");
  }
}

#[test]
fn expansion_cap_is_enforced() {
  let raw = [b'a'; 4000];
  let code = huffman_encode(&raw);
  assert!(code.len() < raw.len());
  assert!(huffman_decode(code.as_slice(), 16).is_err());
}
