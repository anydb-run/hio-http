# hio_h3

HTTP/3 และ QPACK ที่สร้างบนชั้นการส่งข้อมูล [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md)

crate นี้สร้างฟรม การควบคุมโฟลว์ และโฟลว์คำขอแบบสองทิศทางตาม RFC 9114 รวมถึงตารางคงที่และตารางไดนามิกแบบมีขีดจำกัดที่คำขอทั้งหมดในคอนเนคชันเดียวกันใช้ร่วมกันตาม RFC 9204 QPACK แต่ละคอนเนคชันใช้เพียง QUIC connection เดียว โฟลว์ทั้งหมดยังคงอยู่บนคอร์ที่สังกัด และในเส้นทางของคำขอไม่มี `Arc` ล็อก `dyn` object หรือ boxed future

## การประเมินประสิทธิภาพ

เปรียบเทียบแบบ end-to-end โดยใช้เซิร์ฟเวอร์แบบ dual-stack จาก [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) รันบนเครื่องเดียวกัน ค่าตัวเลขในเทอร์มินัลทั้งหมดเป็นค่าที่วัดได้จริง:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## คุณสมบัติหลัก

- สร้างฟรม `DATA` `HEADERS` `CANCEL_PUSH` `SETTINGS` `PUSH_PROMISE` `GOAWAY` และ `MAX_PUSH_ID` ตาม RFC 9114
- ฟรมแรกของ control flow ต้องเป็น `SETTINGS` ปฏิเสธโฟลว์ทางเดียวที่สำคัญที่ซ้ำกัน และปฏิเสธคำขอใหม่ตามหมายเลขโฟลว์ใน `GOAWAY`
- ฝั่งไคลเอนต์จะไม่ประกาศ `MAX_PUSH_ID` หากได้รับ `PUSH_PROMISE` หรือโฟลว์ที่ผลักดัน จะปิดคอนเนคชันด้วย `H3_ID_ERROR` ส่วนเซิร์ฟเวอร์ที่ได้รับ `PUSH_PROMISE` จะปฏิเสธด้วย `H3_FRAME_UNEXPECTED`
- ประเภทฟรมที่ไม่รู้จัก ประเภทฟรม GREASE และค่าการตั้งค่าที่ไม่รู้จักจะถูกละเว้นอย่างปลอดภัย หมายเลขฟรมที่สงวนไว้สำหรับ HTTP/2 จะถูกปฏิเสธด้วย `H3_FRAME_UNEXPECTED`
- QPACK มีตารางคงที่ จำนวนเต็มคำนำหน้า สตริง Huffman ที่ใช้ร่วมกันผ่าน [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) โฟลว์ทางเดียวของตัวเข้ารหัสและตัวถอดรหัส การแทรกตารางไดนามิก การคัดลอก การแทนที่แบบวงกลม การยืนยันส่วน การยกเลิกโฟลว์ และการเพิ่มจำนวนการแทรก ชื่อฟิลด์และค่าฟิลด์ที่ยาวที่ไม่ใช่ Huffman จะอ้างอิงบัฟเฟอร์ของฟรม HEADERS โดยตรง โดยไม่ต้องคัดลอกทีละฟิลด์อีกต่อไป
- เมื่อจำนวนการแทรกที่จำเป็นสำหรับส่วนฟิลด์ยังไม่ถึง จะรอโฟลว์ตัวเข้ารหัสของฝั่งตรงข้าม เมื่อรายการมาถึงจะถอดรหัสทันที และอยู่ภายใต้ขีดจำกัดของจำนวนโฟลว์ที่ถูกบล็อกซึ่งประกาศไว้แล้ว
- ตัวเข้ารหัสจะเพิ่มค่านับการแทรกที่ได้รับตามการยืนยันรับแต่ละเซกเมนต์ และเมื่อค่าดังกล่าวบวกกับหน้าต่างรายการตารางไดนามิกใช้หมดแล้ว จะหยุดการแทรกในตารางไดนามิก ทำให้ Required Insert Count ไม่ถูกฝั่งตรงข้ามตีความว่าเป็นค่าที่หมุนกลับ
- ประเภทคอนเนคชันของเซิร์ฟเวอร์และไคลเอนต์รองรับ request header request body แบบสตรีม trailer response แบบสตรีม และ `GOAWAY`
- เซิร์ฟเวอร์จะแยก parsing request header สำหรับแต่ละโฟลว์คำขอแยกกัน request header ที่ประมวลผลช้าจะไม่บล็อกโฟลว์ที่รับเข้ามาหลังจากนั้น
- เมื่อ request body หรือ response body ที่ยังอ่านไม่เสร็จถูกทิ้ง จะส่ง `STOP_SENDING` ไปยังฝั่งตรงข้ามเพื่อปล่อยโควตาการควบคุมโฟลว์ของโฟลว์และคอนเนคชัน
- `read_timeout` ควบคุมเฉพาะการจับมือของโฟลว์ทางเดียวและการอ่านครั้งเดียวของโฟลว์คำขอหรือ response เท่านั้น control flow และโฟลว์ QPACK ที่สร้างแล้วสามารถเงียบได้เป็นเวลานาน ดังนั้นจึงไม่ใช่ค่าหมดเวลาที่คอนเนคชันไม่มีการเคลื่อนไหว
- `head_timeout` ควบคุมระยะเวลาทั้งหมดของการอ่าน header หนึ่งชุดจนเสร็จ (รวมการรอไบต์แรก) จนถึงถอดรหัสฟิลด์เสร็จ ซึ่งรวมการรอที่ถูกบล็อกของ QPACK ด้วย header ที่ประมวลผลช้าหรือถูกบล็อกจะไม่ครองงานส่วน header ไว้นาน ส่วนการอ่าน body ยังคงอยู่ภายใต้ `read_timeout` เท่านั้น
- ขณะที่รอข้อมูลส่วนถัดไปในการเขียน response จะคอยฟัง `STOP_SENDING` จากฝั่งตรงข้ามไปด้วย เมื่อโฟลว์ถูกยกเลิก จะปลุก producer ทันทีเพื่อให้ออก
- request header จะถูกตรวจสอบตาม RFC 9114: ชื่อ header ต้องเป็นตัวพิมพ์เล็ก ค่าฟิลด์ต้องไม่เริ่มต้นหรือลงท้ายด้วย SP หรือ HTAB pseudo-header ต้องมาก่อนฟิลด์ทั่วไป pseudo-header ต้องไม่ซ้ำกัน ห้ามมี hop-by-hop field และต้องตรวจสอบ `content-length`

