# hio_http_base

Gramadach leibhéal baithe a roinneann HTTP/1.1, HTTP/2 agus HTTP/3.

Roinneann na trí phrotacal ainmneacha réimsí, baitheanna rialaithe, táblaí Huffman agus scánóirí; tá siad comhchruinnithe anseo chun gan leagan ar leith a scríobh do gach leibhéal prótacail agus iad ag éagsúlú de réir a chéile.

Is é an spás bán (OWS) ag toise agus ag deireadh luachanna réimsí an difríocht idir na prótacail: diúltaíonn HTTP/2 agus HTTP/3 de réir RFC 9113 §8.2.1 agus RFC 9114 §4.1.2, agus ceadaíonn línte réimsí HTTP/1.1 agus gearrann an spás bán.

## Príomhthréithe

- Gintear tábla token RFC 9110 ag an am compaillithe; roghnaíonn scáineadh baitheanna rialaithe an leibhéal SIMD is leithne ag an am rite; agus comhtháthaítear fíordheimhniú UTF-8 luachanna réimsí leis chun aon thuras amháin a dhéanamh.
- Níl ach aon tábla Huffman amháin, aon chódaitheoir amháin agus aon dhíchódaitheoir teoranta amháin ann do RFC 7541 Appendix B.
- Roinneann slánuimhreacha réamhshlabhra RFC 7541 §5.1 agus RFC 9204 §4.1 aon ghnéithe códála agus díchódála amháin.
- Freastalaíonn fíordheimhniú réimsí HTTP/2 agus scáineadh bhfocheannteaslanna ar an gcliant agus ar an bhfreastalaí araon.
- Soláthraíonn an crate seo freisin códú agus díchódú base64url gan líonadh, chomh maith le focaireacht `Method`/`StatusCode`.
- Ní bhraitheann sé ach ar `hio_buf`, gan aon stac prótacail ná timthriall imeachtaí a thabhairt isteach.
- Soláthraíonn an crate seo go comhchuibheasach gramadach luachanna cóicí, srianta aois agus teachtaireachtaí earráide, chun iad a athúsáid ag croílár RPC agus ag leibhéal cóicí gléasanna.

## Úsáid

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

## Comhéadain

- Gramadach: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Slánuimhreacha réamhshlabhra: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Focaireacht (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Focheannteaslanna: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cóicí (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
