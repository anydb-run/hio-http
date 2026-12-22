# hio_http_base

Gramática a nivel de bytes compartida por HTTP/1.1, HTTP/2 y HTTP/3.

Los tres protocolos comparten nombres de campos, bytes de control y las tablas y escáneres de codificación Huffman; se concentran aquí para evitar que cada capa de protocolo escriba su propia implementación y acabe divergiendo.

El espacio en blanco (OWS) al inicio y al final de los valores de campo es la diferencia entre protocolos: HTTP/2 y HTTP/3 lo rechazan según RFC 9113 §8.2.1 y RFC 9114 §4.1.2, mientras que las líneas de campo de HTTP/1.1 lo permiten y lo recortan.

## Características principales

- La tabla de tokens de RFC 9110 se genera en tiempo de compilación; el escáner de bytes de control selecciona en tiempo de ejecución el nivel SIMD más ancho, y la validación UTF-8 de los valores de campo se fusiona en el mismo recorrido.
- La tabla Huffman, el codificador y el decodificador con límite de la Appendix B de RFC 7541 existen cada uno en una única instancia.
- Los enteros con prefijo de RFC 7541 §5.1 y RFC 9204 §4.1 comparten una única implementación de codificación y decodificación.
- La validación de campos de HTTP/2 y el escaneo de pseudocabezados sirven simultáneamente al cliente y al servidor.
- La codificación y decodificación base64url sin relleno y los vocabularios `Method`/`StatusCode` también los proporciona de forma unificada este crate.
- Solo depende de `hio_buf`, sin introducir ninguna pila de protocolos ni bucle de eventos.
- La gramática de los valores de Cookie, el límite máximo de duración y los mensajes de error los proporciona de forma unificada este crate, para su reutilización por el núcleo RPC y la capa de cookies de dispositivos.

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

## Interfaz

- Gramática: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Enteros con prefijo: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Vocabulario (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudoencabezados: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
