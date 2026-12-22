# hio_http_base

Gramadeg lefel-byt a rhannir gan HTTP/1.1, HTTP/2 a HTTP/3.

Mae'r tri phrotocol yn rhannu enwau meysydd, bytiau rheoli, a thaflebau a sganwyr codio Huffman; maent wedi'u canoli yma i osgoi i bob haen protocol ysgrifennu copi eu hun a hynny'n raddol wahanu.

Y gwag ar ddechrau a diwedd gwerthoedd maes (OWS) yw lle mae gwahaniaeth rhwng y protocoliau: mae HTTP/2 a HTTP/3 yn ei wrthod yn unol â RFC 9113 §8.2.1, RFC 9114 §4.1.2; mae llinellau maes HTTP/1.1 yn ei ganiatáu ac yn ei trimio.

## Nodweddion craidd

- Mae tabl token RFC 9110 yn cael ei gynhyrchu ar y cyfnod cyfieithu; mae sganio bytiau rheoli yn dewis y lefel SIMD eangaf ar y cyfnod rhedeg; mae gwirio UTF-8 gwerthoedd maes wedi'i gyfuno i'r un pas.
- Mae un copi yn unig o dtabl Huffman, y codwr a'r ddechodydd terfynol o Atynnedd B RFC 7541.
- Mae rhifau rhagflas RFC 7541 §5.1 a RFC 9204 §4.1 yn rhannu un set o godio a dadgodi.
- Mae gwirio meysydd HTTP/2 a sganio pen-blau ffug yn gwasanaethu'r cleient a'r gweinydd ar yr un pryd.
- Mae codwr a dadgodydd base64url heb atodi, ynghyd â'r geiriaduron `Method`/`StatusCode`, hefyd yn cael eu darparu'n unedig gan y crate hwn.
- Mae'n dibynnu ar `hio_buf` yn unig, heb fewnbynnu unrhyw stac protocol na chylch digwyddiadau.
- Mae gramadeg gwerthoedd cookie, terfyn oes, a negeseuon camgymeriad yn cael eu darparu'n unedig gan y crate hwn, i'w hailddefnyddio gan grŵn RPC a haen cookie dyfeisiau.

## Defnydd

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

## Rhyngwyneb

- Gramadeg: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Rhifau rhagflas: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Geiriadur (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pen-blau ffug: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
