# hio_http_base

Byte-nivå-grammatikk som er felles for HTTP/1.1, HTTP/2 og HTTP/3.

Dei tre protokollane deler feltnamn, kontrollbyte og tabellar og skannarar for Huffman-koding. Alt er samla her for å unngå at kvar protokollag skriv sin eigen versjon, som så grad

Blank i starten og slutten av feltverdiar (OWS) er kjernen i protokollskilnaden: HTTP/2 og HTTP/3 avviser dei i samsvar med RFC 9113 §8.2.1 og RFC 9114 §4.1.2, medan feltrekkjer i HTTP/1.1 tillèt og beskjærer dei.

## Kjenneteikn

- Token-tabellen i RFC 9110 blir generert under kompilering; skanninga av styrebyte vel det breiaste SIMD-nivået ved køyring, og UTF-8-valideringa av feltverdiar blir slått saman med denne skanninga til éin og same gjennomløping.
- Det finst berre éin Huffman-tabell, éin koder og éin avkodar med øvre grense, alt frå Appendix B i RFC 7541.
- Prefiksheiltala i RFC 7541 §5.1 og RFC 9204 §4.1 deler éin og same koding og avkoding.
- Feltvalidering for HTTP/2 og skanning av pseudotestar tenar både klient og tenar samstundes.
- Koding og avkoding av base64url utan utfylling, i tillegg til ordlistene for `Method`/`StatusCode`, blir òg levert samla av denne crate-en.
- Berre avhengig av `hio_buf`; innfører ingen protokollstabel eller hendingssyklus.
- Grammatikken for cookie-verdiar, grensa for levetid og feilmeldingane blir levert samla av denne crate-en, og kan gjenbrukast av RPC-kjernen og cookie-laget på eininga.

## Bruk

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

## Grensesnitt

- Grammatikk: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Prefiksheiltal: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Ordliste (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudotestar: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
