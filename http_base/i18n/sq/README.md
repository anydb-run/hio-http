# hio_http_base

Gramatika në nivel byte, e përbashkët midis HTTP/1.1, HTTP/2 dhe HTTP/3.

Të tri protokollat përdorin të njëjtat emra fushash, byte kontrolli dhe tabelat e skanuesit të kodimit Huffman; të gjitha janë të qendruara këtu, për të evituar që çdo shtresë protokollit të shkruejë një kopje veç dhe më pas të degëzohet gradualisht.

Boshllëkat në fillim dhe fund të vlerave të fushave (OWS) janë pikë e dallimit mes protokolleve: HTTP/2 dhe HTTP/3 i refuzojnë sipas RFC 9113 §8.2.1, RFC 9114 §4.1.2, ndërsa rreshtat e fushave në HTTP/1.1 i lejojnë dhe i presin.

## Karakteristikat kryesore

- Tabela e token-eve e RFC 9110 gjenerohet në kohën e kompilimit; skanimi i byte-ve të kontrollit zgjedh në kohën e ekzekutimit nivelin më të gjerë SIMD, dhe verifikimi UTF-8 i vlerave të fushave ndërthuret me të në të njëjtën kalim.
- Tabela Huffman, koduesi dhe dekoduesi me kufi të RFC 7541 Appendix B ekzistojnë vetëm nga një kopje.
- Integjerat me prefiks të RFC 7541 §5.1 dhe RFC 9204 §4.1 përdorin të njëjtën kopje kodimi dhe dekodimi.
- Verifikimi i fushave të HTTP/2 dhe skanimi i pseudo-kokave shërbejnë njëkohësisht klientit dhe serverit.
- Kodimi dhe dekodimi base64url pa mbushje, si edhe fjalorët `Method`/`StatusCode`, ofrohen gjithashtu në mënyrë të unifikuar nga ky crate.
- Varësi e vetme është `hio_buf`; nuk futet asnjë grumbull protokollësh apo cikël ngjarjesh.
- Gramatika e vlerave të cookie-ve, kufiri i jetëgjatësisë dhe tekste të gabimeve ofrohen në mënyrë të unifikuar nga ky crate, për t'u ripërdorur nga bërthama RPC dhe shtresa e cookie-ve të pajisjeve.

## Përdorimi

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

## Interfaqet

- Gramatika: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Integjerat me prefiks: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Fjalori (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudo-kokat: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
