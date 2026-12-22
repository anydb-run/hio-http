# hio_http_base

Byttumhverfis regluverk sem HTTP/1.1, HTTP/2 og HTTP/3 eiga sameiginlegt.

Þrjár samskiptareglur deila sviðsnöfnum, stýribyttum og Huffman-töflum og skönnunaraðgerðum; allt er safnað hér saman til að koma í veg fyrir að hvert samskiptalag skrifi eina útgáfu sína og þannig farið smám saman að skilast í.

Hvíta rúm (OWS) í byrjun og loki sviðsgilda er þar sem munurinn á samskiptareglum liggur: HTTP/2 og HTTP/3 hafna þeim samkvæmt RFC 9113 §8.2.1 og RFC 9114 §4.1.2, en sviðslínur í HTTP/1.1 leyfa þær og klippa þær niður.

## Helstu eiginleikar

- Token-töflurnar úr RFC 9110 eru myndaðar á þýðingartíma; skönnun stýribytta velur breiðustu SIMD-stigið á keyrslutíma; UTF-8-gildisprófun sviðsgilda er samþættað þessu í einni og sömu ferð yfir gögnin.
- Huffman-töflurnar, kóðunarforritið og takmarkaður afkóðarinn úr RFC 7541 Appendix B eru hver aðeins til í einni útgáfu.
- Formálsfjölmennin úr RFC 7541 §5.1 og RFC 9204 §4.1 deila einni og sömu kóðunar- og afkóðunaraðgerð.
- Gildisprófun sviðsgilda og skönnun gervihauka í HTTP/2 þjónar bæði viðskiptavinum og þjónum.
- Kóðun og afkóðun base64url án fyllingar og orðasafn `Method`/`StatusCode` eru einnig veitt samræmt af þessum crate.
- Styðst aðeins við `hio_buf` og innleiðir hvorki neinn samskiptahaldara né atburðarhring.
- Regluverk fyrir gildi cookie, hámarksaldur og villuskilaboð eru veitt samræmt af þessum crate, til endurnýtingar í RPC-kjarna og cookie-lagi tækja.

## Notkun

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

## Viðmót

- Regluverk: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Formálsfjölmenni: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Orðasöfn (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Gervihaukar: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
