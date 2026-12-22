# hio_http_base

HTTP/1.1, HTTP/2 আৰু HTTP/3-এ উমৈহতীয়াকৈ ব্যৱহাৰ কৰা বাইট-স্তৰৰ ব্যাকৰণ।

তিনিওটা প্ৰট’কলে ক্ষেত্ৰৰ নাম, নিয়ন্ত্ৰণ বাইট আৰু Huffman এনক’ডিঙৰ তালিকা আৰু স্কেনাৰ একেটাই উমৈহতীয়াকৈ ব্যৱহাৰ কৰে; এইবোৰ ইয়াত কেন্দ্ৰীভূত কৰি প্ৰতিটো প্ৰট’কল স্তৰে পৃথককৈ নিজা সংস্কৰণ লিখি ক্ৰমে সৃষ্টি হোৱা বিচ্ছেদ ৰোধ কৰা হয়।

ক্ষেত্ৰ-মানৰ আৰম্ভণি আৰু শেষৰ ৰিক্তাংশ (OWS) হৈছে প্ৰট’কলসমূহৰ পাৰ্থক্যৰ স্থান: HTTP/2 আৰু HTTP/3-এ RFC 9113 §8.2.1, RFC 9114 §4.1.2 অনুসৰি ইয়াক নাকচ কৰে, HTTP/1.1-ৰ ক্ষেত্ৰ-শাৰীত ইয়াক অনুমোদন কৰি কাটি সংক্ষিপ্ত কৰা হয়।

## মূল বৈশিষ্ট্যসমূহ

- RFC 9110-ৰ token তালিকা কম্পাইল-সময়ত সৃষ্টি কৰা হয়; নিয়ন্ত্ৰণ বাইট স্কেনিং চলোৱা-সময়ত আটাইতকৈ বহল SIMD স্তৰ বাছনি কৰা হয়, আৰু ক্ষেত্ৰ-মানৰ UTF-8 যাচাইক ইয়াৰ সৈতে একত্ৰিত কৰি একেটা পৰিভ্ৰমণতে সম্পন্ন কৰা হয়।
- RFC 7541 Appendix B-ৰ Huffman তালিকা, এনক’ডাৰ আৰু সীমাবদ্ধ-মানৰ ডিক’ডাৰ—প্ৰতিটোৰ কেৱল এটাকৈ সংস্কৰণ আছে।
- RFC 7541 §5.1 আৰু RFC 9204 §4.1-ৰ উপসৰ্গ-পূৰ্ণসংখ্যাবোৰে এটা উমৈহতীয়া এনক’ডিং-ডিক’ডিং সংস্কৰণ ব্যৱহাৰ কৰে।
- HTTP/2-ৰ ক্ষেত্ৰ যাচাই আৰু ছদ্ম-শিৰোনাম স্কেনিংয়ে একে সময়তে ক্লায়েণ্ট আৰু ছাৰ্ভাৰ—দুয়োটাকে সেৱা আগবঢ়ায়।
- পেডিংবিহীন base64url এনক’ডিং-ডিক’ডিং আৰু `Method`/`StatusCode` শব্দাৱলীও এই crate-এ এককভাৱে প্ৰদান কৰে।
- কেৱল `hio_buf`-ৰ ওপৰত নিৰ্ভৰ কৰে; কোনো প্ৰট’কল ষ্টেক বা ইভেণ্ট লুপ অন্তৰ্ভুক্ত নকৰে।
- Cookie-ৰ মানৰ ব্যাকৰণ, আয়ুসৰ সৰ্বাধিক সীমা আৰু ত্ৰুটিৰ বাৰ্তাসমূহ এই crate-এ এককভাৱে প্ৰদান কৰে, যিবোৰ RPC কাৰ্নেল আৰু ডিভাইচ cookie স্তৰে পুনৰ ব্যৱহাৰ কৰিব পাৰে।

## ব্যৱহাৰ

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

## ইণ্টাৰফেচ

- ব্যাকৰণ: `is_tchar`、`is_token`、`has_bad_ctl`、`has_bad_field_ctl`、`validate_field_value`、`FieldValErr`、`trim_ows`、`is_hop_field`、`H2FieldErr`、`h2_field_err`、`h2_field_str_err`、`h2_response_name_ok`、`h2_response_field_ok`、`h2_trailer_field_ok`、`is_host_byte`、`valid_authority`、`valid_path`、`parse_decimal_u64`、`scheme_prefix_len`、`DEFAULT_MAX_FIELD_CNT`、`is_forbidden_trailer`、`te_trailers`、`h2_request_field_ok`、`parse_status_code`।
- Huffman: `huffman_len`、`huffman_encode`、`huffman_encode_into`、`huffman_decode`、`HuffmanError`।
- উপসৰ্গ-পূৰ্ণসংখ্যা: `ByteSink`、`encode`、`decode`、`PrefixIntErr`।
- Base64url（`b64`）: `encoded_len`、`encode`、`decode`、`decode_exact`।
- শব্দাৱলী（`vocab`）: `Method`（`from_bytes`、`as_str`、`is_head`、`is_idempotent`）、`StatusCode`（`from_u16`、`as_u16`、`is_success`、`is_bodyless`、`reason`）。
- ছদ্ম-শিৰোনাম: `Pseudo`、`FieldErr`、`scan_pseudo`、`PseudoReqErr`、`validate_request_pseudo`।
- Cookie（`cookie`）: `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`।
