[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) [![简体中文](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http_base/i18n/zh/README.md)

# hio_http_base

Byte-level grammar shared by HTTP/1.1, HTTP/2, and HTTP/3.

The table and scanner for field names, control bytes, and Huffman encoding shared across the three protocols are centralized here, preventing each protocol layer from maintaining its own copy and gradually diverging.

Leading and trailing whitespace (OWS) in field values is where the protocols differ: HTTP/2 and HTTP/3 reject it per RFC 9113 §8.2.1 and RFC 9114 §4.1.2, while HTTP/1.1 field lines allow it and trim the whitespace.

- [Core Features](#core-features)
- [```rust](#rust)
- [Host and Port](#host-and-port)
- [API](#api)

## Core Features

- The token table for RFC 9110 is generated at compile time; control-byte scanning selects the widest SIMD level at runtime, and UTF-8 validation of field values is fused with it into a single pass.
- Exactly one copy each of the RFC 7541 Appendix B Huffman table, encoder, and bounded decoder.
- HTTP/2 field validation and pseudo-header scanning serve both client and server.
- Depends only on `hio_buf`; introduces no protocol stack or event loop.
- Unpadded base64url encoding/decoding and the `Method`/`StatusCode` vocabularies are also provided centrally by this crate.
- Relies solely on `hio_buf`, without introducing any protocol stacks or event loops.
- Cookie value grammar, lifetime limits, and error messages are provided centrally by this crate for reuse by the RPC kernel and device cookie layer.

## ```rust

```rust
use hio_http_base::grammar::{h2_field_err, parse_decimal_u64, trim_ows};
use hio_http_base::huffman::{huffman_decode, huffman_encode};

assert_eq!(len, Some(123));
assert!(h2_field_err(b"content-type", b"text/plain").is_none());
assert!(h2_field_err(b"content-type", b"text/plain").is_none());
assert_eq!(trim_ows(b" x "), b"x");

let coded = huffman_encode(b"www.example.com");
let plain = huffman_decode(&coded, 64)?;
assert_eq!(plain.as_slice(), b"www.example.com");
```

## Host and Port

`grammar::split_port` extracts the host and optional port from a request host or client address. The returned `HostPort` borrows the input string and preserves IPv6 square brackets. An explicit port must be a decimal number in the range 1 to 65535; a format error returns `PortErr`. The caller continues to validate the host according to domain-name or IP-address rules.

## API

- Grammar: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Prefix integers: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- `b64::encode_into` appends the unpadded base64url encoding of a segment to an existing string. Each segment is encoded independently, making it suitable for concatenating fixed-width fields. Also available: `encoded_len`, `encode`, `decode`, and `decode_exact`.
- Vocab (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudo-headers: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.

