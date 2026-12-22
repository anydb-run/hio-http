[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![انگلیسی](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![چینی ساده‌شده](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

قرارداد مشترک کدگذاری محتوای HTTP برای کلاینت و سرور hio.

این بسته فقط مسئول سه وظیفه‌ای است که هر نقطه‌ی پایانی HTTP به آن‌ها نیاز دارد، اما بسته‌ی پروتکل خالص خطی نباید آن‌ها را بر عهده بگیرد: توکن‌های کدگذاری RFC 9110، سازگارساز `Accept-Encoding`، و Traitهای رمزگذاری/رمزگشایی بدون هیچ `dyn` همراه با پیاده‌سازی‌های Zstandard، Brotli و gzip. این بسته بالاتر از بسته‌های صرفاً گرامری و پایین‌تر از `hio_srv` و `hio_req` قرار دارد؛ بنابراین تجزیه‌ی صرفاً اسلایس‌های فیلد مجبور به واردکردن رمزگذاری/رمزگشایی فریم یا زمان‌اجرا نخواهد شد.

## ویژگی‌های اصلی

- `Encoding` نمایانگر `identity`، `zstd`، `br`، `gzip` و هر توکن دلخواه از نوع `Custom(&'static str)` است. برابری توکن‌های سفارشی بر اساس مقایسه‌ی بدون درنظرگرفتن بزرگی/کوچکی حرف در توکن‌های HTTP انجام می‌شود، اما با نسخه‌های داخلی برابر نخواهند بود.
- `parse_content_encoding_buf` با یک پیمایش، فهرست `Content-Encoding` را در بافر اختصاص‌داده‌شده‌ی فراخواننده (که روی پشته نیز می‌تواند باشد و تخصیصی ندارد) تجزیه می‌کند و توکن‌های نامعتبر، کدگذاری‌های ناشناخته و تعداد لایه‌هایی که از ظرفیت باقی‌مانده بیشترند را رد می‌کند؛ `parse_content_encoding_li` نیز ورودی مشابهی است که داده‌ها را به `Vec` می‌افزاید.
- `negotiate_accept_encoding` بند 12.5.3 از RFC 9110 را پیاده‌سازی می‌کند و تمام وضعیت‌ها روی پشته نگه داشته می‌شوند. کدگذاری‌های دقیق `*` را پوشش می‌دهند، `q=0` به‌صراحت رد می‌شود، `q` نامعتبر آن گزینه را کنار می‌گذارد و در صورت یکسان‌بودن وزن، گزینه‌ای که در `pref_li` سرور زودتر آمده است برنده می‌شود؛ `*` فقط مجوز می‌دهد و نتیجه همیشه یکی از عناصر فهرست ترجیحات خواهد بود.
- `Codec`، `OneShotEncoder`، `StreamEncoder` و `StreamDecoder` همگی به‌صورت ایستا تعیین و توزیع می‌شوند. `CodecChain` با استفاده از `NoCodec` به‌عنوان واحد پایانی، هر تعداد لایه را ترکیب می‌کند و نیازی به `Box<dyn ...>` ندارد.
- `DecodeLimit` پیش از ورود بایت‌های غیرقابل‌اعتماد به رمزگذار/رمزگشا، پنجره‌ی لغزان، خروجی تجمعی و تعداد لایه‌های تو در تو را محدود می‌کند.
- Zstandard از `mzstd` استفاده می‌کند و صراحتاً `window_log <= 23` (محدوده‌ی 8 MiB در RFC 9659 که Chrome 123+ و Firefox 126+ آن را اجباری کرده‌اند) را اعمال می‌کند و با `ZSTD_e_flush` تخلیه‌ی همگام را انجام می‌دهد.
- Brotli از `brotli` استفاده می‌کند و محدوده‌ی کیفیت آن `0..=11` و `lgwin <= 22` است؛ gzip و zlib مطابق RFC 1950 (یعنی `deflate`) از بک‌اند خالص Rustِ `zlib-rs` در `flate2` مشترک استفاده می‌کنند. رمزگذاری و رمزگشایی مستقیماً در ظرفیت هدف نوشته می‌شوند تا از کپی‌های اضافی جلوگیری شود؛ gzip همچنین از چندین عضو پشتیبانی می‌کند و اجازه می‌دهد همه‌ی اعضا از یک بودجه‌ی خروجی مشترک بهره ببرند.
- `default-features = false` هیچ بک‌اند فشرده‌سازی‌ای را لینک نمی‌کند. `zstd` و `br` را می‌توان بدون `std` ساخت؛ اما `gzip` و `deflate` مستلزم `std` هستند، زیرا `flate2` حالت `no_std` ندارد.

## استفاده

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

## رابط‌ها

- توکن‌های کدگذاری: `Encoding` (با `as_token`، `from_token`، `is_compress` و `priority`)، `is_token`، `is_tchar`، `trim_ows`، `parse_content_encoding_buf` و `parse_content_encoding_field_li` (که هر مقدار تکرارشده‌ی سرآیند را به‌ترتیب در یک بافر ادغام می‌کند).
- سازگاری: `negotiate_accept_encoding`، `negotiate_accept_encoding_owned` و `NEGOTIATE_MAX_PREF`.
- Traitهای رمزگذاری/رمزگشایی: `Codec`، `OneShotEncoder`، `StreamEncoder`، `StreamDecoder` و `DecodeStep`.
- ترکیب ایستا: `CodecStack`، `CodecChain`، `NoCodec`، `ChainEncoder`، `ChainDecoder`، `PassEncoder` و `PassDecoder`.
- محدودیت‌ها: `DecodeLimit`، `DEFAULT_MAX_WINDOW_BYTE`، `DEFAULT_MAX_OUTPUT_BYTE` و `DEFAULT_MAX_LAYER_CNT`.
- الگوریتم‌های داخلی (بر اساس فعال‌بودن ویژگی‌ها): `BuiltinCodec`، `BuiltinOneShot`، `BuiltinStream`، `BuiltinDecoder`، `DEFAULT_PREF_LI`، `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`، `br::{BrCfg, BrCodec}`، `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}` و `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (نیازمند فعال‌کردن ویژگی `deflate` و در فهرست سازگاری پیش‌فرض قرار ندارد).
- خطا: `CompressError`.
