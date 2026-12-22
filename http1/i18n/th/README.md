[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![ภาษาจีนตัวย่อ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio การแยกเฟรมระดับไบต์ HTTP/1.1 ที่ใช้ร่วมกันระหว่างไคลเอ็นต์และเซิร์ฟเวอร์。

ทั้งสองทิศทางการวิเคราะห์ใช้ชุดรูปแบบสายเดียวกัน ดังนั้นแกนวิเคราะห์ที่อ่อนไหวต่อความปลอดภัยจึงเก็บไว้เพียงชุดเดียว：การตัดบรรทัดฟิลด์、หน้าต่องอ่านล่วงหน้า、การถอดรหัสการส่ง chunked และการพับฟิลด์ connection/framing。ตาราง token ของ RFC 9110 และการสแกนไบต์ควบคุมมาจาก [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)，ใช้ร่วมกันกับ HTTP/2、HTTP/3。แต่ละชั้นโปรโตคอลเก็บเฉพาะบรรทัดเริ่มต้น、กลยุทธ์ทิศทาง และการแมปข้อผิดพลาดของตัวเอง。

## คุณสมบัติหลัก

- การสแกนไบต์ควบคุมที่ใช้ร่วมกันตรวจสอบแปดไบต์ในครั้งเดียวตามขนาดคำของเครื่อง(token machine word) ตาราง token ถูกสร้างขึ้นในขั้นตอนคอมไพล์。
- ชื่อฟิลด์และค่าฟิลด์เป็นเพียงช่วงไบต์บนหน้าต่างอ่าน การตัดฟิลด์ไม่คัดลอกเนื้อหา。
- หน้าต่างอ่านเลื่อนเฉพาะตำแหน่งที่บริโภคแล้วโดยไม่ย้ายไบต์ หัวเต็มถูกตัดออกเป็นมุมมอง zero-copy ในบล็อกเดียวกันโดยตรง。
- ตัวสแกนหัวแบบ incremental เพียงตัวเดียวถือเคอร์เซอร์บรรทัด、การตัดสิน CRLF และบรรทัดว่าง、การนับฟิลด์ และขีดจำกัดสองอย่าง ไคลเอ็นต์และเซิร์ฟเวอร์ให้เฉพาะบรรทัดเริ่มต้น、กลยุทธ์ทิศทาง และการสร้างข้อผิดพลาดเท่านั้น。
- การพับฟิลด์ของ `Connection`、`Content-Length` และ `Transfer-Encoding` ดำเนินการใน crate นี้เพียงครั้งเดียว ทั้งสองฝั่งเลือกเฉพาะกลยุทธ์สำหรับความยาวซ้ำและ coding ที่ไม่รู้จัก。
- ตัวถอดรหัส chunked เก็บเพียง state machine หน้าต่างอ่าน、การส่ง และ timeout ให้โดย connection。
- ประเภทข้อผิดพลาดเดียวแยกแยะ smuggling、โปรโตคอล、ฟิลด์、เกินขีดจำกัด、EOF、timeout และความล้มเหลวในการส่ง ทั้งสองฝั่งแมปไปเป็นข้อผิดพลาดของตัวเอง。
- พึ่งพาเฉพาะ `hio_buf`、`hio_exec` และ `hio_trait` ไม่ยึดกับ transport หรือ event loop เฉพาะ。

## การใช้งาน

ตัดฟิลด์หนึ่งบรรทัด：

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name และ field.val ทำการ borrow ไบต์อินพุต。
```

อ่านหัวบน transport `AsyncReadRent` ใด ๆ จากนั้นอ่านเนื้อหา chunked：

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// เติมเต็มหน้าต่างอ่านอย่างต่อเนื่องจนครอบคลุมหัวเต็ม จากนั้นตัดหัวออกมา。
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // ส่งไบต์ให้ผู้เรียก แล้ว consume ต่อ。
  body.consume(cnt);
}
```

## อินเทอร์เฟซ

- ไวยากรณ์：`is_tchar`、`is_token`、`field_split`、`trim_ows`、`check_trailer`、`has_bad_ctl`、`has_bad_field_ctl`、`find_byte`、`find_lf`、`find_colon`。
- ช่วง：`Span`、`HeaderSpan`、`HeaderView`、`Field`、`INLINE_SPAN_CNT`。
- การพับเฟรม：`Framing`、`FramingErr`、`ContentLenPolicy`。
- หน้าต่างอ่าน：`Recv`。
- การสแกนหัว：`HeadScan`、`HeadLine`。
- เนื้อหา：`BodyMode`、`BodyReader`、`H1Cfg`、`DEFAULT_MAX_HEAD_LEN`。
- ข้อผิดพลาด：`FrameErr`、`TXT_BARE_LF` และข้อความ `text` ที่ใช้ร่วมกันระหว่างไคลเอ็นต์และเซิร์ฟเวอร์。
