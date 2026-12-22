[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![چینی ساده‌شده](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

فریم‌بندی لایه‌ی بایتی HTTP/1.1، مشترک بین کلاینت و سرور hio.

هر دو جهت یک قالب خطی یکسان را تحلیل می‌کنند؛ بدین‌رو هسته‌ی تحلیلیِ حساس به امنیت تنها یک نسخه نگه می‌دارد: تقسیم سطرهای فیلد، پنجره‌ی پیش‌خواندن، رمزگشایی انتقال chunked و ادغام فیلدهای اتصال/فریم‌بندی. جدول توکن‌ها و اسکن بایت‌های کنترلی RFC 9110 از [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) گرفته می‌شود و با HTTP/2 و HTTP/3 مشترک است. هر لایه‌ی پروتکل تنها سطر آغازین، سیاست جهت و نگاشت خطاهای خود را نگه می‌دارد.

## ویژگی‌های اصلی

- اسکن مشترک بایت‌های کنترلی، هر کلمه‌ی ماشین را یک‌باره بررسی کرده و هشت بایت را در یک مرحله تشخیص می‌دهد؛ جدول توکن در زمان کامپایل تولید می‌شود.
- نام فیلد و مقدار فیلد هر دو بازه‌ای از بایت‌ها در پنجره‌ی خواندن هستند و تقسیم فیلدها محتوایی را کپی نمی‌کند.
- پنجره‌ی خواندن تنها موقعیتِ مصرف‌شده را جلو می‌برد و بایت‌ها را جابه‌جا نمی‌کند؛ سرآیند کامل مستقیماً به نمای بدون‌کپی از همان بلوک تقسیم می‌شود.
- تنها اسکنر افزایشی سرآیند، نشانگر سطر، تشخیص CRLF و سطر خالی، شمارنده‌ی فیلد و دو حد را نگه می‌دارد؛ کلاینت و سرور فقط سطر آغازین، سیاست جهت و ساخت خطا را تأمین می‌کنند.
- ادغام فیلدهای `Connection`، `Content-Length` و `Transfer-Encoding` تنها یک‌بار در همین crate پیاده‌سازی می‌شود و دو طرف فقط سیاست تکرار طول و کدگذاری ناشناخته را انتخاب می‌کنند.
- رمزگشای chunked فقط ماشین حالت را نگه می‌دارد؛ پنجره‌ی خواندن، انتقال و مهلت‌زمان را اتصال تأمین می‌کند.
- یک نوع خطا، قاچاق، پروتکل، فیلد، تجاوز از حد، EOF، مهلت‌زمان و شکست انتقال را از هم تمایز می‌دهد و هر دو طرف آن را به خطاهای خود نگاشت می‌کنند.
- تنها به `hio_buf`، `hio_exec` و `hio_trait` وابسته است و به انتقال یا حلقه‌ی رویداد خاصی متصل نمی‌شود.

## استفاده

تقسیم فیلدهای یک سطر:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name و field.val از بایت‌های ورودی ارجاع می‌گیرند.
```

خواندن سرآیند روی هر انتقال `AsyncReadRent` و سپس خواندن بدنه‌ی chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// پنجره‌ی خواندن را بی‌وقفه پر کنید تا سرآیند کامل در آن قرار بگیرد، سپس سرآیند را جدا کنید.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // بایت‌ها را
  body.consume(cnt);
}
```

## رابط

- نحو: `is_tchar`، `is_token`، `field_split`، `trim_ows`، `check_trailer`، `has_bad_ctl`، `has_bad_field_ctl`، `find_byte`، `find_lf`، `find_colon`.
- بازه: `Span`، `HeaderSpan`، `HeaderView`، `Field`، `INLINE_SPAN_CNT`.
- قاب‌بندی و تا شدن: `Framing`، `FramingErr`، `ContentLenPolicy`.
- پنجرهٔ خواندن: `Recv`.
- اسکن سربرگ: `HeadScan`، `HeadLine`.
- بدنه: `BodyMode`، `BodyReader`، `H1Cfg`، `DEFAULT_MAX_HEAD_LEN`.
- خطاها: `FrameErr`، `TXT_BARE_LF`، و همچنین متن‌های `text` مشترک میان کلاینت و سرور.
