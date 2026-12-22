# hio_http_base

Byte-niveau-grammatik, der deles af HTTP/1.1, HTTP/2 og HTTP/3.

De tre protokoller deler feltnavne, kontrolbytes samt Huffman-tabeller og -scannere. De er samlet her, så hver protokollag ikke skriver sin egen version, der gradvist udvikler sig i hver sin retning.

Mellemrum (OWS) foran og efter feltværdier er det sted, hvor protokollerne adskiller sig: HTTP/2 og HTTP/3 afviser dem ifølge RFC 9113 §8.2.1 og RFC 9114 §4.1.2, mens feltlinjer i HTTP/1.1 tillader og beskærer dem.

## Kernegenskaber

- Token-tabellen i RFC 9110 genereres under kompilering, scanningen af kontrolbytes vælger den bredeste SIMD-niveau under kørsel, og valideringen af feltværdiers UTF-8-kodning integreres i samme gennemløb.
- Der findes kun én version hver af Huffman-tabellen, koderen og afkoderen med øvre grænse fra RFC 7541 Appendix B.
- Præfixheltal ifølge RFC 7541 §5.1 og RFC 9204 §4.1 deler én samlet kode- og afkodningsimplementering.
- Valideringen af HTTP/2-felt og scanningen af pseudohoveder betjener både klient og server.
- Kodning og afkodning af base64url uden padding samt ordforråd for `Method`/`StatusCode` leveres også samlet af dette crate.
- Det afhænger kun af `hio_buf` og indfører ingen protokollstakke eller eventloop.
- Grammatik for cookieværdier, øvre grænse for levetid samt fejlmeddelelser leveres samlet af dette crate og genbruges af RPC-kernen og enhedernes cookie-lag.

## Brug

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

## Grænseflader

- Grammatik: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Præfixheltal: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Ordforråd (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudohoveder: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookies (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
