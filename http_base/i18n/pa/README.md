# hio_http_base

HTTP/1.1, HTTP/2 ਅਤੇ HTTP/3 ਲਈ ਸਾਂਝੀ ਬਾਈਟ-ਪੱਧਰੀ ਵਿਆਕਰਨ।

ਤਿੰਨੇ ਪ੍ਰੋਟੋਕੋਲ ਸਾਂਝੇ ਫੀਲਡ ਨਾਮ, ਕੰਟਰੋਲ ਬਾਈਟ ਅਤੇ Huffman ਕੋਡਿੰਗ ਦੀਆਂ ਤਾਲਿਕਾਵਾਂ ਤੇ ਸਕੈਨਰ ਵਰਤਦੇ ਹਨ; ਇਹ ਸਭ ਇੱਥੇ ਕੇਂਦਰੀਕ੍ਰਿਤ ਹਨ, ਤਾਂ ਜੋ ਹਰੇਕ ਪ੍ਰੋਟੋਕੋਲ ਪਰਤ ਵੱਲੋਂ ਵੱਖਰੀ ਕਾਪੀ ਲਿਖਣ ਕਾਰਨ ਉਹ ਹੌਲੀ-ਹੌਲੀ ਵੱਖ ਨਾ ਹੋਣ।

ਫੀਲਡ ਮੁੱਲਾਂ ਦੇ ਸ਼ੁਰੂ ਅਤੇ ਅੰਤ ਵਿੱਚ ਮੌਜੂਦ ਖਾਲੀ ਥਾਂ (OWS) ਹੀ ਪ੍ਰੋਟੋਕੋਲਾਂ ਵਿਚਕਾਰ ਫ਼ਰਕ ਹੈ: HTTP/2 ਅਤੇ HTTP/3, RFC 9113 §8.2.1 ਅਤੇ RFC 9114 §4.1.2 ਅਨੁਸਾਰ ਇਸਨੂੰ ਨਕਾਰਦੇ ਹਨ, ਜਦਕਿ HTTP/1.1 ਦੀਆਂ ਫੀਲਡ ਲਾਈਨਾਂ ਵਿੱਚ ਇਹ ਆਗਿਆਸ਼ੁਦਾ ਹੈ ਅਤੇ ਕੱਟ ਕੇ ਸਾਫ਼ ਕੀਤੀ ਜਾਂਦੀ ਹੈ।

## ਮੁੱਖ ਵਿਸ਼ੇਸ਼ਤਾਵਾਂ

- RFC 9110 ਦੀ token ਤਾਲਿਕਾ ਕੰਪਾਈਲ ਸਮੇਂ ਬਣਾਈ ਜਾਂਦੀ ਹੈ; ਕੰਟਰੋਲ ਬਾਈਟ ਸਕੈਨਿੰਗ ਰਨਟਾਈਮ 'ਤੇ ਸਭ ਤੋਂ ਚੌੜੇ SIMD ਪੱਧਰ ਦੀ ਚੋਣ ਕਰਦੀ ਹੈ, ਅਤੇ ਫੀਲਡ ਮੁੱਲਾਂ ਦੀ UTF-8 ਜਾਂਚ ਨੂੰ ਇਸੇ ਇੱਕ ਪਾਰਗਮਨ ਵਿੱਚ ਸ਼ਾਮਲ ਕਰ ਦਿੱਤਾ ਜਾਂਦਾ ਹੈ।
- RFC 7541 ਦੇ Appendix B ਵਿੱਚ ਦਿੱਤੀ Huffman ਤਾਲਿਕਾ, ਐਨਕੋਡਰ ਅਤੇ ਸੀਮਤ-ਸੀਮਾ ਵਾਲਾ ਡੀਕੋਡਰ—ਹਰੇਕ ਦੀ ਸਿਰਫ਼ ਇੱਕੋ ਕਾਪੀ ਹੈ।
- RFC 7541 §5.1 ਅਤੇ RFC 9204 §4.1 ਦੇ ਪ੍ਰੀਫਿਕਸ ਪੂਰਨ ਅੰਕ ਇੱਕੋ ਐਨਕੋਡਿੰਗ-ਡੀਕੋਡਿੰਗ ਕੋਡ ਸਾਂਝਾ ਕਰਦੇ ਹਨ।
- HTTP/2 ਫੀਲਡ ਜਾਂਚ ਅਤੇ ਪਿਊਡੋ-ਹੈੱਡਰ ਸਕੈਨਿੰਗ ਕਲਾਇੰਟ ਅਤੇ ਸਰਵਰ ਦੋਵਾਂ ਲਈ ਇੱਕੋ ਸਮੇਂ ਕੰਮ ਕਰਦੇ ਹਨ।
- ਬਿਨਾਂ ਪੈਡਿੰਗ ਵਾਲੀ base64url ਐਨਕੋਡਿੰਗ-ਡੀਕੋਡਿੰਗ ਅਤੇ `Method`/`StatusCode` ਸ਼ਬਦਾਵਲੀ ਵੀ ਇਸੇ crate ਵੱਲੋਂ ਇਕਸਾਰ ਢੰਗ ਨਾਲ ਪ੍ਰਦਾਨ ਕੀਤੀਆਂ ਜਾਂਦੀਆਂ ਹਨ।
- ਇਹ ਸਿਰਫ਼ `hio_buf` 'ਤੇ ਨਿਰਭਰ ਕਰਦਾ ਹੈ ਅਤੇ ਕੋਈ ਵੀ ਪ੍ਰੋਟੋਕੋਲ ਸਟੈਕ ਜਾਂ ਇਵੈਂਟ ਲੂਪ ਨਹੀਂ ਲਿਆਉਂਦਾ।
- Cookie ਮੁੱਲਾਂ ਦੀ ਵਿਆਕਰਨ, ਉਮਰ ਦੀ ਉੱਪਰੀ ਹੱਦ ਅਤੇ ਤਰੁੱਟੀ ਸੰਦੇਸ਼ ਇਸੇ crate ਵੱਲੋਂ ਇਕਸਾਰ ਢੰਗ ਨਾਲ ਪ੍ਰਦਾਨ ਕੀਤੇ ਜਾਂਦੇ ਹਨ, ਤਾਂ ਜੋ RPC ਕੋਰ ਅਤੇ ਡਿਵਾਈਸ cookie ਪਰਤ ਉਨ੍ਹਾਂ ਨੂੰ ਮੁੜ ਵਰਤ ਸਕਣ।

## ਵਰਤੋਂ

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

## ਇੰਟਰਫੇਸ

- ਵਿਆਕਰਨ: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`।
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`।
- ਪ੍ਰੀਫਿਕਸ ਪੂਰਨ ਅੰਕ: `ByteSink`, `encode`, `decode`, `PrefixIntErr`।
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`।
- ਸ਼ਬਦਾਵਲੀ (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`)।
- ਪਿਊਡੋ-ਹੈੱਡਰ: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`।
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`।
