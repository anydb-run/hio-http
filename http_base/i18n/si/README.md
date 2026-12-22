# hio_http_base

HTTP/1.1, HTTP/2 සහ HTTP/3 ට පොදු බයිට් මට්ටමේ ව්‍යාකරණය.

ප්‍රොටෝකෝල තුනම ක්ෂේත්‍ර නාම, පාලක බයිට් සහ Huffman කේතකරණ වගු සහ ස්කෑනර පොදුවේ භාවිතා කරමින් මෙහි එකතු කර ඇත; එමඟින් සෑම ප්‍රොටෝකෝල ස්තරයකම වෙන වෙනම ලිවීමෙන් කාලයත් සමඟ වෙන්වීම වළක්වා ඇත.

ක්ෂේත්‍ර අගයන්ගේ මුල සහ අග හිස් අකුරු (OWS) ප්‍රොටෝකෝල අතර වෙනස වේ: HTTP/2 සහ HTTP/3, RFC 9113 §8.2.1 සහ RFC 9114 §4.1.2 අනුව ඒවා ප්‍රතික්ෂේප කරන අතර, HTTP/1.1 හි ක්ෂේත්‍ර පේළි ඒවා ඉරණවාට අවදමා ඉවත් කරයි.

## ප්‍රධාන ලක්ෂණ

- RFC 9110 හි token වගුව සංකලන කාලයේදී ජනනය කරන අතර, පාලක බයිට් ස්කෑනිං ක්‍රියාකාරී කාලයේදී පුළුල්ම SIMD මට්ටම තෝරා ගනී; ක්ෂේත්‍ර අගයන්ගේ UTF-8 සත්‍යාපනය එයට ඒකාබද්ධ කර එකම සංචරණයකින් සිදු කරයි.
- RFC 7541 Appendix B හි Huffman වගුව, කේතකය සහ සීමායුක්ත විකේතකය යන ඒවා එකින් එකක් පමණක් ඇත.
- RFC 7541 §5.1 සහ RFC 9204 §4.1 හි පූර්වප්‍රස්තාර පූර්ණ සංඛ්‍යා එකම කේතන/විකේතන කට්ටලය පොදුවේ භාවිතා කරයි.
- HTTP/2 ක්ෂේත්‍ර සත්‍යාපනය සහ ව්‍යාජ හැඩ්සර් ස්කෑනිං පාරිභෝගිකයාටත් සේවාදායකයටත් එකවර සේවය කරයි.
- පූරණයක් නොමැති base64url කේතන/විකේතනය සහ `Method`/`StatusCode` වචනාවලි ද මෙම crate එකම ඒකාබද්ධව සපයයි.
- `hio_buf` මත පමණක් රඳා පවතින අතර, කිසිදු ප්‍රොටෝකෝල ස්ටැක් හෝ සිදුවීම් රේඛාවක් ඇතුළත් නොකරයි.
- Cookie අගයන්ගේ ව්‍යාකරණය, ආයු කාලයේ උපරිම සීමාව සහ දෝෂ පණිවිඩ මෙම crate එකම ඒකාබද්ධව සපයන අතර, RPC හරය සහ උපාංග cookie ස්තරය විසින් ඒවා නැවත භාවිතා කළ හැක.

## භාවිතය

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

## අතුරුමුහුණු

- ව්‍යාකරණය: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- පූර්වප්‍රස්තාර පූර්ණ සංඛ්‍යා: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- වචනාවලි (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- ව්‍යාජ හැඩ්සර: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
