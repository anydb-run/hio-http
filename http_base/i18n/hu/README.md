# hio_http_base

HTTP/1.1, HTTP/2 és HTTP/3 közös byte-szintű grammatika.

A három protokoll közös mezőneveit, vezérlő byte-jait és a Huffman-kódolás tábláit és szkennelőit itt központozza, hogy elkerülje, minden protokoll-réteg külön másolatot írjon, majd fokozatosan eltérjenek.

A mezőértékek eleji és végi whitespace-jei (OWS) a protokollok közti eltérés forrása: az HTTP/2 és az HTTP/3 az RFC 9113 §8.2.1 és az RFC 9114 §4.1.2 alapján elutasítja, az HTTP/1.1 mezősora viszont megengedi és levágja.

## Fő jellemzők

- Az RFC 9110 token-táblája fordítási időben generálódik, a vezérlő byte-szkennelés futási időben a legszélesebb SIMD-szintet választja, a mezőértékek UTF-8-ellenőrzése pedig ebbe az egyetlen körbe olvad.
- Az RFC 7541 B. függelékében szereplő Huffman-táblából, kódolóból és felső korlátos dekódolóból mindegyikből pontosan egy példány van.
- Az RFC 7541 §5.1 és az RFC 9204 §4.1 prefix integer-jei egy közös kódoló/dekódolót használnak.
- Az HTTP/2 mezőellenőrzése és a pszeudo-fej-szkennelése egyszerre szolgálja a kliensoldalt és a szerveroldalt.
- A padding nélküli base64url-kódolás/dekódolás és a `Method`/`StatusCode` szótár is ebben a crate-ben biztosítva van egységesen.
- Kizárólag a `hio_buf`-ra épül, nem vezet be protokoll-stacket vagy eseményciklust.
- A Cookie-érték grammatikáját, élettartam-felsőkorlátját és hibaüzeneteit ez a crate biztosítja egységesen, az RPC-mag és az eszközi cookie-réteg újrahasznosítására.

## Használat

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

## Interfész

- Grammatika: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Prefix integer: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Szótár (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pszeudo-fejek: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
