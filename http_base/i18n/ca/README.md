# hio_http_base

Gramàtica a nivell de bytes compartida per HTTP/1.1, HTTP/2 i HTTP/3.

Els tres protocols comparteixen els noms de camp, els bytes de control i les taules i l'escàner de codificació Huffman; tot queda concentrat aquí per evitar que cada capa de protocol en escrigui una còpia pròpia i que acabin divergint progressivament.

Els espais en blanc inicials i finals del valor de camp (OWS) són el punt de divergència entre protocols: HTTP/2 i HTTP/3 els rebutgen d'acord amb RFC 9113 §8.2.1 i RFC 9114 §4.1.2, mentre que les línies de camp d'HTTP/1.1 els admeten i els retallen.

## Característiques principals

- La taula de tokens de RFC 9110 es genera en temps de compilació; l'escaneig dels bytes de control selecciona en temps d'execució el nivell SIMD més ample, i la validació UTF-8 del valor de camp s'hi fusiona en un sol recorregut.
- Hi ha una única còpia de la taula Huffman de l'annex B de RFC 7541, del codificador i del descodificador amb límit.
- Els enters amb prefix de RFC 7541 §5.1 i RFC 9204 §4.1 comparteixen un únic parell de codificació i descodificació.
- La validació de camps d'HTTP/2 i l'escaneig de pseudoencapçalaments serveixen simultàniament tant el client com el servidor.
- Aquest crate també proporciona de manera unificada la codificació i descodificació base64url sense farciment i els vocabularis `Method`/`StatusCode`.
- Només depèn de `hio_buf` i no introdueix cap pila de protocols ni cap bucle d'esdeveniments.
- Aquest crate proporciona de manera unificada la gramàtica dels valors de cookie, el límit de vida màxim i els missatges d'error, perquè els reutilitzin el nucli RPC i la capa de cookies dels dispositius.

## Ús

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

## Interfície

- Gramàtica: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Enters amb prefix: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Vocabulari (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudoencapçalaments: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookies (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
