[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ئینگلیزی](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![چینی سادە](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

پەیمانی کۆدکردنی ناوەڕۆکی HTTP کە کڕیار و سێرڤەری hio هاوبەشی پێدەکەن.

ئەم پاکێجە تەنها بەرپرسیارە لە سێ کار کە هەر خاڵێکی HTTP پێویستی پێی هەیە، بەڵام پاکێجێکی تەنها پڕۆتۆکۆلی هێڵی نایێت هەڵی بگرێت: تۆکەنی کۆدکردنی RFC 9110، هاوکاریکەری `Accept-Encoding`، و هەروەها Traitی کۆدکردن و کۆدشکێنانی بێ `dyn` لەگەڵ جێبەجێکردنەکانی Zstandard، Brotli و gzip. ئەم پاکێجە لەسەر پاکێجی تەنها ڕێکخستن و لەژێر `hio_srv` و `hio_req` دایە؛ بۆیە شیکردنەوەی تەنها سلایسی مەیدان ناچار ناکات کۆدکردن و کۆدشکێنانی فریم یان ڕان‌تایم هێنرێتە ناو پڕۆژەکە.

## تایبەتمەندی سەرەکی

- `Encoding` نوێنەرایەتی `identity`، `zstd`، `br`، `gzip` و هەر تۆکەنی `Custom(&'static str)`ێک دەکات. یەکسانیی تۆکەنی خۆساز بەپێی بەراوردی ناسەپێوە بە گەورە و بچووکای تۆکەنی HTTP دیاری دەکرێت، بەڵام لەگەڵ جۆرە ناوخۆییەکان یەکسان نابێت.
- `parse_content_encoding_buf` بە یەک پەڕینەوە لیستی `Content-Encoding` شیکاری دەکات و لەناو کاشەی خاوەنی بانگکەر دایە (تەنها کاشەی ستەک بەسە، بێ هیچ تەرخانکردنێک)، تۆکەنی نادروست، کۆدکردنی نەناسراو و ژمارەی چینی زیاتر لە توانای ماوە ڕەت دەکاتەوە؛ `parse_content_encoding_li` هەمان خاڵی دەستپێکە، بەڵام داتاکان زیاد بە `Vec` دەکات.
- `negotiate_accept_encoding` RFC 9110 §12.5.3 جێبەجێ دەکات و هەموو دۆخەکان لەسەر ستەک هەڵدەگیرێن. کۆدکردنی ورد `*` دادەگرێت، `q=0` بە ڕوونی ڕەت دەکاتەوە، `q`ی نادروست ئەو ماددەیە دەبازێت، و لە یەکسانیی کێشدا بەپێی ڕیزبەندی `pref_li`ی سێرڤەر سەرکەوتوو دەبێت؛ `*` تەنها مافی بەکارهێنان دەبەخشێت و ئەنجام هەمیشە یەکێک لە توخمەکانی لیستی پەسەندە.
- `Codec`، `OneShotEncoder`، `StreamEncoder` و `StreamDecoder` هەموویان بە شێوەی ستاتیکی دابەش دەکرێن. `CodecChain` بە `NoCodec` وەک یەکەی کۆتایی هەر چینیەکی دیسک دەبەستێت، بێ پێویست بە `Box<dyn ...>`.
- `DecodeLimit` پێش ئەوەی بایتی متمانەپێنە بە ناو کۆدکەردا بچێت، سنووری پەنجەرەی لیسکەر، دەرئەنجامی کۆکراو و ژمارەی چینی ناوداخل دیاری دەکات.
- Zstandard بە `mzstd` جێبەجێ دەکرێت و بە ڕوونی `window_log <= 23` دەنووسێت (سنووری 8 MiBی RFC 9659، لە Chrome 123+ و Firefox 126+دا زۆرەملێیە)، و بە `ZSTD_e_flush` نوێکردنەوەی هاوکات بەڕێوە دەبات.
- Brotli بە `brotli` جێبەجێ دەکرێت، مەودای qualityی `0..=11` و `lgwin <= 22`؛ gzip و zlibی RFC 1950 (`deflate`) هەردووکیان backendی `zlib-rs`ی تەنها Rustی `flate2` هاوبەش دەکەن. کۆدکردن و کۆدشکێنان ڕاستەوخۆ لەناو توانای ئامانجدا ئەنجام دەدرێن بۆ دوورکەوتنەوە لە کۆپیکردنی زیادە؛ gzip پشتگیری چەند مێمبەر دەکات و هەموو مێمبەرەکان هاوبەشی هەمان بودجەی دەرئەنجام دەکەن.
- `default-features = false` هیچ backendێکی پەستاندن بەستەر ناکات. `zstd` و `br` دەتوانن بێ `std` دروست بکرێن؛ `gzip` و `deflate` پێویستیان بە `std` هەیە، چونکە `flate2` دۆخی `no_std`ی نییە.

## بەکارهێنان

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

## ڕووکار

- تۆکەنی کۆدکردن: `Encoding`（`as_token`، `from_token`، `is_compress`، `priority`），`is_token`، `is_tchar`، `trim_ows`، `parse_content_encoding_buf`، `parse_content_encoding_field_li`（هەر بەها مەیدانییەکی دووبارەبوو یەک بە یەک لەناو هەمان کاشەدا یەک دەخاتەوە）.
- هاوکاریکردن: `negotiate_accept_encoding`، `negotiate_accept_encoding_owned`، `NEGOTIATE_MAX_PREF`.
- Traitی کۆدکردن و کۆدشکێنان: `Codec`، `OneShotEncoder`، `StreamEncoder`، `StreamDecoder`، `DecodeStep`.
- پێکەوەبەستنی ستاتیکی: `CodecStack`، `CodecChain`، `NoCodec`، `ChainEncoder`، `ChainDecoder`، `PassEncoder`، `PassDecoder`.
- سنوورەکان: `DecodeLimit`، `DEFAULT_MAX_WINDOW_BYTE`، `DEFAULT_MAX_OUTPUT_BYTE`، `DEFAULT_MAX_LAYER_CNT`.
- ئەلگۆریتمە ناوخۆییەکان (بەپێی چالاککردنی تایبەتمەندی): `BuiltinCodec`، `BuiltinOneShot`، `BuiltinStream`، `BuiltinDecoder`، `DEFAULT_PREF_LI`، `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`، `br::{BrCfg, BrCodec}`، `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`، `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (پێویستی بە چالاککردنی تایبەتمەندیی `deflate` هەیە و بە لیستی هاوکاریی بنەڕەتی زیاد ناکرێت).
- هەڵە: `CompressError`.
