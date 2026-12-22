[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![انگلیسی](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![چینی ساده‌شده](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

پرایمیتیوهای قالب‌بندی خطی HTTP/2 مشترک بین کلاینت و سرور hio.

این ماژول بخش‌هایی را که هر دو طرف باید در آن‌ها با یکدیگر سازگار باشند، در کنار هم قرار می‌دهد: HPACK (RFC 7541)، رمزگذاری و رمزگشایی فریم (RFC 9113) و دروازهٔ پخش نسل‌ای روی یک هسته. بافرها به‌طور یکنواخت از `hio_buf::LocalBuf` استفاده می‌کنند؛ فیلدهای رمزگشایی‌شده و بار مفید فریم‌ها به پنجرهٔ خواندن انتقال اشاره دارند و دیگر کپی‌برداری نمی‌شود. ماژول‌ها از یکدیگر مستقل‌اند و فراخواننده فقط بخش‌های موردنیاز را وارد می‌کند.

## ویژگی‌های اصلی

- جدول ثابت HPACK در زمان کامپایل تولید می‌شود؛ کدگذاری فیلدهای پرکاربرد تنها یک جست‌وجوی جدولی نیاز دارد — نه اسکن، نه تخصیص.
- جدول هافمن از `hio_http_base` تأمین می‌شود؛ رمزگشایی با جدول سریع ۱۲بیت، یک تا دو نماد را در یک مرحله حل می‌کند و کدهای بلند به رمزگشایی استاندارد بیت‌به‌بیت بازمی‌گردند. بیت‌های پرکننده، EOS نهفته و سقف گسترش نیز همگی بررسی می‌شوند.
- جدول پویا بایت‌های درج‌ها را در یک `LocalBufMut` متمرکز می‌کند و تنها برای توصیف‌گرها یک نمایهٔ حلقوی نگه می‌دارد؛ زنجیرهٔ هش نام‌ها باعث می‌شود هم تطبیق دقیق و هم تطبیق صرفاً بر اساس نام، تنها یک پیمایش نیاز داشته باشند.
- رمزگشا حتی در صورت عبور از سقف تعیین‌شده توسط فراخواننده، بلوک سرآیند را کامل مصرف می‌کند تا جدول پویای مشترک با طرف مقابل همگام بماند؛ عبور از سقف صرفاً باعث شکست جریان مربوطه می‌شود.
- خوانندهٔ فریم از همان پنجرهٔ خواندن استفاده می‌کند؛ فریم‌های کامل مستقیماً به نمای‌های پنجره تقسیم می‌شوند، فریم‌های کوچک تعداد خواندن‌ها را افزایش نمی‌دهند و تخصیص جداگانه‌ای هم صورت نمی‌گیرد.
- دروازهٔ پخش نسل‌ای با `Cell<u64>` نسل را ثبت می‌کند؛ منتظران ابتدا نسل را جایگزین و سپس ثبت می‌شوند، بنابراین تغییرات وضعیتی که بین بررسی و ثبت رخ می‌دهد، باعث از دست رفتن بیدارشدن نمی‌شود.
- هر انتظار یک گرهٔ مستقل در اختیار دارد؛ چندین انتظار که یک بیدارکنندهٔ وظیفهٔ مشترک استفاده می‌کنند، یکدیگر را بیدار یا لغو نمی‌کنند.
- تنها به `hio_buf`، `hio_sync` و `hio_trait` وابسته است و به انتقال یا حلقهٔ رویداد خاصی متصل نمی‌شود.

## استفاده

سه ماژول را می‌توان جداگانه وارد کرد. خواندن یک فریم:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx هر نوع انتقال AsyncReadRent است.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind، frame.flag، frame.id و frame.payload
}
```

رمزگشایی بلوک سرآیند درخواست:

```rust
use hio_h2::hpack::HpackDecoder;

// raw بلوک کامل سرآیند در LocalBuf است.
let mut dec = HpackDecoder::new();
// max_list_size همان header list size در بند ۶.۵.۲ RFC 9113 است.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name و field.val نمای‌هایی از LocalBuf هستند.
  }
}
```

رمزگذاری یک فیلد:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

انتظار برای تغییر وضعیت مشترک:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## رابط‌ها

- `frame`: `Frame` و `FrameReader`، `read_frame`، `read_frame_bounded`، `body_range`، `read_u32`، `frame_buf`، `head_buf`، `data_head`، `goaway_payload`، `setting_frame` و همچنین ثابت‌های نوع فریم، نشانگرها، کدهای خطا، شناسه‌های تنظیمات و اندازه‌ها.
- `head`: `PendingHead`، `HeadFragErr` و `MAX_EMPTY_FRAG`، با رعایت حدّ ماکزی‌موم بایتی و بودجهٔ فریم‌های خالی، بلوک‌های سرآیندِ گستردهٔ `CONTINUATION` را به‌صورت افزایشی به‌هم می‌پیوندند.
- `hpack`: `HpackEncoder`، `HpackDecoder`، `DecodedBlock`، `HpackField`، `HpackError`، `MAX_DYNAMIC_TABLE_SIZE` و `ENTRY_OVERHEAD`؛ بررسی توالی پایانی با `trailer_ok` انجام می‌شود. رمزگذاری و رمزگشایی هافمن از `hio_http_base` بازنشر می‌شوند: `huffman_encode`، `huffman_encode_into`، `huffman_len` و `huffman_decode`.
- `gate`: `Gate::new`، `ver`، `bump` و `wait`.
- `mux`: ماشینِ حالتِ چندراهی‌سازیِ اتصالِ مشترک میانِ مشتری و سرور (`conn::{Conn, Slot, Role, Fail}`)، پنجرهٔ دریافت و اندازه‌گیری اعتبار (`flow::{ConnFlow, StreamFlow}`)، فضای شناسهٔ جریان (`id::StreamId`)، صفِ فریم‌های خروجی (`out::{Out, MAX_PENDING_CTRL}`)، وظیفهٔ نوشتنِ دسته‌ای (`pump::{Writer, write_pump}`، با پشتیبانی از بازگشتِ خودکار و ترتیبی به `Unsupported`) و ارسالِ بدنهٔ کنترل‌شدهٔ جریان (`send::{Env, SendSlot, SendEnd, send_body}`).
