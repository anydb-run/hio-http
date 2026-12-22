# hio_http_base

Utungaji wa kiwango cha baiti ushirikiana kati ya HTTP/1.1, HTTP/2 na HTTP/3.

Mifumo mitatu ya itifaki inashiriki majina ya viwango, baiti za udhibiti, jedwali la uwekaji Huffman na kifaa cha kuskeni; vyote vimekusanywa hapa ili kuepuka kila tabaka la itifaki kuandika nakala yake na hatimaye kutenganika.

Tofauti kati ya itifaki zinatokana na nafasi tupu (OWS) mwanzoni na mwishoni mwa thamani za viwango: HTTP/2 na HTTP/3 huzikataa kulingana na RFC 9113 §8.2.1 na RFC 9114 §4.1.2, ilhali mistari ya viwango ya HTTP/1.1 huiruhusu na kuzipunguza.

## Sifa kuu

- Jedwali la tokeni la RFC 9110 huzalishwa wakati wa uundaji, ukeni wa baiti za udhibiti huchagua kiwango cha juu zaidi cha SIMD wakati wa utekelezaji, na uthibitishaji wa UTF-8 wa thamani za viwango hupachikwa katika safari moja hiyo hiyo.
- Jedwali la Huffman, kifaa cha kuweka na kifaa cha kufasiri chenye kikomo vya RFC 7541 Appendix B vyote vipo mara moja tu.
- Namba kamili za kiambishi za RFC 7541 §5.1 na RFC 9204 §4.1 zinashiriki kifaa kimoja cha kuweka na kufasiri.
- Uthibitishaji wa viwango vya HTTP/2 na ukeni wa vichwa vya bandia hudhuru wateja na seva kwa wakati mmoja.
- Uwekaji na kufasiri base64url bila ujazo wa kujaza, pamoja na leksikoni za `Method`/`StatusCode`, pia hutolewa kwa namna ya muungano na crate hii.
- Hutegemea `hio_buf` pekee, bila kuingiza stack yoyote ya itifaki au mzunguko wa matukio.
- Utungaji wa thamani za cookie, kikomo cha muda wa uhai na ujumbe wa makosa hutolewa kwa namna ya muungano na crate hii, ili vitumike tena na kiini cha RPC pamoja na tabaka la cookie za vifaa.

## Matumizi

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

## Vizio

- Utungaji: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Namba kamili za kiambishi: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Leksikoni (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Vichwa vya bandia: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
