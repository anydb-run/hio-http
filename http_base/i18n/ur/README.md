# hio_http_base

HTTP/1.1، HTTP/2 اور HTTP/3 کے مشترک بَیٹ-درجے کی گرامر۔

تینوں پروٹوکول فیلڈ کے نام، کنٹرول بَیٹس اور Huffman انکوڈنگ کے ٹیبلز اور اسکینرز ایک جگہ شیئر کرتے ہیں، تاکہ ہر پروٹوکول لیئر الگ لکھ کر رفتہ رفتہ منسلک نہ ہو جائے۔

فیلڈ ویلیوز کے آغاز اور انجام میں خلا (OWS) پروٹوکولوں کے درمیان فرق کی جگہ ہے: HTTP/2 اور HTTP/3، RFC 9113 §8.2.1 اور RFC 9114 §4.1.2 کے مطابق اسے مسترد کرتے ہیں، جبکہ HTTP/1.1 کی فیلڈ لائنز اسے اجازت دیتی ہیں اور کاٹ کر درست کر دیتی ہیں۔

## بنیادی خصوصیات

- RFC 9110 کے ٹوکن ٹیبلز کمپائل ٹائم پر تیار کیے جاتے ہیں، کنٹرول بَیٹس کا اسکیننگ رن ٹائم پر سب سے وسیع SIMD لیول منتخب کرتا ہے، اور فیلڈ ویلیوز کی UTF-8 تصدیق اسی ایک ٹریورس میں ضم کر دی جاتی ہے۔
- RFC 7541 ضمیمہ B کے Huffman ٹیبلز، انکوڈر اور محدود صلاحیت والے ڈیکوڈر کا صرف ایک ہی نسخہ ہے۔
- RFC 7541 §5.1 اور RFC 9204 §4.1 کے پریفکس اعداد کے لیے انکوڈنگ/ڈیکوڈنگ ایک ہی نسخہ شیئر کیا جاتا ہے۔
- HTTP/2 کی فیلڈ تصدیق اور پسیوڈو ہیڈرز کی اسکیننگ ایک ساتھ کلائنٹ اور سرور دونوں کی خدمت کرتی ہے۔
- بغیر پَیڈنگ والے base64url کی انکوڈنگ/ڈیکوڈنگ اور `Method`/`StatusCode` لغتیں بھی اسی کریٹ کی جانب سے یکجا فراہم کی جاتی ہیں۔
- صرف `hio_buf` پر انحصار کرتا ہے، کسی بھی پروٹوکول اسٹیک یا ایونٹ لوپ کو شامل نہیں کرتا۔
- کوکی ویلیوز کی گرامر، عمر کی حد اور خطاؤں کے پیغامات اسی کریٹ کی جانب سے یکجا فراہم کیے جاتے ہیں، تاکہ RPC کرنل اور ڈیوائس کوکی لیئر دونوں انہیں دوبارہ استعمال کر سکیں۔

## استعمال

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

## انٹرفیس

- گرامر: `is_tchar`، `is_token`، `has_bad_ctl`، `has_bad_field_ctl`، `validate_field_value`، `FieldValErr`، `trim_ows`، `is_hop_field`، `H2FieldErr`، `h2_field_err`، `h2_field_str_err`، `h2_response_name_ok`، `h2_response_field_ok`، `h2_trailer_field_ok`، `is_host_byte`، `valid_authority`، `valid_path`، `parse_decimal_u64`، `scheme_prefix_len`، `DEFAULT_MAX_FIELD_CNT`، `is_forbidden_trailer`، `te_trailers`، `h2_request_field_ok`، `parse_status_code`۔
- Huffman: `huffman_len`، `huffman_encode`، `huffman_encode_into`، `huffman_decode`، `HuffmanError`۔
- پریفکس اعداد: `ByteSink`، `encode`، `decode`، `PrefixIntErr`۔
- Base64url (`b64`): `encoded_len`، `encode`، `decode`، `decode_exact`۔
- لغت (`vocab`): `Method` (`from_bytes`، `as_str`، `is_head`، `is_idempotent`)، `StatusCode` (`from_u16`، `as_u16`، `is_success`، `is_bodyless`، `reason`)۔
- پسیوڈو ہیڈرز: `Pseudo`، `FieldErr`، `scan_pseudo`، `PseudoReqErr`، `validate_request_pseudo`۔
- کوکی (`cookie`): `MAX_AGE_SEC`، `ERR_NAME`، `ERR_VALUE`، `value_ok`۔
