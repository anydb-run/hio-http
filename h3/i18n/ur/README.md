# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) ٹرانسپورٹ لیئر پر مبنی HTTP/3 اور QPACK۔

یہ crate RFC 9114 کے فریمز، کنٹرول فلوز اور دو طرفہ درخواستی فلوز کے ساتھ ساتھ RFC 9204 QPACK کے اسٹیٹک ٹیبل اور ایک ہی کنکشن کے اندر تمام درخواستوں کے لیے مشترکہ محدود ڈائنامک ٹیبل کو نافذ کرتا ہے۔ ہر کنکشن صرف ایک QUIC کنکشن استعمال کرتا ہے، تمام فلوز اپنے متعلقہ کور پر رہتے ہیں، اور درخواست کے راستے میں `Arc`، لاک، `dyn` آبجیکٹس یا باکس شدہ فیوچرز موجود نہیں ہوتے۔

## کارکردگی کا جائزہ

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) کے ڈوئل اسٹیک سرور کے ذریعے سرے سے سرے تک موازنہ کیا جاتا ہے۔ نتائج مقامی مشین پر حاصل کی گئیں، ٹرمینل میں دکھائے گئے تمام اعداد و شمار حقیقی پیمائشوں پر مبنی ہیں:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## بنیادی خصوصیات

- RFC 9114 کے `DATA`، `HEADERS`، `CANCEL_PUSH`، `SETTINGS`، `PUSH_PROMISE`، `GOAWAY` اور `MAX_PUSH_ID` فریمز کو نافذ کرتا ہے۔
- کنٹرول فلوز کا پہلا فریم لازماً `SETTINGS` ہونا چاہیے؛ دہرائے گئے اہم یک طرفہ فلوز مسترد کیے جاتے ہیں، اور `GOAWAY` میں موجود فلز نمبروں کے مطابق نئی درخواستیں بھی مسترد کی جاتی ہیں۔
- کلائنٹ کبھی بھی `MAX_PUSH_ID` ظاہر نہیں کرتا؛ `PUSH_PROMISE` موصول ہونے پر یا پش فلوز کے `H3_ID_ERROR` کے ساتھ کنکشن بند کر دیا جاتا ہے؛ سرور بھی `PUSH_PROMISE` موصول ہونے پر `H3_FRAME_UNEXPECTED` کے ساتھ اسے مسترد کرتا ہے۔
- نامعلوم فریم ٹائپس، GREASE فریم ٹائپس اور نامعلوم سیٹنگز محفوظ طریقے سے نظرانداز کی جاتی ہیں؛ HTTP/2 کے محفوظ فریم نمبرز `H3_FRAME_UNEXPECTED` کے ساتھ مسترد کیے جاتے ہیں۔
- QPACK اسٹیٹک ٹیبل، پریفکس صحیح اعداد، [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) کے ذریعے مشترکہ Huffman اسٹرنگز، انکوڈر اور ڈیکوڈر کے یک طرفہ فلوز، ڈائنامک ٹیبل میں داخلے، نقل، حلقوی اخراج، سیگمنٹ تصدیق، فلز کینسلیشن اور داخلوں کی گنتی میں اضافہ۔ غیر Huffman طویل فیلڈ ناموں اور فیلڈ اقدار براہِ راست HEADERS فریم بفر کا حوالہ دیتی ہیں، جس سے ہر فیلڈ کو الگ نقل کرنے کی ضرورت ختم ہو جاتی ہے۔
- جب فیلڈ سیگمنٹ کے لیے درکار داخلوں کی گنتی ابھی پوری نہ ہو تو دوسرے فریق کے انکوڈر فلز کا انتظار کیا جاتا ہے؛ اندراج موصول ہوتے ہی اسے فوراً ڈیکوڈ کیا جاتا ہے، اور پہلے سے مقرر کردہ بلاک شدہ فلز کی حد کے تحت رکھا جاتا ہے۔
- انکوڈر سیکشن کی تصدیق کے ساتھ موصول شدہ انسرٹ گنتی کو آگے بڑھاتا ہے، اور جب اس گنتی میں ڈائنامک ٹیبل انٹری ونڈو شامل کر کے وہ ختم ہو جائے تو مزید ڈائنامک ٹیبل میں انسرٹ نہیں کرتا؛ Required Insert Count کو مخالف فریق کسی وراپ آراؤنڈ قدر کے طور پر نہیں پڑھے گا۔
- سرور اور کلائنٹ کنکشن ٹائپس درخواست ہیڈرز، اسٹریمد درخواست باڈی، ٹریلرز، اسٹریمد جواب اور `GOAWAY` فراہم کرتے ہیں۔
- سرور ہر درخواستی فلز کے لیے درخواست ہیڈرز الگ الگ پارس کرتا ہے، اس لیے سست ہیڈرز بعد میں قبول کیے گئے فلوز کو بلاک نہیں کرتے۔
- جب پڑھی ہوئی درخواست یا جواب کی باڈی مکمل نہ ہو اور اسے خارج کر دیا جائے تو دوسرے فریق کو `STOP_SENDING` بھیجا جاتا ہے، جس سے فلز اور کنکشن کے فل کنٹرول کوٹے آزاد ہو جاتے ہیں۔
- `read_timeout` صرف یک طرفہ فلز کے ہینڈ شیک اور درخواست یا جوابی فلز کی ایک بار پڑھائی پر پابندی عائد کرتا ہے؛ قائم شدہ کنٹرول فلوز اور QPACK فلوز طویل عرصے تک خاموش رہ سکتے ہیں، اس لیے یہ کنکشن کی غیر سرگرمی کی ٹائم آؤٹ نہیں ہے۔
- `head_timeout` ایک مکمل ہیڈر کی پڑھائی شروع ہونے (پہلے بائٹ کے انتظار سمیت) سے لے کر فیلڈز کے ڈیکوڈنگ مکمل ہونے تک کے کل وقت پر پابندی عائد کرتا ہے؛ اس میں QPACK کے بلاک ہونے کے انتظار کا وقت بھی شامل ہے۔ سست یا بلاک شدہ ہیڈرز طویل عرصے تک ہیڈر ٹاسک کو قبضے میں نہیں رکھتے؛ باڈی کی پڑھائی ابھی بھی صرف `read_timeout` کے تابع رہتی ہے۔
- جواب لکھتے وقت اگلا بلاک منتظر رہنے کے دوران دوسرے فریق کے `STOP_SENDING` پر بھی نظر رکھی جاتی ہے؛ فلز کینسل ہوتے ہی پروڈیوسر کو فوراً بیدار کرکے باہر نکالا جاتا ہے۔
- درخواست ہیڈرز کو RFC 9114 کے مطابق تصدیق کیا جاتا ہے: ہیڈر نام لازماً چھوٹے حروف میں ہونے چاہییں، فیلڈ اقدار SP یا HTAB سے شروع یا ختم نہیں ہو سکتیں، پسیوڈو ہیڈرز عام فیلڈز سے پہلے آنا چاہییں، پسیوڈو ہیڈرز دہرائے نہیں جا سکتے، ہاپ بای ہاپ فیلڈز ممنوع ہیں، اور `content-length` کی بھی جانچ کی جاتی ہے۔

