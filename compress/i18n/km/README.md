[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![អង់គ្លេស](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![ចិនសាមញ្ញ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

កិច្ចសន្យា content encoding HTTP ដែលអតិថិជន hio និងម្ចាស់ម៉ាស៊ីនប្រើរួមគ្នា។

ម៉ូឌុលនេះទទួលខុសត្រូវត្រឹមតែរឿងបីដែលគ្រប់ HTTP endpoint ត្រូវការ ប៉ុន្តែម៉ូឌុល wire protocol លំនាំត្រង់មិនគួរទទួលផ្ទុកទេ៖ token កូដ RFC 9110, `Accept-Encoding` negotiator, ព្រា Trait codec ដោយស្តារ `dyn` រលាវ ព្រា Zstandard, Brotli, gzip អនុវត្ត។ វាស្ថិតនៅលើម៉ូឌុល grammar លំនាំត្រង់ និងនៅក្រោម `hio_srv` ព្រា `hio_req`, ដូច្នេះ slice ដែលត្រឹមតែវិភាគវាលមិនត្រូវបានបង្ខំឱ្យនាំបញ្ចូល frame codec ឬ runtime ទេ។

## លក្ខណៈសំខាន់

- `Encoding` តំណាងឱ្យ `identity`, `zstd`, `br`, `gzip` ព្រា token `Custom(&'static str)` ណាមួយ។ ភាពស្មើគ្នានៃ token កំណត់ខ្លួនប្រៀបធៀប case-insensitive តាម HTTP token ប៉ុន្តែមិនស្មើគ្នាជាមួយ variant កំណត់ខ្លួនទេ។
- `parse_content_encoding_buf` វិភាគបញ្ជី `Content-Encoding` មួយដងទៅ buffer របស់អ្នកហៅ (នៅ stack ក៏គ្រប់, រលាវ allocation), បដិសេធដរូបណាដែលមិនមែន token, កូដមិនស្គាល់ ព្រា ដង់ដែលលើសពីសមត្ថភាពដែលនៅសល់; `parse_content_encoding_li` ជាកំពូលបញ្ចូលដូចគ្នាដែលបន្ថែមទៅ `Vec`។
- `negotiate_accept_encoding` អនុវត្ត RFC 9110 §12.5.3, ស្ថានភាពទាំងអស់នៅ stack។ កូដជាក់លាក់គ្របដណ្តប់ `*`, `q=0` បដិសេធក្នាច្បាស់, `q` មិនស្តង់ លំបិតចំណុចនោះ, ទម្ងន់ដូចគ្នាឈ្នះតាមលំដាប់ `pref_li` របស់ម្ចាស់ម៉ាស៊ីន; `*` ត្រឹមតែផ្តល់ទម្ងន់, លទ្ធផលជានិច្ចជាធាតុនៅក្នុង preference list។
- `Codec`, `OneShotEncoder`, `StreamEncoder` ព្រា `StreamDecoder` ទាំងអស់ static dispatch។ `CodecChain` ប្រើ `NoCodec` ជាឯកតាបញ្ចប់ រៀបចំដង់ណាមួយ មិនត្រូវការ `Box<dyn ...>` ទេ។
- `DecodeLimit` កំណត់ sliding window, ការបញ្ចេញសាច់ដើម ព្រា ចំនួនដង់ nesting មុនពេល byte មិនជឿទុកចិត្តចូល codec។
- Zstandard ប្រើ `mzstd`, រស្មើដាក់ `window_log <= 23` (កំណត់ 8 MiB របស់ RFC 9659, Chrome 123+ និង Firefox 126+ អនុវត្ត), ព្រាប្រើ `ZSTD_e_flush` ជំរុញ sync flush។
- Brotli ប្រើ `brotli`, quality ចន្លោះ `0..=11`, `lgwin <= 22`; gzip និង RFC 1950 zlib (`deflate`) ប្រើរួម pure Rust `zlib-rs` backend របស់ `flate2`, codec សរសេរផ្ទាល់ទៅ target capacity ជៀសវាង copy លើស, ដែល gzip គាំទ្រ multi-member ហើយឱ្យ member ទាំងអស់ចែករំលែក output budget ដូចគ្នា។
- `default-features = false` មិន link backend ឆក់ណាមួយទេ។ `zstd` ព្រា `br` អាច build បានដោយគ្មាន `std`; `gzip` ព្រា `deflate` តម្រូវឱ្យមាន `std` ព្រោះ `flate2` គ្មាន `no_std` mode។

## ការប្រើប្រាស់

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

## ចំណងតភ្ជាប់

- កូដ token៖ `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (រួបរួមតម្លៃ header នីមួយៗដែលខ្វះ បន្តបន្ទាប់គ្នា ទៅ buffer ដូចគ្នា)។
- ពិធីបញ្ចាស៖ `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`។
- Trait codec៖ `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`។
- ការរៀបចំ static៖ `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`។
- កំណត់៖ `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`។
- វិធីសាស្ត្រកំណត់ខ្លួន (តាម feature flag)៖ `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (ត្រូវ enable feature `deflate`, មិនបញ្ចូលក្នុង default negotiation list)។
- ចម្លើយមិនជោគជ័យ៖ `CompressError`។
