[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![سادہ چینی](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio کلائنٹ اور سرور کے درمیان مشترک HTTP/1.1 بَیٹس لیئر کی فریم بندی۔

دونوں سمتیں ایک ہی وائر فارمیٹ پارس کرتی ہیں، اس لیے حفاظتی اعتبار سے حساس پارسنگ کرنل کا صرف ایک نسخہ رکھا گیا ہے: فیلڈ لائنوں کی تقسیم، پیش پڑھائی ونڈو، chunked ٹرانسفر ڈیکوڈنگ اور کنکشن/فریم فیلڈز کی فولڈنگ۔ RFC 9110 ٹوکن جدول اور کنٹرول بَیٹس کا اسکین [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) سے لیا گیا ہے، جو HTTP/2 اور HTTP/3 کے ساتھ بھی مشترک ہے۔ ہر پروٹوکول لیئر صرف اپنی ابتدائی لائن، سمتی حکمتِ عملی اور ایرر میپنگ رکھتا ہے۔

## بنیسی خصوصیات

- مشترک کنٹرول بَیٹس اسکین مشینی ورڈ کے لحاظ سے ایک بار میں آٹھ بَیٹس کی جانچ کرتا ہے، جبکہ ٹوکن جدول کمپائل ٹائم پر تیار ہوتی ہے۔
- فیلڈ نام اور فیلڈ ویلیو دونوں پڑھائی ونڈو پر موجود بَیٹس کے وقفے ہیں؛ فیلڈز کو تقسیم کرتے وقت مواد کو کاپی نہیں کیا جاتا۔
- پڑھائی ونڈو صرف استعمال شدہ مقام کو آگے بڑھاتی ہے، بَیٹس کو منتقل نہیں کرتی، اور مکمل ہیڈر کو براہِ راست ایک ہی بلاک کے زیرو-کاپی ویو میں تقسیم کر دیا جاتا ہے۔
- واحد انکریمنٹل ہیڈر اسکینر لائن کرسر، CRLF اور خالی لائن کی شناخت، فیلڈز کی گنتی اور دو حدیں رکھتا ہے؛ کلائنٹ اور سرور صرف ابتدائی لائن، سمتی حکمتِ عملی اور ایرر کی تشکیل فراہم کرتے ہیں۔
- `Connection`، `Content-Length` اور `Transfer-Encoding` کے فیلڈز کی فولڈنگ اس کریٹ میں صرف ایک بار انجام پاتی ہے؛ دونوں جانب صرف دہرائی گئی لمبائی اور نامعلوم کوڈنگ کی حکمتِ عملی منتخب کی جاتی ہے۔
- chunked ڈیکوڈر صرف اسٹیٹ مشین محفوظ رکھتا ہے؛ پڑھائی ونڈو، ٹرانسفر اور ٹائم آؤٹ کنکشن فراہم کرتا ہے۔
- ایک ہی ایرر قسم اسمگلنگ، پروٹوکول، فیلڈ، حد سے تجاوز، EOF، ٹائم آؤٹ اور ٹرانسفر ناکامی میں فرق کرتی ہے، جبکہ دونوں جانب اپنے اپنے ایررز میں میپنگ کی جاتی ہے۔
- صرف `hio_buf`، `hio_exec` اور `hio_trait` پر انحصار کرتا ہے، کسی مخصوص ٹرانسفر یا ایونٹ لوپ سے منسلک نہیں۔

## استعمال

ایک لائن کے فیلڈز کو تقسیم کرنا:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name اور field.val ان پٹ بَیٹس کو بائیں کرتے ہیں۔
```

کسی بھی `AsyncReadRent` ٹرانسفر پر ہیڈر پڑھیں، پھر chunked باڈی پڑھیں:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// پڑھائی ونڈو کو اس وقت تک بھرتے رہیں جب تک اس میں مکمل ہیڈر شامل نہ ہو جائے، پھر ہیڈر کو الگ نکالیں۔
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // بَیٹس کال کرنے والے کو دیں، پھر انہیں استعمال کریں۔
  body.consume(cnt);
}
```

## انٹرفیس

- گرامر: `is_tchar`، `is_token`، `field_split`، `trim_ows`، `check_trailer`، `has_bad_ctl`، `has_bad_field_ctl`، `find_byte`، `find_lf`، `find_colon`۔
- وقفے: `Span`، `HeaderSpan`، `HeaderView`، `Field`، `INLINE_SPAN_CNT`۔
- فریم فولڈنگ: `Framing`، `FramingErr`، `ContentLenPolicy`۔
- پڑھائی ونڈو: `Recv`۔
- ہیڈر اسکین: `HeadScan`، `HeadLine`۔
- باڈی: `BodyMode`، `BodyReader`، `H1Cfg`، `DEFAULT_MAX_HEAD_LEN`۔
- ایررز: `FrameErr`، `TXT_BARE_LF`، اور کلائنٹ و سرور کے درمیان مشترک `text` متن۔
