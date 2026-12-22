# hio_http_base

دەستووری ئاستی بایتی هاوبەشی HTTP/1.1 و HTTP/2 و HTTP/3.

هەر سێ پرۆتۆکۆل ناوی فیلدەکان، بایتی کۆنترۆڵ و خشتەی کۆدکردنی Huffman و سکانەریان هاوبەش دەکەن؛ هەموو لێرە کۆکراونەتەوە بۆ ئەوەی هەر چینی پرۆتۆکۆلەکە دەیەنووسی و بە تێپەڕبوونی کات لێک نەجیاونەوە.

بۆشاییی سەرەتا و کۆتاییی بەهای فیلد (OWS) ئەو شوێنەیە کە پرۆتۆکۆلەکان جیاوазن: HTTP/2 و HTTP/3 بەپێی RFC 9113 §8.2.1 و RFC 9114 §4.1.2 ڕەیان دەدەنەوە، ڕیزی فیلدی HTTP/1.1 ڕێگەی پێدات و دەیبڕێتەوە.

## تایبەتمەندییە سەرەکییەکان

- خشتەی tokenی RFC 9110 لە کاتی کۆمپایلکردن دروست دەکرێت؛ سکانکردنی بایتی کۆنترۆڵ لە کاتی جێبەجێکردندا پانترین ئاستی SIMD هەڵدەبژێرێت؛ پشکنینی UTF-8ی بەهای فیلد لەگەڵ ئەودا لە هەمان تێپەڕیندا یەکدەخرێتەوە.
- خشتەی Huffman، کۆدکەر و کۆدشکێنە سنووردارەکەی RFC 7541 Appendix B هەریەکە تەنها یەک دڵن.
- ژمارەی پێشگری RFC 7541 §5.1 و RFC 9204 §4.1 یەک کۆدکەر/کۆدشکێنە هاوبەش بەکاردەهێنن.
- پشکنینی فیلدی HTTP/2 و سکانکردنی پێش‌سەردێڕ هەردووکیان خزمەت بە کلایەنت و سێرڤەر دەکەن.
- کۆدکردن/کۆدشکاندنی base64url بێ پڕکردنەوە و وشەنامەی `Method`/`StatusCode` هەروەها بە شێوەی یەکگرتوویی لەلایەن ئەم crateـەوە دابین دەکرێن.
- تەنها پشت بە `hio_buf` دەبەستێت؛ هیچ ستێکی پرۆتۆکۆل یان بازنەی ڕووداوی ناهێنێتە ناوەوە.
- دەستووری بەهای Cookie، سنووری تەمەن و پەیامە هەڵەکان بە شێوەی یەکگرتوویی لەلایەن ئەم crateـەوە دابین دەکرێن، بۆ بەکارهێنانی دووبارە لە ناوکی RPC و چینی cookieی ئامێر.

## بەکارهێنان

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

## ڕووکار

- دەستوور: `is_tchar`、`is_token`、`has_bad_ctl`、`has_bad_field_ctl`、`validate_field_value`、`FieldValErr`、`trim_ows`、`is_hop_field`、`H2FieldErr`、`h2_field_err`、`h2_field_str_err`、`h2_response_name_ok`、`h2_response_field_ok`、`h2_trailer_field_ok`、`is_host_byte`、`valid_authority`、`valid_path`、`parse_decimal_u64`、`scheme_prefix_len`、`DEFAULT_MAX_FIELD_CNT`、`is_forbidden_trailer`、`te_trailers`、`h2_request_field_ok`、`parse_status_code`.
- Huffman: `huffman_len`、`huffman_encode`、`huffman_encode_into`、`huffman_decode`、`HuffmanError`.
- ژمارەی پێشگر: `ByteSink`、`encode`、`decode`、`PrefixIntErr`.
- Base64url（`b64`）: `encoded_len`、`encode`、`decode`、`decode_exact`.
- وشەنامە（`vocab`）: `Method`（`from_bytes`、`as_str`、`is_head`、`is_idempotent`）、`StatusCode`（`from_u16`、`as_u16`、`is_success`、`is_bodyless`、`reason`）.
- پێش‌سەردێڕ: `Pseudo`、`FieldErr`、`scan_pseudo`、`PseudoReqErr`、`validate_request_pseudo`.
- Cookie（`cookie`）: `MAX_AGE_SEC`、`ERR_NAME`、`ERR_VALUE`、`value_ok`.
