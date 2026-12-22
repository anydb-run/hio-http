# hio_http_base

HTTP/1.1، HTTP/2 ۋە HTTP/3 ئورتاق ئىشلىتىدىغان بايت سەۋىيەلىك گرامماتىكا.

ئۈچ خىل پروتوكول مەيدان ئىسىملىرى، كونترول بايتلىرى ۋە Huffman كودلاش جەدۋىلى بىلەن سىكاننېرلىرىنى ئورتاق ئىشلىتىدۇ؛ بۇلار مۇشۇ يەردە مەركەزلەشتۈرۈلگەن بولۇپ، ھەر بىر پروتوكول قەۋىتى ئايرىم بىر نۇسخا يېزىپ تەدرىجىي ھالدا پەرقلىنىپ كېتىشتىن ساقلىنىدۇ.

مەيدان قىممىتىنىڭ بېشى-ئاخىرىدىكى بوشلۇقلار (OWS) پروتوكوللار ئوتتۇرىسىدىكى پەرقنىڭ نۇقتىسىدۇر: HTTP/2 ۋە HTTP/3 بۇنى RFC 9113 §8.2.1 ۋە RFC 9114 §4.1.2 بويىچە رەت قىلىدۇ، HTTP/1.1 بولسا مەيدان سەترىدە بوشلۇققا يول قويۇپ ئۇنى قىسقارتىدۇ.

## ئاساسىي ئالاھىدىلىكلەر

- RFC 9110 نىڭ token جەدۋىلى كومپىلياتسىيە مەزگىلىدە ھاسىل قىلىنىدۇ؛ كونترول بايتلىرىنى سىكاننېرلاشتا ئەڭ كەڭ SIMD سەۋىيەسى تاللىنىدۇ، مەيدان قىممىتىنىڭ UTF-8 تەكشۈرۈشىمۇ شۇ بىر قېتىملىق ئايلىنىشقا بىرلەشتۈرۈلىدۇ.
- RFC 7541 Appendix B دىكى Huffman جەدۋىلى، كودلاغۇچ ۋە چەكلىك چەككە ئىگە كود ئاچقۇچنىڭ ھەر بىرىدىن پەقەت بىر نۇسخىلا بار.
- RFC 7541 §5.1 ۋە RFC 9204 §4.1 دىكى ئالدىنقى سانلار بىرلا كودلاش-كود ئاچىش سىستېمىسىنى ئورتاق ئىشلىتىدۇ.
- HTTP/2 مەيدان تەكشۈرۈشى ۋە ساختا باش سۆز سىكاننېرلىنىشى خېرىدار ۋە مۇلازىمەتچى تەرەپكە تەڭ مۇلازىمەت قىلىدۇ.
- قوشۇمچە قوشۇلمىغان base64url كودلاش-كود ئاچىش ۋە `Method`/`StatusCode` سۆزلىمىلىرىمۇ مۇشۇ crate تەرىپىدىن بىرلىكتە تەمىنلىنىدۇ.
- پەقەت `hio_buf` غا تايىنىدۇ، ھېچقانداق پروتوكول قاتلىمى ياكى ۋەقە ئايلانما سىستېمىسىنى كىرگۈزمەيدۇ.
- Cookie قىممىتىنىڭ گرامماتىكىسى، ئۆمرىنىڭ ئەڭ يۇقىرى چېكى ۋە خاتالىق بايانلىرىمۇ مۇشۇ crate تەرىپىدىن بىرلىكتە تەمىنلىنىپ، RPC يادروسى ۋە ئۈسكۈنە cookie قەۋىتى تەرىپىدىن قايتا ئىشلىتىلىدۇ.

## ئىشلىتىش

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

## ئارايۈز

- گرامماتىكا: `is_tchar`、`is_token`、`has_bad_ctl`、`has_bad_field_ctl`、`validate_field_value`、`FieldValErr`、`trim_ows`、`is_hop_field`、`H2FieldErr`、`h2_field_err`、`h2_field_str_err`、`h2_response_name_ok`、`h2_response_field_ok`、`h2_trailer_field_ok`、`is_host_byte`、`valid_authority`、`valid_path`、`parse_decimal_u64`、`scheme_prefix_len`、`DEFAULT_MAX_FIELD_CNT`、`is_forbidden_trailer`、`te_trailers`、`h2_request_field_ok`、`parse_status_code`.
- Huffman: `huffman_len`、`huffman_encode`、`huffman_encode_into`、`huffman_decode`、`HuffmanError`.
- ئالدىنقى سانلار: `ByteSink`、`encode`、`decode`、`PrefixIntErr`.
- Base64url (`b64`): `encoded_len`、`encode`、`decode`、`decode_exact`.
- سۆزلىمىلەر (`vocab`): `Method` (`from_bytes`、`as_str`、`is_head`、`is_idempotent`)، `StatusCode` (`from_u16`、`as_u16`、`is_success`、`is_bodyless`、`reason`).
- ساختا باش سۆزلەر: `Pseudo`、`FieldErr`、`scan_pseudo`、`PseudoReqErr`、`validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`、`ERR_NAME`、`ERR_VALUE`、`value_ok`.
