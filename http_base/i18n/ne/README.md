# hio_http_base

HTTP/1.1, HTTP/2 र HTTP/3 मा साझा गरिने बाइट-स्तरीय व्याकरण।

तीनवटै प्रोटोकलले क्षेत्र-नाम, नियन्त्रण बाइट तथा Huffman कोडिङका तालिका र स्क्यानर साझा गर्छन्; यी सबै यहाँ केन्द्रित गरिएका छन्, ताकि प्रत्येक प्रोटोकल तहले छुट्टाछुट्टै कार्यान्वयन लेख्दै जाँदा बिस्तारै फरक नबनोस्।

क्षेत्र-मानका सुरु र अन्त्यमा रहेका खाली स्थान (OWS) प्रोटोकलहरूबीचको भिन्नताको स्रोत हुन्: HTTP/2 र HTTP/3 ले RFC 9113 §8.2.1 र RFC 9114 §4.1.2 अनुसार तिनलाई अस्वीकार गर्छन्, जबकि HTTP/1.1 का क्षेत्र-पङ्क्तिहरूमा तिनलाई अनुमति दिई काटेर सफा गरिन्छ।

## मुख्य विशेषताहरू

- RFC 9110 को token तालिका कम्पाइल समयमा उत्पन्न गरिन्छ, नियन्त्रण बाइट स्क्यानिङले रनटाइममा सबैभन्दा फराकिलो SIMD स्तर छान्छ, र क्षेत्र-मानको UTF-8 सत्यापनलाई उसै एकै पटकको ट्राभलमा एकीकृत गरिन्छ।
- RFC 7541 को Appendix B मा उल्लिखित Huffman तालिका, इन्कोडर र सीमित डिकोडर प्रत्येकको केवल एउटा नक्कल हुन्छ।
- RFC 7541 §5.1 र RFC 9204 §4.1 का उपसर्ग-पूर्णाङ्कहरूले एउटै इन्कोडिङ/डिकोडिङ कार्यान्वयन साझा गर्छन्।
- HTTP/2 को क्षेत्र-सत्यापन र पसेउडो-हेडर स्क्यानिङले क्लाइन्ट तथा सर्भर दुवैलाई एकैसाथ सेवा दिन्छन्।
- प्याडिङरहित base64url इन्कोडिङ/डिकोडिङ र `Method`/`StatusCode` शब्दावली पनि यही crate ले एकीकृत रूपमा उपलब्ध गराउँछ।
- यो केवल `hio_buf` मा निर्भर हुन्छ र कुनै पनि प्रोटोकल स्ट्याक वा इभेन्ट लूप समावेश गर्दैन।
- Cookie मानको व्याकरण, आयु-सीमा र त्रुटि-सन्देशहरू यही crate ले एकीकृत रूपमा उपलब्ध गराउँछ, जसलाई RPC कर्नेल र डिभाइस cookie तहले पुनःप्रयोग गर्न सक्छन्।

## प्रयोग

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

## इन्टरफेसहरू

- व्याकरण: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`।
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`।
- उपसर्ग-पूर्णाङ्क: `ByteSink`, `encode`, `decode`, `PrefixIntErr`।
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`।
- शब्दावली (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`)।
- पसेउडो-हेडर: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`।
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`।
