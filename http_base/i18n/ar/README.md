# hio_http_base

القواعد النحوية على مستوى البايت المشتركة بين HTTP/1.1 وHTTP/2 وHTTP/3.

تتشارك مجموعات البروتوكولات الثلاث أسماء الحقول وبايتات التحكم وجدول ترميز Huffman والماسح، وهي مركزة هنا لتجنّب أن تكتب كل طبقة بروتوكول نسختها الخاصة ثم تتباعد تدريجيًا.

المسافات البيضاء (OWS) في بداية ونهاية قيمة الحقل هي موضع الاختلاف بين البروتوكولات: يرفضها HTTP/2 وHTTP/3 وفقًا لـ RFC 9113 §8.2.1 وRFC 9114 §4.1.2، بينما تسمح بها أسطر الحقول في HTTP/1.1 وتقصّها.

## الميزات الأساسية

- يُنشأ جدول الرموز (token) الخاص بـ RFC 9110 أثناء وقت التجميع، ويختار فحص بايتات التحكم أثناء التشغيل أوسع مستوى SIMD متاح، كما يندمج التحقق من UTF-8 لقيم الحقول معه في جولة مرور واحدة.
- توجد نسخة واحدة فقط من جدول Huffman ومُشفِّره وفك التشفير ذي الحد الأقصى الوارد في RFC 7541 Appendix B.
- تتشارك الأعداد الصحيحة ذات البادئة الواردة في RFC 7541 §5.1 وRFC 9204 §4.1 نفس وحدة الترميز وفك الترميز.
- يخدم التحقق من حقول HTTP/2 وفحص الرؤوس الوهمية كلا من العميل والخادم في الوقت نفسه.
- توفّر هذه الحزمة (crate) أيضًا ترميز وفك ترميز base64url بدون حشو، إلى جانب مسرد `Method`/`StatusCode`.
- تعتمد فقط على `hio_buf`، ولا تُدخل أي مكدس بروتوكولات أو حلقة أحداث.
- توفّر هذه الحزمة بشكل موحد قواعد قيمة الكوكيز وحدود صلاحيتها ونصوص الأخطاء، لإعادة استخدامها في نواة RPC وطبقة كوكيز الأجهزة.

## الاستخدام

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

## الواجهات

- القواعد النحوية: `is_tchar`، `is_token`، `has_bad_ctl`، `has_bad_field_ctl`، `validate_field_value`، `FieldValErr`، `trim_ows`، `is_hop_field`، `H2FieldErr`، `h2_field_err`، `h2_field_str_err`، `h2_response_name_ok`، `h2_response_field_ok`، `h2_trailer_field_ok`، `is_host_byte`، `valid_authority`، `valid_path`، `parse_decimal_u64`، `scheme_prefix_len`، `DEFAULT_MAX_FIELD_CNT`، `is_forbidden_trailer`، `te_trailers`، `h2_request_field_ok`، `parse_status_code`.
- Huffman: `huffman_len`، `huffman_encode`، `huffman_encode_into`، `huffman_decode`، `HuffmanError`.
- الأعداد الصحيحة ذات البادئة: `ByteSink`، `encode`، `decode`، `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`، `encode`، `decode`، `decode_exact`.
- المسرد (`vocab`): `Method` (`from_bytes`، `as_str`، `is_head`، `is_idempotent`)، `StatusCode` (`from_u16`، `as_u16`، `is_success`، `is_bodyless`، `reason`).
- الرؤوس الوهمية: `Pseudo`، `FieldErr`، `scan_pseudo`، `PseudoReqErr`، `validate_request_pseudo`.
- الكوكيز (`cookie`): `MAX_AGE_SEC`، `ERR_NAME`، `ERR_VALUE`، `value_ok`.
