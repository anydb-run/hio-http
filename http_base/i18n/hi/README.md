# hio_http_base

HTTP/1.1, HTTP/2 और HTTP/3 में साझा बाइट-स्तरीय व्याकरण।

तीन प्रोटोकॉल फ़ील्ड नाम, नियंत्रण बाइट्स और Huffman एन्कोडिंग की तालिकाएँ व स्कैनर साझा करते हैं; इन्हें यहाँ केंद्रित रखा गया है ताकि प्रत्येक प्रोटोकॉल परत अलग-अलग संस्करण लिखकर धीरे-धीरे विभाजित न हो जाए।

फ़ील्ड मानों के आरंभ और अंत में खाली स्थान (OWS) प्रोटोकॉल में भिन्नता का स्रोत हैं: HTTP/2 और HTTP/3, RFC 9113 §8.2.1 व RFC 9114 §4.1.2 के अनुसार इनका अस्वीकार करते हैं, जबकि HTTP/1.1 की फ़ील्ड पंक्तियाँ इनकी अनुमति देती हैं और काटकर समायोजित करती हैं।

## मुख्य विशेषताएँ

- RFC 9110 की token तालिका कंपाइल समय पर उत्पन्न होती है, नियंत्रण बाइट्स स्कैनिंग रनटाइम पर सबसे चौड़े SIMD स्तर का चयन करती है, और फ़ील्ड मानों की UTF-8 सत्यापन इसे उसी एक ट्रैवर्सल में एकीकृत कर दी जाती है।
- RFC 7541 Appendix B की Huffman तालिका, एन्कोडर और सीमित डिकोडर — प्रत्येक का केवल एक संस्करण है।
- RFC 7541 §5.1 व RFC 9204 §4.1 के उपसर्ग-पूर्णांक के एन्कोडिंग/डिकोडिंग का एक ही सेट साझा किया जाता है।
- HTTP/2 फ़ील्ड सत्यापन और प्सूडो-हेडर स्कैनिंग क्लाइंट व सर्वर दोनों की सेवा करते हैं।
- बिना पैडिंग वाले base64url एन्कोडिंग/डिकोडिंग और `Method`/`StatusCode` शब्दावली भी इसी crate द्वारा एकीकृत रूप से प्रदान की जाती हैं।
- केवल `hio_buf` पर निर्भर करता है, किसी भी प्रोटोकॉल स्टैक या इवेंट लूप को शामिल नहीं करता।
- कुकी मान का व्याकरण, जीवनकाल की सीमा और त्रुटि संदेश इसी crate द्वारा एकीकृत रूप से प्रदान किए जाते हैं, ताकि RPC कर्नेल और डिवाइस cookie परत पुनः उपयोग कर सकें।

## उपयोग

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

## इंटरफ़ेस

- व्याकरण: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`।
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`।
- उपसर्ग-पूर्णांक: `ByteSink`, `encode`, `decode`, `PrefixIntErr`।
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`।
- शब्दावली (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`)।
- प्सूडो-हेडर: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`।
- कुकी (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`।
