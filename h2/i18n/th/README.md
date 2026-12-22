[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![จีนตัวย่อ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

รูปแบบพื้นฐานของ HTTP/2 ที่ไคลเอนต์และเซิร์ฟเวอร์ของ hio ใช้ร่วมกัน

ส่วนที่ทั้งสองฝ่ายต้องสอดคล้องกันถูกรวมไว้ด้วยกัน ได้แก่ HPACK ตาม RFC 7541 การเข้ารหัสและถอดรหัสเฟรมตาม RFC 9113 รวมถึงเกตกระจายตามรุ่นบนคอร์เดียว บัฟเฟอร์ทั้งหมดใช้ `hio_buf::LocalBuf` ฟิลด์ที่ถอดรหัสแล้วและส่วนบรรทัดของเฟรมจะชี้ไปยังหน้าต่างการอ่านของช่องส่งข้อมูลโดยตรงโดยไม่มีการคัดลอก โมดูลต่างๆ เป็นอิสระจากกัน ผู้เรียกใช้สามารถนำเข้าเฉพาะส่วนที่จำเป็นเท่านั้น

## คุณสมบัติหลัก

- ตารางคงที่ของ HPACK ถูกสร้างขึ้นในขั้นตอนคอมไพล์ การเข้ารหัสฟิลด์ที่ใช้บ่อยเพียงแค่ค้นหาในตารางครั้งเดียว ไม่ต้องสแกนและไม่ต้องจัดสรรหน่วยความจำ
- ตาราง Huffman มาจาก `hio_http_base` การถอดรหัสใช้ตารางเร็วขนาด 12 บิตเพื่อถอดสัญลักษณ์หนึ่งถึงสองตัวในครั้งเดียว ส่วนรหัสยาวจะกลับไปใช้วิธีถอดรหัสทีละบิตตามข้อกำหนด จะมีการตรวจสอบบิตเติมเต็ม EOS ที่ฝังอยู่ และขีดจำกัดการขยายด้วย
- ตารางไดนามิกจะรวมไบต์ของรายการไว้ใน `LocalBufMut` เพียงอันเดียว และรักษาดัชนีแบบวงกลมไว้สำหรับตัวอธิบายเท่านั้น ลิงก์แฮชของชื่อทำให้ทั้งการจับคู่ที่แม่นยำและการจับคู่เฉพาะชื่อใช้การวนซ้ำเพียงครั้งเดียว
- แม้ว่าจะเกินขีดจำกัดที่ผู้เรียกใช้กำหนดไว้ ตัวถอดรหัสก็ยังคงประมวลผลบล็อกส่วนหัวทั้งหมด เพื่อให้แน่ใจว่าตารางไดนามิกที่ใช้ร่วมกันจะซิงค์กับฝั่งตรงข้าม การเกินขีดจำกัดจะทำให้เฉพาะสตรีมที่เกี่ยวข้องล้มเหลวเท่านั้น
- ตัวอ่านเฟรมใช้หน้าต่างการอ่านเดียวกันซ้ำ เฟรมที่สมบูรณ์จะถูกแบ่งออกเป็นมุมมองของหน้าต่างโดยตรง เฟรมขนาดเล็กไม่เพิ่มจำนวนครั้งในการอ่านและไม่มีการจัดสรรหน่วยความจำแยกต่างหาก
- เกตกระจายตามรุ่นใช้ `Cell<u64>` เพื่อบันทึกรุ่น ผู้รอจะแทนที่รุ่นก่อนแล้วจึงลงทะเบียน การเปลี่ยนแปลงสถานะที่เกิดขึ้นระหว่างการตรวจสอบและการลงทะเบียนจะไม่ทำให้การปลุกตกหล่น
- การรอแต่ละครั้งจะถือโหนดแยกต่างหาก การรอหลายรายการที่ใช้ตัวปลุกงานเดียวกันจะไม่ปลุกหรือยกเลิกซึ่งกันและกัน
- พึ่งพาเพียง `hio_buf`, `hio_sync` และ `hio_trait` เท่านั้น ไม่ได้ผูกติดกับช่องส่งข้อมูลหรืออีเวนต์ลูปใดเป็นพิเศษ

## การใช้งาน

ทั้งสามโมดูลสามารถนำเข้าแยกส่วนได้ การอ่านหนึ่งเฟรม:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx คือช่องส่งข้อมูล AsyncReadRent ใดๆ
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id และ frame.payload
}
```

การถอดรหัสบล็อกส่วนหัวของคำขอ:

```rust
use hio_h2::hpack::HpackDecoder;

// raw คือ LocalBuf ที่บรรจุบล็อกส่วนหัวทั้งหมด
let mut dec = HpackDecoder::new();
// max_list_size คือ header list size ตาม RFC 9113 6.5.2
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name และ field.val คือมุมมองของ LocalBuf
  }
}
```

การเข้ารหัสหนึ่งฟิลด์:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

การรอการเปลี่ยนแปลงสถานะที่ใช้ร่วมกัน:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## อินเทอร์เฟซ

- `frame`: `Frame` และ `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame` รวมถึงค่าคงที่ของประเภทเฟรม แฟล็ก รหัสข้อผิดพลาด ตัวระบุการตั้งค่า และขนาด
- `head`：`PendingHead`、`HeadFragErr` และ `MAX_EMPTY_FRAG` ต่อเติมบล็อกส่วนหัวข้าม `CONTINUATION` แบบ_INCREMENTAL ตามขีดจำกัดไบต์และโควตาเฟรมว่าง。
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` และ `ENTRY_OVERHEAD`, การตรวจสอบส่วนท้าย `trailer_ok`, การเข้ารหัสและถอดรหัส Huffman ถูกส่งออกซ้ำจาก `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`
- `gate`: `Gate::new`, `ver`, `bump` และ `wait`
- `mux`：เมชีนสถานะการมัลติเพล็กซ์สายเชื่อมต่อที่ไคลเอ็นต์และเซิร์ฟเวอร์ใช้ร่วมกัน（`conn::{Conn, Slot, Role, Fail}`）、หน้าต่างรับและตัวนับเครดิต（`flow::{ConnFlow, StreamFlow}`）、พื้นที่ระบุสตรีม（`id::StreamId`）、คิวเฟรมขาออก（`out::{Out, MAX_PENDING_CTRL}`）、งานเขียนข้อมูลแบบกลุ่ม（`pump::{Writer, write_pump}` รองรับย้อนกลับลำดับอัตโนมัติเมื่อพบ `Unsupported`）และการส่งเนื้อหาคอนเทนต์ตามการควบคุมสตรีม（`send::{Env, SendSlot, SendEnd, send_body}`）。
