# hio_http_base

Byte-nivågrammatik som delas av HTTP/1.1, HTTP/2 och HTTP/3.

De tre protokollen delar fältnamn, kontrollbyte samt tabeller och skannrar för Huffman-kodning. Allt är samlat här för att undvika att varje protokollager skriver sin egen version som gradvis divergerar.

Blanksteg (OWS) i början och slutet av fältvärden är en protokollskillnad: HTTP/2 och HTTP/3 förbjuder dem enligt RFC 9113 §8.2.1 respektive RFC 9114 §4.1.2, medan fältrader i HTTP/1.1 tillåter och trimmar dem.

## Huvuddrag

- Token-tabellen i RFC 9110 genereras vid kompilering, skanningen av kontrollbyte väljer den bredaste SIMD-nivån vid körning, och UTF-8-valideringen av fältvärden slås samman med den i samma genomgång.
- Huffman-tabellen, kodaren och den begränsade avkodaren från RFC 7541 Appendix B finns alla bara i en enda instans.
- Prefixheltal från RFC 7541 §5.1 och RFC 9204 §4.1 delar en gemensam kodnings- och avkodningsimplementering.
- Valideringen av HTTP/2-fält och skanningen av pseudohuvuden betjänar både klient och server samtidigt.
- Kodning och avkodning av base64url utan utfyllnad samt ordförråden `Method` och `StatusCode` tillhandahålls också enhetligt av denna crate.
- Endast beroende av `hio_buf`; introducerar inga protokollstackar eller eventloopar.
- Grammatik för cookie-värden, maximal livslängd samt felmeddelanden tillhandahålls enhetligt av denna crate för återanvändning i RPC-kärnan och enheters cookie-lager.

## Användning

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

## Gränssnitt

- Grammatik: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Prefixheltal: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Ordförråd (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudohuvuden: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookies (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
