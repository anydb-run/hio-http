# hio_http_base

Gamera asta byteyan a hevpar a HTTP/1.1, HTTP/2 û HTTP/3.

Her sê protokolan navên qadan, byteyên kontrolê, tabloyên kodkirina Huffman û skanerên hevpar bi kar tînin; ev hemû li vir hatine navendkirin, da ku qatên protokolê yên cuda naverê xwe bi xwe binivîsin û bi demê re ji hev dûr nekin.

Valahiyên li serî û dawiyê yên nirxên qadan (OWS) ew cûdahî di navbera protokolan de nîşan dide: HTTP/2 û HTTP/3 li gorî RFC 9113 §8.2.1 û RFC 9114 §4.1.2 wan red dikin, lê rêzên qadan ên HTTP/1.1 dihêlin wan û dûv re wan kêm dikin.

## Taybetmendiyên bingehîn

- Tabloya tokenan a RFC 9110 di dema kompîlasyonê de tê çêkirin; skanekirina byteyên kontrolê di dema pêkanînê de firehtirîn asta SIMD hilbijêre; piştrastkirina UTF-8 ya nirxên qadan bi vê skanê re di heman derbasbûnekê de tê yekxistin.
- Ji tabloya Huffman, kodker û dekodera bi sînor a RFC 7541 Appendix B tenê yek ji her yekê heye.
- Hejmarên pêşgirê yên RFC 7541 §5.1 û RFC 9204 §4.1 yek kodker/dekoderê hevpar bi kar tînin.
- Piştrastkirina qadan a HTTP/2 û skanekirina sernavên sexte di heman demê de ji bo xerîdar û serverê xizmetê dikin.
- Kodkirina/dekodkirina base64url-a bêperde û lîsteya peyvên `Method`/`StatusCode` jî ji aliyê vê crate-ê ve bi awayekî yekgirtî tên peyda kirin.
- Tenê bi `hio_buf` ve girêdayî ye û tu stacka protokolê an jî çerxa bûyeran nîşan nade.
- Gamera nirxên Cookie, sînorê temenê û peyvên şîroveyên xeletiyê ji aliyê vê crate-ê ve bi awayekî yekgirtî tên peyda kirin, da ku navenda RPC û qata cookie-ya amûran wan ji nû ve bi kar bînin.

## Bikaranîn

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

## Navber

- Gramer: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Hejmarên pêşgirê: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Lîsteya peyvan (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Sernavên sexte: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
