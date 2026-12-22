# hio_h3

پیاده‌سازی HTTP/3 و QPACK بر پایهٔ لایهٔ انتقال [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

این crate فریم‌ها، جریان‌های کنترلی و جریان‌های درخواست دوطرفهٔ منطبق با RFC 9114 را پیاده‌سازی می‌کند، به‌علاوه جدول ثابت QPACK و جدول پویای محدودی که تمام درخواست‌ها در یک اتصال به اشتراک می‌گذارند، مطابق RFC 9204. هر اتصال تنها از یک اتصال QUIC استفاده می‌کند، تمام جریان‌ها در هستهٔ متعلق به خود باقی می‌مانند و در مسیر درخواست هیچ `Arc`، قفل، شیء `dyn` یا future بسته‌بندی‌شده‌ای وجود ندارد.

## ارزیابی عملکرد

مقایسهٔ سرانجام‌به‌سرانجام از طریق سرور دوطرفهٔ [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) انجام می‌شود. تست‌ها روی دستگاه محلی اجرا شده‌اند و مقادیر نمایش‌داده‌شده در ترمینال همگی نتایج اندازه‌گیری واقعی هستند:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## ویژگی‌های اصلی

- فریم‌های `DATA`، `HEADERS`، `CANCEL_PUSH`، `SETTINGS`، `PUSH_PROMISE`، `GOAWAY` و `MAX_PUSH_ID` منطبق با RFC 9114 پیاده‌سازی شده‌اند.
- اولین فریم جریان کنترلی باید `SETTINGS` باشد؛ جریان‌های یک‌طرفهٔ کلیدی تکراری رد می‌شوند و درخواست‌های جدید نیز بر اساس شناسهٔ جریان در `GOAWAY` رد می‌شوند.
- کلاینت هرگز `MAX_PUSH_ID` را اعلام نمی‌کند و در صورت دریافت `PUSH_PROMISE` یا جریان ارسالی، اتصال را با `H3_ID_ERROR` می‌بندد؛ سرور نیز در صورت دریافت `PUSH_PROMISE` آن را با `H3_FRAME_UNEXPECTED` رد می‌کند.
- انواع فریم ناشناخته، انواع فریم GREASE و تنظیمات ناشناخته به‌صورت امن نادیده گرفته می‌شوند؛ شناسه‌های فریم رزروشدهٔ HTTP/2 با `H3_FRAME_UNEXPECTED` رد می‌شوند.
- جدول ثابت QPACK، اعداد صحیح پیشوندی، رشته‌های هافمنِ به‌اشتراک‌گذاشته‌شده از طریق [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)، جریان‌های یک‌طرفهٔ رمزگذار و رمزگشا، درج در جدول پویا، کپی‌کردن، حذف دورهای حلقوی، تأیید بخش‌ها، لغو جریان و افزایش شمارندهٔ درج‌ها پشتیبانی می‌شوند. نام‌ها و مقادیر فیلدهای بلندِ غیرهافمن مستقیماً به بافر فریم HEADERS اشاره می‌کنند و دیگر فیلدبه‌فیلد کپی نمی‌شوند.
- هنگامی که شمارندهٔ درج موردنیاز برای بخش‌های فیلد هنوز به مقدار لازم نرسیده است، منتظر جریان رمزگذار طرف مقابل می‌مانند؛ به‌محض رسیدن ورودی‌ها، بلافاصله رمزگشایی می‌شوند و در عین حال تحت محدودیت سقف جریان‌های مسدودشدهٔ اعلام‌شده قرار دارند.
- کُدگر با تأییدِ هر بخش، شمارندهٔ درج‌های دریافت‌شده را رو به جلو می‌برد و پس از آنکه این شمارنده به‌علاوهٔ پنجرهٔ ورودی‌های جدول پویا به حدّ اشباع برسد، دیگر در جدول پویا درجی انجام نمی‌دهد، Required Insert Count نیز از سوی همتا به‌عنوانِ مقدارِ بازشده خوانده نخواهد شد.
- انواع اتصالات سرور و کلاینت سرآیند درخواست، بدنهٔ درخواست جریان‌ای، تریلر، پاسخ جریان‌ای و `GOAWAY` را فراهم می‌کنند.
- سرور سرآیند هر درخواست را به‌طور جداگانه تجزیه می‌کند؛ بنابراین سرآیندهای کند، جریان‌های پذیرفته‌شده بعدی را مسدود نمی‌کنند.
- هنگامی که بدنهٔ درخواست یا پاسخِ هنوز کامل‌نخوانده دور انداخته می‌شود، `STOP_SENDING` برای طرف مقابل ارسال می‌شود و سهم کنترل جریانِ مربوط به آن جریان و اتصال آزاد می‌شود.
- `read_timeout` تنها زمان دست‌زدن به جریان‌های یک‌طرفه و هر عملیات خواندن در جریان درخواست یا پاسخ را محدود می‌کند؛ جریان‌های کنترلی و جریان‌های QPACKِ برقرارشده می‌توانند مدت‌ها بی‌فعال بمانند، بنابراین این تایمر زمان‌خالی‌ماندن اتصال محسوب نمی‌شود.
- `head_timeout` کل مدت‌زمان موردنیاز برای خواندن یک سرآیند کامل، از آغاز خواندن (از جمله انتظار برای اولین بایت) تا تکمیل رمزگشایی فیلدها، محدود می‌کند؛ این مدت شامل انتظار ناشی از مسدودشدن QPACK نیز هست. بنابراین سرآیندهای کند یا مسدودشده برای مدت طولانی وظیفهٔ پردازش سرآیند را اشغال نمی‌کنند؛ خواندن بدنه همچنان تنها تحت تأثیر `read_timeout` قرار دارد.
- هنگام نوشتن پاسخ و انتظار برای بلوک بعدی، هم‌زمان `STOP_SENDING` طرف مقابل نیز پایش می‌شود؛ در صورت لغو جریان، تولیدکننده فوراً بیدار شده و خارج می‌شود.
- سرآیندهای درخواست مطابق RFC 9114 اعتبارسنجی می‌شوند: نام سرآیند باید کوچک‌حروف باشد، مقادیر فیلد نباید با SP یا HTAB شروع یا پایان یابند، سرآیندهای جعلی باید پیش از فیلدهای معمولی قرار گیرند، تکرار سرآیندهای جعلی مجاز نیست، فیلدهای هاپ‌به‌هاپ ممنوع‌اند و `content-length` نیز بررسی می‌شود.

## استفاده

نمونهٔ کامل و قابل‌اجرا در `examples/echo.rs` قرار دارد: این نمونه یک نقطهٔ پایانی QUIC با امضای خود را آغاز می‌کند، یک درخواست را پردازش کرده و پاسخ را چاپ می‌کند.

پس از تکمیل دست‌زدن QUIC، سرور:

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

کلاینت:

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

پیکربندی TLS در QUIC باید `hio_h3::ALPN_H3` را در `alpn_protocols` فهرست کند.

## رابط‌ها

- `H3ServerConn`: `accept`، `accept_request`، `take_request`، `goaway`، `goaway_with`، `accepted_max`، `stop`، `finish`، `close`، `peer_setting`، `peer_addr`، `fail`.
- `H3ClientConn`: `connect`، `request`، `open_request`، `goaway_id`، `peer_setting`، `conn`.
- `H3Request`: `peer`، `head`، `body`، `send`، `into_part`.
- `RequestBody`: `next_chunk`، `read_all`، `trailer_li`، `content_length`.
- `ResponseWriter`: `write_head`، `write_data`، `write_chunk`، `finish`، `reset`، `stopped`، `fail`.
- `H3ResponseReader`: `recv_head`، `next_chunk`، `read_all`، `cancel`، `trailer_li`.
- `H3Response`: `status`، `header_li`، `body`، `trailer_li`.
- `H3ConnCfg`: `max_head_len`، `max_header_cnt`، `max_body_len`، `read_timeout`، `head_timeout`، `qpack_max_table_capacity`، `qpack_blocked_stream`.
- `H3Setting`: تنظیمات موجود در فریم `SETTINGS` طرف مقابل.
- `QpackEncoder` و `QpackDecoder`: `new`، `encode`، `decode`، `feed_encoder`، `feed_decoder`، `take_pending`.
- `DynTable`، `STATIC_TABLE` و `static_entry`: جدول پویا و ورودی‌های ثابت RFC.
- `HeaderField`، `RequestHead`، `ResponseHead` و `validate_field`：اعتبارسنجی نوع سرورق‌های رمزگشایی‌شده و سینتاکس فیلدها.
- `response_from_field` و `trailer_from_field` : بخش سرآیند پاسخ و بخش تریلر را تجزیه می‌کنند؛ هر فیلد تنها یک‌بار اسکنِ گرامری می‌شود و `content-length` نیز در همان اسکن تجزیه می‌گردد.
- `Error`، `Result`، `code` و `ALPN_H3`：نوع خطا و ثابت‌های پروتکل.
