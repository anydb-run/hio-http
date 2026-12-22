# hio_http_base

Byte-niveau grammatica die HTTP/1.1, HTTP/2 en HTTP/3 delen.

De drie protocollen delen veldnamen, besturingsbytes en tabellen en scanners voor Huffman-codering. Deze zijn hier centraal ondergebracht om te voorkomen dat elk protocolniveau een eigen versie schrijft die geleidelijk divergeert.

De witruimte (OWS) aan begin en einde van veldwaarden vormt een protocolverschil: HTTP/2 en HTTP/3 wijzen dit af conform RFC 9113 §8.2.1 en RFC 9114 §4.1.2, terwijl veldregels in HTTP/1.1 dit toelaten en de witruimte afkappen.

## Kernkenmerken

- De token-tabel uit RFC 9110 wordt op compileertijd gegenereerd. De scan op besturingsbytes kiest op runtime het breedste SIMD-niveau; de UTF-8-validatie van veldwaarden is hiermee samengevoegd tot één enkele doorloop.
- Van de Huffman-tabel, de encoder en de decoder met bovengrens uit RFC 7541 Appendix B is er slechts één exemplaar.
- De prefix-gehele getallen uit RFC 7541 §5.1 en RFC 9204 §4.1 delen één gezamenlijke encoder/decoder.
- De veldvalidatie en de scan op pseudo-headers in HTTP/2 dienen zowel de client- als de serverside.
- De base64url-encodering/decodering zonder padding en de woordlijsten voor `Method`/`StatusCode` worden eveneens uniform door deze crate geleverd.
- Enige afhankelijkheid is `hio_buf`; er wordt geen protocolstack of eventloop geïntroduceerd.
- De grammatica voor cookie-waarden, de levensduurlimiet en de foutmeldingen worden uniform door deze crate geleverd, ter hergebruik door de RPC-kern en de cookie-laag van apparaten.

## Gebruik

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

## Interfaces

- Grammatica: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Prefix-gehele getallen: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Woordlijsten (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudo-headers: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookies (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
