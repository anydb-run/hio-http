[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![ภาษาจีนตัวย่อ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

ข้อตกลงด้านการเข้ารหัสเนื้อหา HTTP ที่ใช้ร่วมกันระหว่างไคลเอนต์และเซิร์ฟเวอร์ของ hio。

แพ็กเกจนี้รับผิดชอบเพียงสามสิ่งที่ทุกเอนด์พอยต์ HTTP จำเป็นต้องใช้ แต่แพ็กเกจโปรโตคอลแบบข้อความล้วนไม่ควรแบกรับ ได้แก่ โทเค็นการเข้ารหัสตาม RFC 9110 ตัวเจรจา `Accept-Encoding` รวมถึง Trait การเข้ารหัส-ถอดรหัสที่ไม่ใช้ `dyn` และการนำไปใช้งานสำหรับ Zstandard, Brotli และ gzip โดยอยู่ในระดับสูงกว่าแพ็กเกจไวยากรณ์ล้วน และต่ำกว่า `hio_srv` กับ `hio_req` ดังนั้นการแยกส่วนฟิลด์เพียงอย่างเดียวจึงไม่ถูกบังคับให้ต้องนำการเข้ารหัส-ถอดรหัสเฟรมหรือรันไทม์เข้ามาใช้。

## คุณสมบัติหลัก

- `Encoding` หมายรวมถึง `identity`, `zstd`, `br`, `gzip` และโทเค็น `Custom(&'static str)` ใด ๆ การเปรียบเทียบความเท่ากันของโทเค็นที่กำหนดเองจะใช้การเปรียบเทียบแบบไม่แยกแยะพิมพ์ใหญ่-เล็กตามมาตรฐาน HTTP token แต่จะไม่เท่ากับตัวแปรในตัว。
- `parse_content_encoding_buf` แยกส่วนรายการ `Content-Encoding` ด้วยการวนซ้ำเพียงครั้งเดียวไปยังบัฟเฟอร์ที่ผู้เรียกใช้จัดเตรียมเอง (ใช้สแต็กก็ได้ ไม่ต้องจัดสรรหน่วยความจำ) และจะปฏิเสธค่าที่ไม่ใช่โทเค็น การเข้ารหัสที่ไม่รู้จัก และจำนวนเลเยอร์ที่เกินความจุที่เหลืออยู่ ส่วน `parse_content_encoding_li` เป็นจุดเข้าใช้งานแบบเดียวกันแต่เพิ่มค่าลง `Vec`。
- `negotiate_accept_encoding` นำ RFC 9110 §12.5.3 ไปปฏิบัติ โดยสถานะทั้งหมดอยู่บนสแต็ก การเข้ารหัสที่ระบุชัดเจนจะครอบคลุม `*` ค่า `q=0` จะถูกปฏิเสธอย่างชัดเจน ค่า `q` ที่ไม่ถูกต้องจะถูกข้าม และเมื่อค่าน้ำหนักเท่ากัน ลำดับใน `pref_li` ของเซิร์ฟเวอร์จะเป็นตัวตัดสินผู้ชนะ ส่วน `*` จะได้รับสิทธิ์เท่านั้น และผลลัพธ์จะเป็นสมาชิกในรายการลำดับความชอบเสมอ。
- `Codec`, `OneShotEncoder`, `StreamEncoder` และ `StreamDecoder` ทั้งหมดจัดสรรแบบสแตติก `CodecChain` ใช้ `NoCodec` เป็นหน่วยสิ้นสุดเพื่อรวมเลเยอร์ใด ๆ โดยไม่ต้องใช้ `Box<dyn ...>`。
- `DecodeLimit` จำกัดขนาดหน้าต่างเลื่อน ข้อมูลเอาต์พุตสะสม และจำนวนเลเยอร์ซ้อนกัน ก่อนที่ไบต์ที่ไม่น่าเชื่อถือจะเข้าสู่ตัวเข้ารหัส-ถอดรหัส。
- Zstandard ใช้ `mzstd` โดยระบุชัดว่า `window_log <= 23` (ขีดจำกัด 8 MiB ตาม RFC 9659 ซึ่ง Chrome 123+ และ Firefox 126+ บังคับใช้) และขับเคลื่อนการรีเฟรชแบบซิงโครนัสด้วย `ZSTD_e_flush`。
- Brotli ใช้ `brotli` โดยมีช่วงคุณภาพ `0..=11` และ `lgwin <= 22` ส่วน gzip และ zlib ตาม RFC 1950 (`deflate`) ใช้เบื้องหลัง `zlib-rs` แบบ Rust ล้วนของ `flate2` ร่วมกัน การเข้ารหัส-ถอดรหัสจะเขียนลงความจุเป้าหมายโดยตรงเพื่อหลีกเลี่ยงการคัดลอกส่วนเกิน โดย gzip รองรับหลายเมมเบอร์และให้เมมเบอร์ทั้งหมดใช้งบประมาณเอาต์พุตร่วมกัน。
- `default-features = false` จะไม่เชื่อมโยงกับเบื้องหลังการบีบอัดใด ๆ `zstd` และ `br` สามารถสร้างได้โดยไม่ต้องใช้ `std` ส่วน `gzip` และ `deflate` ต้องการ `std` เนื่องจาก `flate2` ไม่มีโหมด `no_std`。

## การใช้งาน

```rust
use hio_compress::{
  BuiltinCodec, Codec, DecodeLimit, DEFAULT_PREF_LI, Encoding, OneShotEncoder,
  StreamDecoder, negotiate_accept_encoding,
};

let chosen = negotiate_accept_encoding(&[b"gzip, br, zstd"], DEFAULT_PREF_LI)
  .unwrap_or(Encoding::Identity);
assert_eq!(chosen, Encoding::Zstd);

let codec = BuiltinCodec::for_encoding(chosen).unwrap();
let mut enc = codec.one_shot().unwrap();
let mut coded = Vec::new();
enc.compress_into(b"hello", &mut coded).unwrap();

let mut dec = codec.decoder(DecodeLimit::new()).unwrap();
let mut plain = Vec::new();
dec.push(&coded, &mut plain).unwrap();
dec.finish(&mut plain).unwrap();
assert_eq!(plain, b"hello");
```

## อินเทอร์เฟซ

- โทเค็นการเข้ารหัส: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (รวมค่าส่วนหัวที่ปรากฏซ้ำแต่ละค่าลงในบัฟเฟอร์เดียวกันตามลำดับ)。
- การเจรจา: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`。
- Trait การเข้ารหัส-ถอดรหัส: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`。
- การรวมแบบสแตติก: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`。
- ข้อจำกัด: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`。
- อัลกอริทึมในตัว (เปิด/ปิดตามฟีเจอร์): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (ต้องเปิดฟีเจอร์ `deflate` และจะไม่ถูกเพิ่มในรายการเจรจาเริ่มต้น)。
- ข้อผิดพลาด: `CompressError`。
