# hio_http_base

Ang gramatikang byte-level na magkakasamang ginagamit ng HTTP/1.1, HTTP/2, at HTTP/3.

Ang tatlong protocol ay magkakasamang gumagamit ng mga pangalan ng field, control byte, at mga table at scanner para sa Huffman encoding; nakasentro lahat dito para maiwasang mag-iba-iba at unti-unting maghihiwalay bawat antas ng protocol.

Ang whitespace sa simula at dulo ng field value (OWS) ang pinagkakaiba ng mga protocol: ipinagbabawal nito ng HTTP/2 at HTTP/3 ayon sa RFC 9113 §8.2.1 at RFC 9114 §4.1.2, habang pinapayagan at pinuputol naman ng mga field line ng HTTP/1.1.

## Mga pangunahing katangian

- Ang token table ng RFC 9110 ay nabubuo sa compile time; sa runtime, pinipili ng control-byte scanner ang pinakamalawak na antas ng SIMD, at isinasama ang UTF-8 validation ng field value sa iisang pagdaan.
- May tig-iisang kopya lang ng Huffman table, encoder, at decoder na may upper limit mula sa RFC 7541 Appendix B.
- Ang prefix integer ng RFC 7541 §5.1 at RFC 9204 §4.1 ay magkakasamang gumagamit ng iisang encoder at decoder.
- Ang field validation at pseudo-header scanning ng HTTP/2 ay sabay na nagsisilbi sa client at server.
- Ang base64url encoding at decoding na walang padding, pati na ang mga vocabulary na `Method` at `StatusCode`, ay iisang crate ang nagbibigay.
- Umaasa lang sa `hio_buf` at hindi nagdadala ng anumang protocol stack o event loop.
- Ang gramatika ng cookie value, limitasyon sa tagal, at mga mensahe ng error ay iisang crate ang nagbibigay, para magamit muli ng RPC kernel at ng cookie layer ng device.

## Paggamit

```rust
use hio_http_base::grammar::{h2_field_err, parse_decimal_u64, trim_ows};
use hio_http_base::huffman::{huffman_decode, huffman_encode};

let len = parse_decimal_u64(b"123");
assert_eq!(len, Some(123));
assert!(h2_field_err(b"content-type", b"text/plain").is_none());
assert_eq!(trim_ows(b" x "), b"x");

let coded = huffman_encode(b"www.example.com");
let plain = huffman_decode(&coded, 64)?;
assert_eq!(plain.as_slice(), b"www.example.com");
```

## Mga interface

- Gramatika: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Prefix integer: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Vocabulary (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudo-header: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
