# hio_http_base

HTTP/1.1, HTTP/2 ja HTTP/3 ühine baitide taseme grammatika.

Kõik kolm protokolli jagavad väljanimesid, juhtbaitide tabeleid ja skannerit ning Huffman-i kodeerimise tabeleid; need on koondatud siia, et vältida iga protokollikihi eraldi kirjutamist ja hilisemat lahknevust.

Väljaväärtuste algus- ja lõpuotsas olevad tühikud (OWS) on protokollide erinevus: HTTP/2 ja HTTP/3 lükkavad need RFC 9113 §8.2.1 ja RFC 9114 §4.1.2 kohaselt tagasi, samas kui HTTP/1.1 väljaridad lubavad ja kärivad need.

## Põhiomadused

- RFC 9110 tokenite tabel genereeritakse kompilatsiooni ajal, juhtbaitide skannimisel valitakse käivitamisel kõige laiem SIMD-tase ning väljaväärtuste UTF-8 kontroll ühendatakse sellega üheks samaks läbikäiguks.
- RFC 7541 lisas B olevad Huffman-i tabelid, kodeerija ja piiratud mahutavusega dekodeerija on kõik ainult ühes eksemplaris.
- RFC 7541 §5.1 ja RFC 9204 §4.1 eesliitega täisarvud jagavad ühist kodeerimist ja dekodeerimist.
- HTTP/2 väljade kontroll ja pseudopealkirjade skannimine teenindavad korraga nii klienti kui serverit.
- Padistamata base64url-i kodeerimine ja dekodeerimine ning `Method`/`StatusCode` sõnavara pakub ühtselt sama crate.
- Sõltub ainult `hio_buf`-ist ega too sisse ühtegi protokollihampi ega sündmussilma.
- Küpsiste väärtuste grammatika, maksimaalne kehtivusaeg ja veateated pakub ühtselt see crate, et RPC tuum ja seadmete küpsiste kiht saaksid neid taaskasutada.

## Kasutamine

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

## Liidesed

- Grammatika: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Eesliitega täisarvud: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Sõnavara (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudopealkirjad: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Küpsised (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
