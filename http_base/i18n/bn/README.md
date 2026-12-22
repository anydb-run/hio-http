# hio_http_base

HTTP/1.1, HTTP/2 এবং HTTP/3-এর যৌথ বাইট-স্তরের ব্যাকরণ।

তিনটি প্রোটোকলই ফিল্ডের নাম, নিয়ন্ত্রণ বাইট এবং Huffman কোডিং-এর টেবিল ও স্ক্যানার একইভাবে ব্যবহার করে; এগুলো এখানেই কেন্দ্রীভূত রাখা হয়েছে, যাতে প্রতিটি প্রোটোকল স্তরে আলাদাভাবে লিখে ক্রমশ বিচ্ছেদ না ঘটে।

ফিল্ডের মানের শুরু ও শেষের খালি স্থান (OWS) হলো প্রোটোকলগুলোর পার্থক্যের জায়গা: HTTP/2 ও HTTP/3, RFC 9113 §8.2.1 এবং RFC 9114 §4.1.2 অনুসারে এগুলো প্রত্যাখ্যান করে; আর HTTP/1.1-এর ফিল্ড লাইনে এগুলো অনুমোদিত থাকে এবং কেটে সংক্ষিপ্ত করা হয়।

## মূল বৈশিষ্ট্য

- RFC 9110-এর token টেবিল কম্পাইল সময়ে তৈরি হয়; নিয়ন্ত্রণ বাইট স্ক্যানিং রানটাইমে সর্বাধিক প্রশস্ত SIMD স্তর নির্বাচন করে, আর ফিল্ডের মানের UTF-8 যাচাইকে একই ট্র্যাভার্সে এর সঙ্গে একীভূত করা হয়।
- RFC 7541 Appendix B-এর Huffman টেবিল, এনকোডার এবং সীমাবদ্ধ ডিকোডার—প্রতিটির মাত্র একটি কপি রয়েছে।
- RFC 7541 §5.1 এবং RFC 9204 §4.1-এর প্রিফিক্স পূর্ণসংখ্যাগুলো একই এনকোডিং-ডিকোডিং ব্যবস্থা ব্যবহার করে।
- HTTP/2 ফিল্ডের যাচাই এবং পিউডো-হেডার স্ক্যানিং একই সঙ্গে ক্লায়েন্ট ও সার্ভারকে পরিষেবা দেয়।
- প্যাডিংবিহীন base64url এনকোডিং-ডিকোডিং এবং `Method`/`StatusCode` শব্দভাণ্ডারও এই crate থেকেই সমন্বিতভাবে সরবরাহ করা হয়।
- এটি কেবল `hio_buf`-এর ওপর নির্ভরশীল; কোনো প্রোটোকল স্ট্যাক বা ইভেন্ট লুপ অন্তর্ভুক্ত করে না।
- Cookie-এর মানের ব্যাকরণ, সামর্থ্যের সীমা এবং ত্রুটির বিবরণ এই crate থেকেই সমন্বিতভাবে সরবরাহ করা হয়, যাতে RPC কর্নেল ও ডিভাইস cookie স্তরে পুনর্ব্যবহার করা যায়।

## ব্যবহার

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

## ইন্টারফেস

- ব্যাকরণ: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`।
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`।
- প্রিফিক্স পূর্ণসংখ্যা: `ByteSink`, `encode`, `decode`, `PrefixIntErr`।
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`।
- শব্দভাণ্ডার (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`)।
- পিউডো-হেডার: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`।
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`।
