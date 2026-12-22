# hio_http_base

Die gedeelde bytevlak-grammatika vir HTTP/1.1, HTTP/2 en HTTP/3.

Die drie protokolle deel dieselfde veldname, beheerbytes en die Huffman-koderingstabelle en skanner; dit word hier saamgevoeg om te voorkom dat elke protokolvlak sy eie implementering skryf en geleidelik uitmekaar beweeg.

Die witruimte (OWS) aan die begin en einde van veldwaardes is waar die protokolle verskil: HTTP/2 en HTTP/3 verwerp dit volgens RFC 9113 §8.2.1 en RFC 9114 §4.1.2, terwyl HTTP/1.1 se veldregels dit toelaat en afkap.

## Kernkenmerke

- Die token-tabel in RFC 9110 word tydens kompilasie gegenereer; die skandering van beheerbytes kies tydens uitvoering die breedste beskikbare SIMD-vlak, en die UTF-8-validering van veldwaardes word daarin saamgesmelt tot dieselfde deurloop.
- Daar is slegs een kopie elk van die Huffman-tabel, die koderaar en die afkoderaar met 'n maksimumlimiet uit RFC 7541 Appendix B.
- Die voorvoegselheeltalle uit RFC 7541 §5.1 en RFC 9204 §4.1 deel dieselfde koderings- en afkoderingsimplementering.
- Die veldvalidering en skandering van pseudo-headers in HTTP/2 bedien sowel kliënte as bedieners.
- Die kodering en afkodering van base64url sonder opvulling, asook die `Method`-/`StatusCode`-woordeboeke, word ook deur hierdie crate eenvormig verskaf.
- Dit maak slegs staat op `hio_buf` en bring geen protokolstapel of gebeurtenislus in nie.
- Die grammatika vir koekiewaardes, die maksimumleeftyd en foutboodskappe word eenvormig deur hierdie crate verskaf en kan deur die RPC-kern en die koekielag van toestelle hergebruik word.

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

- Grammatika: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Voorvoegselheeltalle: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Woordeboek (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudo-headers: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Koekies (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
