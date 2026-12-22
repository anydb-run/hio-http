# hio_http_base

ไวยากรณ์ระดับไบต์ที่ใช้ร่วมกันระหว่าง HTTP/1.1, HTTP/2 และ HTTP/3

โปรโตคอลทั้งสามชุดใช้ชื่อฟิลด์ ไบต์ควบคุม รวมถึงตารางและตัวสแกนสำหรับการเข้ารหัส Huffman ร่วมกัน โดยรวบรวมไว้ที่นี่ เพื่อหลีกเลี่ยงไม่ให้แต่ละชั้นโปรโตคอลต้องเขียนแยกแล้วค่อยๆ แยกตัวออกจากกันในภายหลัง

ช่องว่าง (OWS) ที่ต้นและท้ายของค่าฟิลด์คือจุดที่โปรโตคอลแตกต่างกัน: HTTP/2 และ HTTP/3 จะปฏิเสธตาม RFC 9113 §8.2.1 และ RFC 9114 §4.1.2 ส่วน HTTP/1.1 อนุญาตและจะตัดช่องว่างออก

## คุณสมบัติหลัก

- ตาราง token ของ RFC 9110 จะถูกสร้างขึ้นในขั้นตอนคอมไพล์ การสแกนไบต์ควบคุมจะเลือกระดับ SIMD ที่กว้างที่สุดในขณะรันไทม์ ส่วนการตรวจสอบ UTF-8 ของค่าฟิลด์จะถูกรวมเข้ากับการวนซ้ำเพียงครั้งเดียวกัน
- ตาราง Huffman ตัวเข้ารหัส และตัวถอดรหัสแบบมีขีดจำกัดตาม RFC 7541 Appendix B จะมีเพียงชุดเดียวเท่านั้น
- จำนวนเต็มแบบมีคำนำหน้าตาม RFC 7541 §5.1 และ RFC 9204 §4.1 จะใช้ตัวเข้ารหัสและถอดรหัสชุดเดียวกัน
- การตรวจสอบฟิลด์ของ HTTP/2 และการสแกน pseudo-header จะให้บริการทั้งฝั่งไคลเอนต์และเซิร์ฟเวอร์พร้อมกัน
- ตัวเข้ารหัสและถอดรหัส base64url แบบไม่มีการเติมข้อมูล รวมถึงคลังคำศัพท์ `Method`/`StatusCode` ก็ถูกจัดเตรียมไว้อย่างเป็นเอกภาพโดย crate นี้เช่นกัน
- พึ่งพาเพียง `hio_buf` เท่านั้น โดยไม่นำโปรโตคอลสแต็กหรือ event loop ใดๆ เข้ามาเกี่ยวข้อง
- ไวยากรณ์ของค่า Cookie ขีดจำกัดอายุขัย และข้อความแสดงข้อผิดพลาดจะถูกจัดเตรียมไว้อย่างเป็นเอกภาพโดย crate นี้ เพื่อให้แกนกลาง RPC และชั้น cookie ของอุปกรณ์สามารถนำกลับมาใช้ใหม่ได้

## การใช้งาน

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

## อินเทอร์

- ไวยากรณ์：`is_tchar`、`is_token`、`has_bad_ctl`、`has_bad_field_ctl`、`validate_field_value`、`FieldValErr`、`trim_ows`、`is_hop_field`、`H2FieldErr`、`h2_field_err`、`h2_field_str_err`、`h2_response_name_ok`、`h2_response_field_ok`、`h2_trailer_field_ok`、`is_host_byte`、`valid_authority`、`valid_path`、`parse_decimal_u64`、`scheme_prefix_len`、`DEFAULT_MAX_FIELD_CNT`、`is_forbidden_trailer`、`te_trailers`、`h2_request_field_ok`、`parse_status_code`。
- Huffman：`huffman_len`、`huffman_encode`、`huffman_encode_into`、`huffman_decode`、`HuffmanError`。
- จำนวนเต็มแบบคำนำหน้า：`ByteSink`、`encode`、`decode`、`PrefixIntErr`。
- Base64url（`b64`）：`encoded_len`、`encode`、`decode`、`decode_exact`。
- คำศัพท์（`vocab`）：`Method`（`from_bytes`、`as_str`、`is_head`、`is_idempotent`）、`StatusCode`（`from_u16`、`as_u16`、`is_success`、`is_bodyless`、`reason`）。
- ส่วนหัวเสมือน：`Pseudo`、`FieldErr`、`scan_pseudo`、`PseudoReqErr`、`validate_request_pseudo`。
- คุกกี้（`cookie`）：`MAX_AGE_SEC`、`ERR_NAME`、`ERR_VALUE`、`value_ok`。
