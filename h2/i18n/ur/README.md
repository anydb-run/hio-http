[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![انگریزی](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![سادہ شدہ چینی](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio کلائنٹ اور سرور کے درمیان مشترک HTTP/2 لائن فارمیٹ پریمٹووز۔

یہ ان حصوں کو ایک ساتھ رکھتا ہے جنہیں دونوں فریقوں کو یکساں برقرار رکھنا ضروری ہے: RFC 7541 HPACK، RFC 9113 فریم انکوڈنگ اور ڈیکوڈنگ، نیز سنگل کور پر جنریشن براڈکاسٹ گیٹ۔ بفر کے لیے یکساں طور پر `hio_buf::LocalBuf` استعمال ہوتا ہے؛ ڈیکوڈ شدہ فیلڈز اور فریم لوڈ ٹرانسمیشن ریڈ ونڈو کی طرف اشارہ کرتے ہیں، مزید نقل نہیں کی جاتی۔ ماڈیولز ایک دوسرے سے آزاد ہیں، کال کرنے والا صرف ضروری حصے شامل کرتا ہے۔

## بنیسی خصوصیات

- HPACK اسٹیٹک ٹیبل کمپائل ٹائم پر تیار ہوتی ہے؛ عام فیلڈز کی انکوڈنگ کے لیے صرف ایک بار ٹیبل لوک اپ درکار ہوتی ہے، نہ اسکیننگ، نہ الرٹیشن۔
- Huffman ٹیبل `hio_http_base` سے آتی ہے؛ ڈیکوڈنگ کے لیے 12 بٹ فاسٹ ٹیبل ایک بار میں ایک یا دو سِمبلز حل کرتی ہے، جبکہ طویل کوڈز کے لیے معیاری طریقے سے بٹ-با-بٹ ڈیکوڈنگ پر واپس جانا جاتا ہے؛ پلنگ بٹس، اندر شامل EOS اور توسیع کی حد سبھی کی جانچ کی جاتی ہے۔
- ڈائنامک ٹیبل میں انٹری بائٹس کو ایک ہی `LocalBufMut` میں جمع کیا جاتا ہے، اور صرف ڈسکرپٹر کے لیے رِنگ انڈیکس برقرار رکھا جاتا ہے؛ نام کی ہیش چین کی وجہ سے درست میچنگ اور صرف نام پر مبنی میچنگ دونوں کے لیے صرف ایک ٹریورس درکار ہوتا ہے۔
- ڈیکوڈر، کال کرنے والے کی حد سے تجاوز کرنے کی صورت میں بھی مکمل ہیڈر بلاک کھاتا رہتا ہے، تاکہ مشترکہ ڈائنامک ٹیبل مخالف فریق کے ساتھ ہم وقت رہے؛ حد سے تجاوز کرنے پر صرف متعلقہ اسٹریم ناکام ہوتی ہے۔
- فریم ریڈر اسی ریڈ ونڈو کو دوبارہ استعمال کرتا ہے؛ مکمل فریم کو براہِ راست ونڈو ویوز میں تقسیم کیا جاتا ہے، چھوٹے فریمز کے لیے اضافی ریڈ آپریشنز نہیں ہوتیں اور نہ ہی الگ الرٹیشن کی جاتی ہے۔
- جنریشن براڈکاسٹ گیٹ `Cell<u64>` سے جنریشن نمبر ریکارڈ کرتا ہے؛ منتظر پہلے جنریشن نمبر تبدیل کرتے ہیں پھر رجسٹر ہوتے ہیں، اس لیے جانچ اور رجسٹریشن کے درمیان رونما ہونے والی حالت کی تبدیلیوں سے واکننگ ضائع نہیں ہوتی۔
- ہر انتظار کے لیے ایک الگ نوڈ رکھا جاتا ہے؛ ایک ہی ٹاسک واکنر کے ساتھ مشترک متعدد منتظر ایک دوسرے کو واکن یا کینسل نہیں کرتے۔
- صرف `hio_buf`، `hio_sync` اور `hio_trait` پر انحصار کرتا ہے، کسی مخصوص ٹرانسمیشن یا ایونٹ لوپ سے منسلک نہیں۔

## استعمال

تینوں ماڈیولز کو الگ الگ شامل کیا جا سکتا ہے۔ ایک فریم پڑھیں:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx کوئی بھی AsyncReadRent ٹرانسمیشن ہے۔
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind، frame.flag، frame.id اور frame.payload
}
```

درخواست کے ہیڈر بلاک کو ڈیکوڈ کریں:

```rust
use hio_h2::hpack::HpackDecoder;

// raw مکمل ہیڈر بلاک کا LocalBuf ہے۔
let mut dec = HpackDecoder::new();
// max_list_size، RFC 9113 کے حصے 6.5.2 میں header list size کے برابر ہے۔
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name اور field.val، LocalBuf ویوز ہیں۔
  }
}
```

ایک فیلڈ انکوڈ کریں:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

مشترکہ حالت کی تبدیلی کا انتظار کریں:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## انٹرفیس

- `frame`: `Frame` اور `FrameReader`، `read_frame`، `read_frame_bounded`، `body_range`، `read_u32`، `frame_buf`، `head_buf`، `data_head`، `goaway_payload`، `setting_frame`، نیز فریم ٹائپس، فلیگز، ایرر کوڈز، سیٹنگ آئیڈینٹیفائرز اور سائز کے مستقلات۔
- `head`：`PendingHead`، `HeadFragErr` اور `MAX_EMPTY_FRAG`، بائٹس کی حد اور خالی فریمز کے بجٹ کی بنیاد پر `CONTINUATION` فریمز پر پھیلے ہیڈر بلاکس کو اضافی طور پر جوڑتے ہیں۔
- `hpack`: `HpackEncoder`، `HpackDecoder`، `DecodedBlock`، `HpackField`، `HpackError`، `MAX_DYNAMIC_TABLE_SIZE` اور `ENTRY_OVERHEAD`؛ ٹرلر سیکشن کی جانچ `trailer_ok`؛ Huffman انکوڈنگ اور ڈیکوڈنگ `hio_http_base` سے دوبارہ ایکسپورٹ کی جاتی ہیں: `huffman_encode`، `huffman_encode_into`، `huffman_len`، `huffman_decode`۔
- `gate`: `Gate::new`، `ver`، `bump` اور `wait`۔
- `mux`：کلائنٹ اور سرور کے درمیان مشترکہ کنکشن ملٹی پلیکسنگ اسٹیٹ مشین (`conn::{Conn, Slot, Role, Fail}`)، وصولی ونڈو اور کریڈٹ کی پیمائش (`flow::{ConnFlow, StreamFlow}`)، اسٹریم شناختی فضا (`id::StreamId`)، آؤٹ باؤنڈ فریم قطار (`out::{Out, MAX_PENDING_CTRL}`)، بچّے میں لکھنے کے کام (`pump::{Writer, write_pump}`، جو `Unsupported` کی خودکار ترتیبی واپسی کی حمایت کرتے ہیں) اور فلو کنٹرول باڈی کی ارسال (`send::{Env, SendSlot, SendEnd, send_body}`)۔
