# hio_http_base

Gramática a nivel de bytes compartida por HTTP/1.1, HTTP/2 e HTTP/3.

Os tres protocolos comparten os nomes de campo, os bytes de control e as táboas e o escáner da codificación Huffman; están centralizados aquí para evitar que cada capa de protocolo escriba a súa propia versión e acabase diverxendo co tempo.

Os espazos en branco (OWS) ao principio e ao final dos valores de campo son onde difiren os protocolos: HTTP/2 e HTTP/3 rexeitanos segundo RFC 9113 §8.2.1 e RFC 9114 §4.1.2, mentres que as liñas de campo de HTTP/1.1 permítenos e recórtaos.

## Características principais

- A táboa de tokens de RFC 9110 xérase en tempo de compilación; en tempo de execución, o escáner de bytes de control escolle o nivel SIMD máis amplo, e a validación UTF-8 dos valores de campo fúsease con el nunha única pasada.
- Só existe unha copia da táboa Huffman, do codificador e do decodificador con límite superior de RFC 7541 Appendix B.
- Os enteiros con prefixo de RFC 7541 §5.1 e RFC 9204 §4.1 comparten unha mesma implementación de codificación e decodificación.
- A validación de campos de HTTP/2 e o escaneo de pseudocabeceiros serven ao mesmo tempo tanto ao cliente como ao servidor.
- Este crate tamén proporciona de forma unificada a codificación e decodificación base64url sen recheo, así como os vocabularios `Method`/`StatusCode`.
- Só depende de `hio_buf` e non introduce ningunha pila de protocolos nin bucle de eventos.
- A gramática dos valores de Cookie, o límite máximo de duración e as mensaxes de erro están proporcionados de forma unificada por este crate, para que os reutilice tanto o núcleo RPC como a capa de cookies dos dispositivos.

## Uso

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

## Interfases

- Gramática: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Enteiros con prefixo: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Vocabulario (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudocabeceiros: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
