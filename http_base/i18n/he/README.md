# hio_http_base

הדקדוק ברמת הבתים המשותף ל-HTTP/1.1, HTTP/2 ו-HTTP/3.

שלוש מערכות פרוטוקול משתפות שמות שדות, בתרי בקרה, טבלאות קידוד Huffman וסורקים — כל אלה מרוכזים כאן, כדי למנוע מכל שכבת פרוטוקול לכתוב גרסה משלה ולהתפצל בהדרגה.

רווחי קצה (OWS) בתחילת ובסוף ערך השדה הם נקודת ההבדל בין הפרוטוקולים: HTTP/2 ו-HTTP/3 דוחים אותם בהתאם ל-RFC 9113 §8.2.1 ול-RFC 9114 §4.1.2, בעוד ששורות השדות ב-HTTP/1.1 מאפשרות אותם וגוזמות אותם.

## מאפיינים מרכזיים

- טבלת ה-tokens של RFC 9110 מיוצרת בזמן הקומפילציה, סריקת בתרי הבקרה בוחרת בזמן הרצה ברמת SIMD הרחבה ביותר, והאימות UTF-8 של ערכי השדות משולב באותו מעבר יחיד.
- טבלת Huffman, המקודד והמפענח בעל הגבול העליון מ-RFC 7541 Appendix B — לכל אחד מהם קיימת גרסה אחת בלבד.
- המספרים בעלי הקידומת ב-RFC 7541 §5.1 וב-RFC 9204 §4.1 משתפים גרסה אחת של קידוד ופענוח.
- אימות השדות של HTTP/2
- הקידוד והפענוח של base64url ללא מילוי, וכן מילון המונחים `Method`/`StatusCode`, מסופקים גם הם באופן אחיד על ידי crate זה.
- תלוי ב-`hio_buf` בלבד; אינו מביא אגד פרוטוקולים או מעגל אירועים כלשהו.
- תחביר ערכי Cookie, הגבלת זמן חיים והודעות השגיאה – כולם מסופקים באופן אחיד על ידי crate זה, לשם שימוש חוזר בליבת ה-RPC ובשכבת ה-cookie של המכשיר.

## שימוש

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

## ממשק

- תחביר: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- שלמים עם קידומת: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- מונחים (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- כותרות מזויפות: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
