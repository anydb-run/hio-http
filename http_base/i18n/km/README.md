# hio_http_base

វេយ្យាករណ៍កម្រិតបៃដែល HTTP/1.1, HTTP/2 និង HTTP/3 ប្រើរួមគ្នា។

ពិធីការទាំងបីប្រើរួមគ្នានូវឈ្មោះវាល បៃតូបញ្ជា និងតារាងកូដ Huffman ព្រមទាំងឧបករណ៍ស្កេន ដែលប្រមូលផ្តុំនៅទីនេះ ដើម្បីជៀសវាងការសរសេរដោយឡែកនៅស្រទាប់ពិធីការនីមួយៗ រួចបែកខ្លួនគ្នាជាបន្តបន្ទាប់។

ចន្លោះទំនេរនៅដើមនិងចុងតម្លៃវាល (OWS) គឺជាចំណុចខុសគ្នារវាងពិធីការ៖ HTTP/2 និង HTTP/3 បដិសេធមតាម RFC 9113 §8.2.1 និង RFC 9114 §4.1.2 ខណៈដែលខ្សែវាលរបស់ HTTP/1.1 អនុញ្ញាត និងកាត់ចោល។

## លក្ខណៈសំខាន់ៗ

- តារាង token របស់ RFC 9110 ត្រូវបានបង្កើតនៅពេលកុំព្យូទ័រ ការស្កេនបៃតូបញ្ជាជ្រើសរើសកម្រិត SIMD ទូលំទូលាយបំផុតនៅពេលដំណើរការ ហើយការផ្ទៀងផ្ទាត់ UTF-8 នៃតម្លៃវាលត្រូវបានរួមបញ្ចូលជាមួយវាក្នុងការឆ្លងកាត់តែមួយ។
- តារាង Huffman ឧបករណ៍បញ្ចូលកូដ និងឧបករណ៍បកកូដដែលមានដែនកំណត់តាម RFC 7541 Appendix B មានតែមួយចំណែកប៉ុណ្ណោះ។
- ចំនួនគត់មានប្រូហ្វិកតាម RFC 7541 §5.1 និង RFC 9204 §4.1 ប្រើរួមគ្នានូវឧបករណ៍បញ្ចូលនិងបកកូដតែមួយ។
- ការផ្ទៀងផ្ទាត់វាល HTTP/2 និងការស្កេន pseudo-header បម្រើទាំងភាគីក្រាហ្វ និងភាគីម៉ាស៊ីនមេក្នុងពេលដំណាលគ្នា។
- ឧបករណ៍បញ្ចូលនិងបកកូដ base64url ដែលគ្មានប៉ូល ព្រមទាំងវចនាធម៌ `Method`/`StatusCode` ក៏ត្រូវបានផ្តល់ជូនដោយ crate នេះដោយឯករាជ្យដែរ។
- វាពឹងផ្អែកតែលើ `hio_buf` ប៉ុណ្ណោះ ដោយមិននាំចូលស្តេកពិធីការ ឬវដ្តព្រឹត្តិការណ៍ណាមួយឡើយ។
- វេយ្យាករណ៍តម្លៃ Cookie ដែនកំណត់អាយុកាល និងសារកំហុសត្រូវបានផ្តល់ជូនដោយ crate នេះដោយឯករាជ្យ ដើម្បីឱ្យស្នូល RPC និងស្រទាប់ cookie របស់ឧបករណ៍អាចប្រើរួមគ្នាបាន។

## ការប្រើប្រាស់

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

## ចំណុចប្រទាក់

- វេយ្យាករណ៍៖ `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`។
- Huffman៖ `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`។
- ចំនួនគត់មានប្រូហ្វិក៖ `ByteSink`, `encode`, `decode`, `PrefixIntErr`។
- Base64url (`b64`)៖ `encoded_len`, `encode`, `decode`, `decode_exact`។
- វចនាធម៌ (`vocab`)៖ `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`)។
- Pseudo-header៖ `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`។
- Cookie (`cookie`)៖ `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`។
