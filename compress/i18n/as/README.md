[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ইংৰাজী](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![সৰলীকৃত চীনা](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio ক্লায়েণ্ট আৰু ছাৰ্ভাৰে উভয়েই ব্যৱহাৰ কৰা HTTP কন্টেণ্ট এনকোডিং চুক্তি।

এই পেকেজটোৱে কেৱল তিনিটা কামৰ দায়িত্ব লয়, যিবোৰ প্ৰতিটো HTTP এণ্ডপইণ্টৰ বাবে প্ৰয়োজনীয় কিন্তু শুদ্ধ লাইন-প্ৰ'ট'কল পেকেজে বহন কৰা উচিত নহয়: RFC 9110 এনকোডিং টোকেন, `Accept-Encoding` নেগ'চিয়েটৰ, আৰু শূন্য `dyn`-যুক্ত এনক'ড/ডিক'ড Trait তথা Zstandard, Brotli, gzip কাৰ্যান্বয়ন। ই শুদ্ধ ব্যাকৰণ পেকেজৰ ওপৰত আৰু `hio_srv` তথা `hio_req`-ৰ তলত অৱস্থিত; সেয়েহে কেৱল ফিল্ড পাৰ্স কৰা স্লাইচে ফ্ৰেম এনক'ড/ডিক'ড বা ৰানটাইম বাধ্যতামূলকভাৱে অন্তৰ্ভুক্ত কৰিব নালাগে।

## মূল বৈশিষ্ট্যসমূহ

- `Encoding`-এ `identity`, `zstd`, `br`, `gzip` আৰু যিকোনো `Custom(&'static str)` টোকেন সূচায়। কাষ্টম টোকেনৰ সমতা HTTP টোকেনৰ কেছ-অনসেন্চিটিভ তুলনা অনুসৰি নিৰ্ধাৰণ কৰা হয়, কিন্তু সেইবোৰ অন্তৰ্নিহিত ভেৰিয়েণ্টৰ সৈতে সমান নহয়।
- `parse_content_encoding_buf`-এ একেবাৰে এটা ট্ৰেভাৰ্ছলত `Content-Encoding` তালিকা পাৰ্স কৰি কলাৰ-পক্ষৰ নিজা বাফাৰলৈ (ষ্টেকতেই চলিব, শূন্য এল'কেচন) সংৰক্ষণ কৰে; ই অ-টোকেন, অজ্ঞাত এনকোডিং আৰু বাকী ক্ষমতাতকৈ অধিক স্তৰ প্ৰত্যাখ্যান কৰে। `parse_content_encoding_li` হৈছে `Vec`-লৈ যোগ কৰা একেধৰণৰ এণ্ট্ৰি পইণ্ট।
- `negotiate_accept_encoding`-এ RFC 9110 §12.5.3 কাৰ্যান্বয়ন কৰে আৰু সমগ্ৰ স্থিতি ষ্টেকতেই ৰাখে। নিৰ্দিষ্ট এনকোডিংবোৰে `*`-ক সম্পূৰ্ণ কভাৰ কৰে, `q=0` স্পষ্টভাৱে প্ৰত্যাখ্যান কৰে, বেধ্য `q` থকা আইটেমবোৰ বাদ দিয়ে, আৰু একে ওজনৰ ক্ষেত্ৰত ছাৰ্ভাৰৰ `pref_li`-ৰ ক্ৰম অনুসৰি ফল দিয়ে; `*`-ক কেৱল অধিকাৰ প্ৰদান কৰা হয় আৰু ফলাফল সদায় পছন্দৰ তালিকাৰ কোনো এটা উপাদান হয়।
- `Codec`, `OneShotEncoder`, `StreamEncoder` আৰু `StreamDecoder` সকলোৱে ষ্টেটিক ডিছপেচ ব্যৱহাৰ কৰে। `CodecChain`-এ `NoCodec`-ক অন্তিম ইউনিট হিচাপে লৈ যিকোনো স্তৰ সংযোজন কৰে; `Box<dyn ...>`-ৰ প্ৰয়োজন নহয়।
- `DecodeLimit`-এ অবিশ্বাসযোগ্য বাইট এনক'ড/ডিক'ডাৰত প্ৰৱেশ কৰাৰ আগতে স্লাইডিং উইণ্ড', সঞ্চিত আউটপুট আৰু নেষ্টেড স্তৰৰ সংখ্যা সীমিত কৰে।
- Zstandard-এ `mzstd` ব্যৱহাৰ কৰে আৰু স্পষ্টভাৱে `window_log <= 23` লিখে (RFC 9659-ৰ 8 MiB সৰ্বোচ্চ সীমা; Chrome 123+ আৰু Firefox 126+-এ ইয়াক বাধ্যতামূলক কৰে), লগতে `ZSTD_e_flush`-ৰ জৰিয়তে সিঙ্ক্ৰনাছ ফ্লাছ চালু কৰে।
- Brotli-এ `brotli` ব্যৱহাৰ কৰে, য'ত quality-ৰ পৰিসৰ `0..=11` আৰু `lgwin <= 22`। gzip আৰু RFC 1950 zlib (`deflate`)-এ `flate2`-ৰ শুদ্ধ Rust `zlib-rs` বেকএণ্ড উভয়েই ব্যৱহাৰ কৰে; এনক'ড/ডিক'ড পোনপটীয়াকৈ লক্ষ্য ক্ষমতালৈ লিখি অপ্ৰয়োজনীয় কপি পৰিহাৰ কৰা হয়। ইয়াৰ ভিতৰত gzip-এ একাধিক মেম্বাৰ সমৰ্থন কৰে আৰু সকলো মেম্বাৰক একেটা আউটপুট বাজেট ভাগ কৰায়।
- `default-features = false`-এ কোনো কম্প্ৰেছন বেকএণ্ড লিংক নকৰে। `zstd` আৰু `br`-ক `std`-বিহীন অৱস্থাত বিল্ড কৰিব পাৰি; `gzip` আৰু `deflate`-এ `std` অন্তৰ্ভুক্ত কৰে, কাৰণ `flate2`-ৰ `no_std` মোড নাই।

## ব্যৱহাৰ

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

## ইণ্টাৰফেচ

- এনকোডিং টোকেন: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (পুনৰাবৃত্ত প্ৰতিটো ফিল্ড-মান একে বাফাৰত ক্ৰমানুসৰি একত্ৰিত কৰে)।
- নেগ'চিয়েচন: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`।
- এনক'ড/ডিক'ড Trait: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`।
- ষ্টেটিক সংযোজন: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`।
- সীমা: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`।
- অন্তৰ্নিহিত এলগৰিদম (ফিচাৰ সুইচ অনুসৰি): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` ফিচাৰ সক্ৰিয় কৰিব লাগিব; ডিফ'ল্ট নেগ'চিয়েচন তালিকাত অন্তৰ্ভুক্ত নহয়)।
- ত্ৰুটি: `CompressError`।
