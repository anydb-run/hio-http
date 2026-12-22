[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![انگریزی](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![سادہ چینی](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio کلائنٹ اور سرور کے درمیان مشترک HTTP مواد کی انکوڈنگ کا معاہدہ۔

یہ پیکج صرف ان تین امور کی ذمہ داری لیتا ہے جن کی ہر HTTP اینڈ پوائنٹ کو ضرورت ہوتی ہے، مگر خالص لائن پروٹوکول پیکج کو نہیں اٹھانی چاہیے: RFC 9110 انکوڈنگ ٹوکن، `Accept-Encoding` مذاکراتی نظام، اور بغیر کسی `dyn` کے انکوڈ/ڈیکوڈ ٹریٹس کے ساتھ Zstandard، Brotli اور gzip کے نفاذ۔ یہ خالص گرامر پیکج کے اوپر اور `hio_srv` و `hio_req` کے نیچے واقع ہے، اس لیے جو اسلائس صرف فیلڈز پارس کرتی ہیں انہیں فریم انکوڈنگ/ڈیکوڈنگ یا رن ٹائم لازماً شامل نہیں کرنا پڑتا۔

## بنیسی خصوصیات

- `Encoding` سے مراد `identity`، `zstd`، `br`، `gzip` اور کوئی بھی `Custom(&'static str)` ٹوکن ہے۔ حسبِ ضرورت ٹوکنوں کی مساوات HTTP ٹوکن کی کیس-انسینسوٹیٹوٹیوٹی اصول کے مطابق طے ہوتی ہے، تاہم وہ اندرونی طور پر شامل اقسام کے برابر نہیں ہوں گے۔
- `parse_content_encoding_buf` ایک ہی عبور میں `Content-Encoding` فہرست کو کال کرنے والے کے اپنے بفر (جو اسٹیک پر بھی رکھا جا سکتا ہے، بغیر کسی الاؤیشن کے) میں پارس کرتا ہے؛ غیر ٹوکن، نامعلوم انکوڈنگز اور باقی گنجائش سے زیادہ تہوں کو مسترد کرتا ہے۔ `parse_content_encoding_li` بھی یہی کام کرتا ہے، مگر نتائج کو `Vec` میں شامل کرتا ہے۔
- `negotiate_accept_encoding`، RFC 9110 کے حصہ 12.5.3 کو نافذ کرتا ہے اور تمام حالتیں اسٹیک پر رہتی ہیں۔ عین مطابق انکوڈنگز `*` کو بھی کور کرتی ہیں، `q=0` کو صراحتاً مسترد کیا جاتا ہے، غیر قانونی `q` والی اقسام کو نظرانداز کیا جاتا ہے، اور یکساں وزن رکھنے والی اقسام میں سرور کی `pref_li` ترتیب کے مطابق فاتح منتخب ہوتی ہے؛ `*` کو صرف اختیار دیا جاتا ہے، اس لیے نتیجہ ہمیشہ ترجیحی فہرست کے کسی عنصر ہی سے بنتا ہے۔
- `Codec`، `OneShotEncoder`، `StreamEncoder` اور `StreamDecoder` سبھی اسٹیٹک ڈسپیچ کے ذریعے چلتے ہیں۔ `CodecChain`، `NoCodec` کو اختتامی اکائی بناتے ہوئے کسی بھی تعداد میں تہوں کو جوڑتا ہے، اس لیے `Box<dyn ...>` کی ضرورت نہیں۔
- `DecodeLimit` ناقابلِ اعتماد بائٹس کے ڈیکوڈر میں داخل ہونے سے پہلے سلِڈنگ ونڈو، مجموعی آؤٹ پٹ اور نیسٹڈ تہوں کی تعداد پر حد عائد کرتا ہے۔
- Zstandard کے لیے `mzstd` استعمال کیا جاتا ہے، اور `window_log <= 23` صراحتاً مقرر کیا جاتا ہے (RFC 9659 کی 8 MiB حد، جسے Chrome 123+ اور Firefox 126+ لازماً نافذ کرتے ہیں)؛ نیز `ZSTD_e_flush` کے ذریعے ہم وقت رِفریش کو چلایا جاتا ہے۔
- Brotli کے لیے `brotli` استعمال ہوتا ہے، جس کی کوالٹی کی حد `0..=11` اور `lgwin <= 22` ہے۔ gzip اور RFC 1950 zlib (`deflate`) دونوں `flate2` کے خالص Rust بیک اینڈ `zlib-rs` کو مشترکہ طور پر استعمال کرتے ہیں۔ انکوڈنگ اور ڈیکوڈنگ براہِ راست مقصد گنجائش میں ہوتی ہے تاکہ غیر ضروری نقل سے بچا جا سکے؛ gzip متعدد ممبرز کی حمایت کرتا ہے اور تمام ممبرز کو ایک ہی آؤٹ پٹ بجٹ بانٹنے دیتا ہے۔
- `default-features = false` کسی بھی کمپریشن بیک اینڈ کو لنک نہیں کرتا۔ `zstd` اور `br` کو `std` کے بغیر بھی بنایا جا سکتا ہے؛ `gzip` اور `deflate` کے ساتھ `std` شامل ہوتا ہے، کیونکہ `flate2` کا `no_std` موڈ موجود نہیں۔

## استعمال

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

## انٹرفیس

- انکوڈنگ ٹوکن: `Encoding` (`as_token`، `from_token`، `is_compress`، `priority`)، `is_token`، `is_tchar`، `trim_ows`، `parse_content_encoding_buf`، `parse_content_encoding_field_li` (جو بار بار آنے والے ہر فیلڈ ویلیو کو یکے بعد دیگرے ایک ہی بفر میں ضم کرتا ہے)۔
- مذاکرات: `negotiate_accept_encoding`، `negotiate_accept_encoding_owned`، `NEGOTIATE_MAX_PREF`۔
- انکوڈ/ڈیکوڈ ٹریٹس: `Codec`، `OneShotEncoder`، `StreamEncoder`، `StreamDecoder`، `DecodeStep`۔
- اسٹیٹک ترکیبیں: `CodecStack`، `CodecChain`، `NoCodec`، `ChainEncoder`، `ChainDecoder`، `PassEncoder`، `PassDecoder`۔
- حدود: `DecodeLimit`، `DEFAULT_MAX_WINDOW_BYTE`، `DEFAULT_MAX_OUTPUT_BYTE`، `DEFAULT_MAX_LAYER_CNT`۔
- اندرونی الگورتھمز (فیچر سوئچز کے مطابق): `BuiltinCodec`، `BuiltinOneShot`، `BuiltinStream`، `BuiltinDecoder`، `DEFAULT_PREF_LI`، `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`، `br::{BrCfg, BrCodec}`، `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`، `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (اس کے لیے `deflate` فیچر فعال کرنا ضروری ہے، اور یہ ڈیفالٹ مذاکراتی فہرست میں شامل نہیں ہوتا)۔
- خطا: `CompressError`۔
