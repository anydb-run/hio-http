[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ئىنگلىزچە](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![ئاددىيلاشتۇرۇلغان خەنزۇچە](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio كلىيېنت تەرەپ بىلەن مۇلازىمېتىر تەرەپ ئورتاق ئىشلىتىدىغان HTTP مەزمۇن كودلاش كېلىشىمى.

بۇ بوغچە پەقەت ھەر بىر HTTP ئۇچ نۇقتىسىغا زۆرۈر، ئەمما ساپ سىم پروتوكولى بوغچىسى ئۈستىگە ئېلىشقا تېگىشلىك بولمىغان ئۈچ ئىشنى ئۈستىگە ئالىدۇ: RFC 9110 كودلاش tokenى، `Accept-Encoding` كېلىشىمچىسى، ھەمدە `dyn` ئىشلەتمەيدىغان كودلاش-يېشىش Traitى ۋە Zstandard، Brotli، gzip ئەمەلگە ئاشۇرۇشلىرى. ئۇ ساپ گرامماتىكا بوغچىسىنىڭ ئۈستىدە، `hio_srv` بىلەن `hio_req`نىڭ ئاستىدا ئورۇنلاشقان؛ شۇڭا مەيدان كېسەكلىرىن

## ئاساسلىق ئالاھىدىلىكلىرى

- `Encoding` بولسا `identity`، `zstd`، `br`، `gzip` ۋە ھەر قانداق `Custom(&'static str)` tokenىنى ئىپادىلەيدۇ. ئۆزگەرتىلگەن tokenلارنىڭ تەڭلىكى HTTP tokenىنىڭ چوڭ-كىچىك ھەرپىگە نىسبەتەن سەزگۈر بولمىغان سېلىشتۇرۇش قائىدىسى بويىچە سېلىشتۇرۇلىدۇ، ئەمما ئۇلار ئىچكى قۇرۇلما ۋارىيانتلىرى بىلەن تەڭ كەلمەيدۇ.
- `parse_content_encoding_buf` بىر قېتىملىق ئايلىنىش ئارقىلىق `Content-Encoding` تىزىملىكىنى چاقىرغۇچىنىڭ ئۆز بوفېرىغا (يىلپىز ئۈستىدىكى بوفېر يېتەرلىك، ھېچقانداق ئاجرىتىش كەم) تەھلىل قىلىدۇ؛ token بولمىغانلارنى، نامەلۇم كودلاشلارنى ۋە قالغان سىغىمدىن ئېشىپ كېتىدىغان قەۋەت سانىنى رەت قىلىدۇ؛ `parse_content_encoding_li` بولسا ئوخشاش ئىقتىدارغا ئىگە بولۇپ، نەتىجىنى `Vec`كە قوشىدۇ.
- `negotiate_accept_encoding` RFC 9110 §12.5.3نى ئەمەلگە ئاشۇرىدۇ، بارلىق ھالەتلەر يىلپىز ئۈستىدە ساقلىنىدۇ. ئېنىق كودلاشلار `*`نى قاپلايدۇ، `q=0` ئېنىق ھالدا رەت قىلىنىدۇ، بىنورمال `q` بولسا مۇناسىۋەتلىك تۈرنى ئاتلاپ ئۆتىدۇ؛ ئوخشاش ئېغىرلىقتىكىلەردە مۇلازىمېتىر تەرەپنىڭ `pref_li` تەرتىپى بويىچە غەلىبە قىلىنىدۇ؛ `*` پەقەت ھوقۇق بېرىدۇ، نەتىجە ھەمىشە ئالدىن تاللانغان تىزىملىكتىكى بىر ئېلېمېنت بولىدۇ.
- `Codec`، `OneShotEncoder`، `StreamEncoder` ۋە `StreamDecoder`نىڭ ھەممىسى ستاتىك ھالدا تارقاتىلىدۇ. `CodecChain` ئاخىرقى بىرلىك سۈپىتىدە `NoCodec`نى ئىشلىتىپ ھەر قانداق قەۋەتنى بىرلەشتۈرىدۇ، `Box<dyn ...>`گە ھاجەت يوق.
- `DecodeLimit` ئىشەنچلىك بولمىغان بايتلار كودلاش-ئېچىش ئالەتكىرىگە كىرىشتىن بۇرۇن سىيرىلما دېرىۋازا، جەمئىي چىقىرىش ۋە قوشۇلما قەۋەت سانىنى چەكلەيدۇ.
- Zstandard ئۈچۈن `mzstd` ئىشلىتىلىدۇ، `window_log <= 23` ئېنىق يېزىلىدۇ (RFC 9659دىكى 8 MiB چەك بولۇپ، Chrome 123+ ۋە Firefox 126+ بۇنى مەجبۇرىي ئەمەلگە ئاشۇرىدۇ)؛ شۇنداقلا `ZSTD_e_flush` ئارقىلىق سىنخرون يېڭىلاش ئىلگىرى سۈرۈلىدۇ.
- Brotli ئۈچۈن `brotli` ئىشلىتىلىدۇ، quality دائىرىسى `0..=11`، `lgwin <= 22`؛ gzip بىلەن RFC 1950 zlib（`deflate`）ئوخشاش `flate2`نىڭ ساپ Rust `zlib-rs` ئارقا ئۇچىنى ئىشلىتىدۇ. كودلاش-ئېچىش نەتىجىسى بىۋاسىتە نىشان سىغىمىغا يېزىلىپ، زۆرۈر بولمىغان كۆچۈرۈشتىن ساقلىنىلىدۇ؛ gzip كۆپ ئەزا قوللايدۇ ۋە بارلىق ئەزالارنىڭ ئوخشاش چىقىرىش مەبلەغىنى ئورتاق ئىشلىتىشىگە يول قويىدۇ.
- `default-features = false` بولغاندا ھېچقانداق سىقىش ئارقا ئۇچى باغلانمايدۇ. `zstd` ۋە `br`نى `std` بولمىغان مۇھىتتا قۇرغىلى بولىدۇ؛ `gzip` ۋە `deflate` بولسا `std`نى ئۆز ئىچىگە ئالىدۇ، چۈنكى `flate2`نىڭ `no_std` ھالىتى يوق.

## ئىشلىتىش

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

## ئارايۈزلىرى

- كودلاش tokenى: `Encoding`（`as_token`، `from_token`، `is_compress`، `priority`），`is_token`، `is_tchar`، `trim_ows`، `parse_content_encoding_buf`، `parse_content_encoding_field_li`（قايتا-قايتا كۆرۈلگەن ھەر بىر مەيدان قىممىتىنى ئۇنىڭ ئۆز بوفېرىغا تەدرىجىي بىرلەشتۈرىدۇ）.
- كېلىشىم: `negotiate_accept_encoding`، `negotiate_accept_encoding_owned`، `NEGOTIATE_MAX_PREF`.
- كودلاش-ئېچىش Traitى: `Codec`، `OneShotEncoder`، `StreamEncoder`، `StreamDecoder`، `DecodeStep`.
- ستاتىك بىرلەشتۈرۈش: `CodecStack`، `CodecChain`، `NoCodec`، `ChainEncoder`، `ChainDecoder`، `PassEncoder`، `PassDecoder`.
- چەكلىمە: `DecodeLimit`، `DEFAULT_MAX_WINDOW_BYTE`، `DEFAULT_MAX_OUTPUT_BYTE`، `DEFAULT_MAX_LAYER_CNT`.
- ئىچكى قۇرۇلما ئالگورىزىملىرى（خۇسۇسىيەت قوشۇقلىرىغا قاراپ）: `BuiltinCodec`، `BuiltinOneShot`، `BuiltinStream`، `BuiltinDecoder`، `DEFAULT_PREF_LI`، `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`، `br::{BrCfg, BrCodec}`، `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`، `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}`（`deflate` خۇسۇسىيىتىنى قوشۇش كېرەك، ئالدىن تاللانغان كېلىشىم تىزىملىكىگە كىرگۈزۈلمەيدۇ）.
- خاتالىق: `CompressError`.