## การใช้งาน

ตัวอย่างที่รันได้สมบูรณ์อยู่ที่ `examples/echo.rs`: ซึ่งจะเริ่มต้น QUIC endpoint ที่ลงนามด้วยตัวเอง ประมวลผลคำขอหนึ่งรายการ และพิมพ์ response ออกมา

เซิร์ฟเวอร์หลังจากการจับมือ QUIC เสร็จสิ้น:

```rust
use hio_h3::{H3ConnCfg, H3ServerConn, ResponseHead};

let mut h3 = H3ServerConn::accept(conn, H3ConnCfg::default()).await?;
while let Some(req) = h3.accept_request().await? {
  let (head, mut body, writer) = req.into_part();
  let data = body.read_all(1 << 20).await?;
  writer
    .write_head(ResponseHead::new(200), false)
    .await?;
  writer.write_chunk(&data, true).await?;
}
```

ไคลเอนต์:

```rust
use hio_h3::{H3ClientConn, H3ConnCfg, HeaderField, RequestHead};
use hio_buf::LocalBuf;

let h3 = H3ClientConn::connect(conn, H3ConnCfg::default()).await?;
let resp = h3
  .request(
    RequestHead {
      method: LocalBuf::from_static(b"POST"),
      scheme: Some(LocalBuf::from_static(b"https")),
      authority: Some(LocalBuf::from_static(b"localhost")),
      path: Some(LocalBuf::from_static(b"/echo")),
      field_li: vec![HeaderField::new(b"x-trace".to_vec(), b"demo".to_vec())],
      content_length: None,
    },
    b"hello",
  )
  .await?;
```

การตั้งค่า TLS ของ QUIC ต้องระบุ `hio_h3::ALPN_H3` ไว้ใน `alpn_protocols`

## อินเทอร์เฟซ

- `H3ServerConn`: `accept` `accept_request` `take_request` `goaway` `goaway_with` `accepted_max` `stop` `finish` `close` `peer_setting` `peer_addr` `fail`
- `H3ClientConn`: `connect` `request` `open_request` `goaway_id` `peer_setting` `conn`
- `H3Request`: `peer` `head` `body` `send` `into_part`
- `RequestBody`: `next_chunk` `read_all` `trailer_li` `content_length`
- `ResponseWriter`: `write_head` `write_data` `write_chunk` `finish` `reset` `stopped` `fail`
- `H3ResponseReader`: `recv_head` `next_chunk` `read_all` `cancel` `trailer_li`
- `H3Response`: `status` `header_li` `body` `trailer_li`
- `H3ConnCfg`: `max_head_len` `max_header_cnt` `max_body_len` `read_timeout` `head_timeout` `qpack_max_table_capacity` `qpack_blocked_stream`
- `H3Setting`: การตั้งค่าจากฟรม `SETTINGS` ของฝั่งตรงข้าม
- `QpackEncoder` และ `QpackDecoder`: `new` `encode` `decode` `feed_encoder` `feed_decoder` `take_pending`
- `DynTable` `STATIC_TABLE` และ `static_entry`: ตารางไดนามิกและรายการคงที่ตาม RFC
- `HeaderField`、`RequestHead`、`ResponseHead` และ `validate_field`: ประเภทส่วนหัวหลังการถอดรหัสและการตรวจสอบไวยากรณ์ของฟิลด์。
- `response_from_field` และ `trailer_from_field`: วิเคราะห์เซกเมนต์ส่วนหัวคำตอบและเซกเมนต์เทรเลอร์ โดยแต่ละฟิลด์จะสแกนไวยากรณ์เพียงครั้งเดียว และ `content-length` จะถูกวิเคราะห์ในการสแกนครั้งเดียวกัน
- `Error`、`Result`、`code` และ `ALPN_H3`: ประเภทข้อผิดพลาดและค่าคงที่ของโปรโตคอล。