## استعمال

مکمل قابلِ اجرای مثال `examples/echo.rs` میں موجود ہے: یہ ایک خود دستخط شدہ QUIC اینڈ پوائنٹ شروع کرتا ہے، ایک درخواست کو سنبھالتا ہے اور جواب کو پرنٹ کرتا ہے۔

QUIC ہینڈ شیک مکمل ہونے کے بعد سرور:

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

کلائنٹ:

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

QUIC کی TLS ترتیب میں `alpn_protocols` کے اندر `hio_h3::ALPN_H3` شامل ہونا لازمی ہے۔

## انٹرفیسز

- `H3ServerConn`: `accept`، `accept_request`، `take_request`، `goaway`، `goaway_with`، `accepted_max`، `stop`، `finish`، `close`، `peer_setting`، `peer_addr`، `fail`۔
- `H3ClientConn`: `connect`، `request`، `open_request`، `goaway_id`، `peer_setting`، `conn`۔
- `H3Request`: `peer`، `head`، `body`، `send`، `into_part`۔
- `RequestBody`: `next_chunk`، `read_all`، `trailer_li`، `content_length`۔
- `ResponseWriter`: `write_head`، `write_data`، `write_chunk`، `finish`، `reset`، `stopped`، `fail`۔
- `H3ResponseReader`: `recv_head`، `next_chunk`، `read_all`، `cancel`، `trailer_li`۔
- `H3Response`: `status`، `header_li`، `body`، `trailer_li`۔
- `H3ConnCfg`: `max_head_len`، `max_header_cnt`، `max_body_len`، `read_timeout`، `head_timeout`، `qpack_max_table_capacity`، `qpack_blocked_stream`۔
- `H3Setting`: دوسرے فریق کے `SETTINGS` فریم میں موجود سیٹنگز۔
- `QpackEncoder` اور `QpackDecoder`: `new`، `encode`، `decode`، `feed_encoder`، `feed_decoder`، `take_pending`۔
- `DynTable`، `STATIC_TABLE` اور `static_entry`: ڈائنامک ٹیبل اور RFC کے اسٹیٹک اندراجات۔
- `HeaderField`، `RequestHead`، `ResponseHead` اور `validate_field` : ڈیکوڈ شدہ ہیڈر اقسام اور فیلڈ کی نحوی جانچ۔
- `response_from_field` اور `trailer_from_field`: ری اسپانس ہیڈر سیکشن اور ٹریلر سیکشن کو پارس کرتے ہیں؛ ہر فیلڈ پر صرف ایک بار گرامر اسکین کی جاتی ہے، اور `content-length` کو بھی اسی اسکین کے دوران پارس کیا جاتا ہے۔
- `Error`، `Result`، `code` اور `ALPN_H3` : خطا کی اقسام اور پروٹوکول مستقلات۔
