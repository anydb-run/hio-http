# hio_http_base

HTTP/1.1, HTTP/2 आणि HTTP/3 यांसाठी सामायिक बाइट-स्तरीय व्याकरण.

तिन्ही प्रोटोकॉल क्षेत्र-नावे, नियंत्रण बाइट्स आणि Huffman कोडिंगची तालिका व स्कॅनर सामायिक करतात; इथे केंद्रित करून प्रत्येक प्रोटोकॉल स्तर स्वतंत्रपणे लिहिल्यानंतर हळूहळू वेगळे होण्याची शक्यता टाळली जाते.

क्षेत्र-मूल्यांच्या सुरुवाती-शेवटीच्या रिक्त अवकाशात (OWS) प्रोटोकॉलमधील फरक आहे: HTTP/2 आणि HTTP/3 RFC 9113 §8.2.1, RFC 9114 §4.1.2 नुसार ते नाकारतात, तर HTTP/1.1 मधील क्षेत्र-रांगांना ते अनुमत असून छोट्या केले जातात.

## मुख्य वैशिष्ट्ये

- RFC 9110 मधील token तालिका संकलन-वेळी तयार केली जाते; नियंत्रण बाइट्स स्कॅनिंग रनटाइमवर सर्वात रुंद SIMD पातळी निवडते, आणि क्षेत्र-मूल्यांची UTF-8 तपासणी त्यासोबत एकाच संचारात एकत्रित केली जाते.
- RFC 7541 Appendix B मधील Huffman तालिका, एन्कोडर आणि मर्यादित डिकोडर — प्रत्येकाची केवळ एकच प्रत आहे.
- RFC 7541 §5.1 आणि RFC 9204 §4.1 मधील उपसर्ग-पूर्णांकांसाठी एकाच एन्कोडिंग-डिकोडिंग वापरली जाते.
- HTTP/2 क्षेत्र-तपासणी आणि छद्म-हेडर स्कॅनिंग क्लायंट व सर्व्हर — दोन्हींना एकत्रितपणे सेवा देतात.
- पॅडिंगविना base64url एन्कोडिंग-डिकोडिंग आणि `Method`/`StatusCode` शब्दावलीही या crate द्वारे एकत्रितपणे उपलब्ध करून दिली जाते.
- केवळ `hio_buf` वर अवलंबून असून कोणताही प्रोटोकॉल स्टॅक किंवा इव्हेंट लूप समाविष्ट केलेला नाही.
- Cookie मूल्यांचे व्याकरण, आयुष्याची कमाल मर्यादा आणि त्रुटी-संदेश या crate द्वारे एकत्रितपणे उपलब्ध करून दिले जातात, जे RPC कर्नेल आणि डिव्हाइस cookie स्तर यांनी पुनर्वापर करता येते.

## वापर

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

## इंटरफेस

- व्याकरण: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- उपसर्ग-पूर्णांक: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- शब्दावली (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- छद्म-हेडर: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
