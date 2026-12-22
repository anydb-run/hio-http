# hio_http_base

Bytová gramatika spoločná pre HTTP/1.1, HTTP/2 a HTTP/3.

Tieto tri protokoly zdieľajú názvy polí, riadiace bajty a tabuľky aj skener Huffmanovho kódovania. Všetko je sústredené tu, aby sa jednotlivé vrstvy protokolov postupne nerozbiehali do odlišných implementácií.

Medzery (OWS) na začiatku a konci hodnôt polí tvoria rozdiel medzi protokolmi: HTTP/2 a HTTP/3 ich podľa RFC 9113 §8.2.1 a RFC 9114 §4.1.2 odmietajú, riadky polí v HTTP/1.1 ich povoľujú a orezávajú.

## Hlavné vlastnosti

- Tabuľka tokenov z RFC 9110 sa generuje počas kompilácie, skenovanie riadiacich bajtov počas behu vyberie najširšiu úroveň SIMD a overovanie UTF-8 hodnôt polí sa zlúči s týmto prechodom v jednom cykle.
- Huffmanova tabuľka, kodér a dekódovač s hornou hranicou zo dodatku B k RFC 7541 existujú iba v jednej verzii.
- Prefiksované celé čísla z RFC 7541 §5.1 a RFC 9204 §4.1 zdieľajú jedinú implementáciu kódovania a dekódovania.
- Overovanie polí HTTP/2 a skenovanie pseudohlavičiek slúži súčasne klientovi aj serveru.
- Kódovanie a dekódovanie bezplnňového base64url aj slovníky `Method` a `StatusCode` poskytuje jednotne tento crate.
- Spolieha sa iba na `hio_buf` a neimportuje žiadny protokolový stack ani eventový cyklus.
- Gramatiku hodnôt cookie, hornú hranicu platnosti a chybové hlásenia poskytuje jednotne tento crate na opätovné použitie v jadre RPC a vo vrstve cookie zariadení.

## Použitie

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

## Rozhrania

- Gramatika: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Prefiksované celé čísla: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Slovník (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudohlavičky: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
