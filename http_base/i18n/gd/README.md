# hio_http_base

An cànain bhunait-bhìocaid a tha aig HTTP/1.1, HTTP/2 agus HTTP/3 còmhla.

Tha na trì pròtacalan ag aonachadh ainmean raoin, bhìocaid-smachd, agus clàran is sganadairean airson còdachadh Huffman an seo, gus nach sgrìobh gach sreath phròtacail leth-bhreac fhèin agus gun fàs iad às a chèile.

'S e fàgail (OWS) aig toiseach is deireadh luachan raoin far a bheil na pròtacalan eadar-dhealaichte: tha HTTP/2 agus HTTP/3 gan diùltadh a rèir RFC 9113 §8.2.1 agus RFC 9114 §4.1.2, ach tha loidhnichean raoin HTTP/1.1 gan ceadachadh agus gan gearradh.

## Prìomh fheartan

- Tha clàr token RFC 9110 air a ghineadh aig àm co-dhèanaimh; thaghas an sganadh bhìocaid-smachd an ìre SIMD as leithid aig àm ruith; agus thathar a' cothlamadh dearbhadh UTF-8 luachan raoin ris an aon turas-sganadh.
- Chan eil ach aon chloinn de chlàr Huffman, aon chòdaiche agus aon dhì-chòdaiche le crìoch àrdachd ann an Apendix B de RFC 7541.
- Tha na h-àireamhan ro-làimh ann an RFC 7541 §5.1 agus RFC 9204 §4.1 ag aonachadh aon chòdaiche is dì-chòdaiche.
- Tha dearbhadh raoin HTTP/2 agus sganadh fìor-aghaidhean a' frithealadh an neach-dèiligidh is an frithealaiche aig an aon àm.
- Tha an crate seo cuideachd a' solarachadh gu coitcheann còdaiche is dì-chòdaiche base64url gun lànachadh, agus briathrachasan `Method`/`StatusCode`.
- Chan eil e an urra ach ri `hio_buf`, gun stac-pròtacal no lùb-earrannan sam bith a thoirt a-steach.
- Tha an crate seo a' solarachadh gu coitcheann cànain luachan Cookie, crìoch ùine-beatha agus teachdaireachdan mearachd, airson an ath-chleachdadh le cridhe RPC is sreath Cookie innealan.

## Cleachdadh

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

## Eadar-aghaidhean

- Cànain: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Àireamhan ro-làimh: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Briathrachas (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Fìor-aghaidhean: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
