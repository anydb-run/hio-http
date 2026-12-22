# hio_http_base

Byte-nivågrammatikk som deles av HTTP/1.1, HTTP/2 og HTTP/3.

De tre protokollene deler felt navn, kontrollbyteer samt tabeller og skannere for Huffman-koding. Alt er samlet her for å unngå at hvert protokolllag lager sin egen versjon som gradvis vil avvike fra de andre.

Blankrom (OWS) i begynnelsen og slutten av feltverdier er en forskjell mellom protokollene: HTTP/2 og HTTP/3 avviser dem i henhold til RFC 9113 §8.2.1 og RFC 9114 §4.1.2, mens feltlinjer i HTTP/1.1 tillater og beskjærer dem.

## Hovedtrekk

- Token-tabellen i RFC 9110 genereres under kompilering, mens skanningen av kontrollbyteer velger det bredeste SIMD-nivået under kjøring. UTF-8-valideringen av feltverdier slås sammen med dette til én og samme gjennomløping.
- Det finnes bare én versjon hver av Huffman-tabellen, koderen og dekoderen med øvre grense fra RFC 7541 Appendix B.
- Prefikstallene i RFC 7541 §5.1 og RFC 9204 §4.1 deler én og samme koder og dekoder.
- Valideringen av HTTP/2-felt og skanningen av pseudohoder betjener både klienter og servere.
- Paddingfri base64url-koding og -dekoding samt ordlister for `Method` og `StatusCode` leveres også samlet av denne crate-en.
- Den avhenger bare av `hio_buf` og introduserer ingen protokollstabler eller eventløkker.
- Grammatikken for cookieverdier, grensen for levetiden og feilmeldingene leveres samlet av denne crate-en og gjenbrukes av RPC-kjernen og enhetenes cookie-lag.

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
- Prefikstall: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Ordliste (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudohoder: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
