[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ইংরেজি](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![সরল চাইনিজ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio ক্লায়েন্ট ও সার্ভারের সাধারণ HTTP কনটেন্ট এনকোডিং চুক্তি।

এই প্যাকেজ শুধুমাত্র তিনটি কাজের দায়িত্ব পালন করে যা প্রতিটি HTTP এন্ডপয়েন্টে প্রয়োজন কিন্তু বিশুদ্ধ ব্যাংকরণ প্যাকেজের বহন করা উচিত নয়: RFC 9110 এনকোডিং টোকেন, `Accept-Encoding` ন্যাগোসিয়েটর, এবং শূন্য `dyn`-এর এনকোড-ডিকোড ট্রেট ও Zstandard, Brotli, gzip ইমপ্লিমেন্টেশন। এটি বিশুদ্ধ ব্যাংকরণ প্যাকেজের উপরে এবং `hio_srv` ও `hio_req`-এর নিচে অবস্থিত, তাই শুধুমাত্র ফিল্ডের স্লাইস বিশ্লেষণ করলে ফ্রেম এনকোড-ডিকোড বা রানটাইম বাধ্যতামূলকভাবে প্রবর্তিত হবে না।

## মূল বৈশিষ্ট্য

- `Encoding` `identity`, `zstd`, `br`, `gzip` এবং যেকোনো `Custom(&'static str)` টোকেনের প্রতিনিধিত্ব করে। কাস্টম টোকেনের সমানত্ব HTTP টোকেনের ক্ষেত্র-অসংবেদনশীল তুলনার মাধ্যমে সম্পন্ন হয়, কিন্তু এটি বিল্ট-ইন ভ্যারিয়েন্টের সমান হবে না।
- `parse_content_encoding_buf` একক পাসে `Content-Encoding` তালিকা কলকারীর নিজস্ব বফারে (স্ট্যাকেই, শূন্য বরাদ্দ) বিশ্লেষণ করে এবং অ-টোকেন, অজানা এনকোডিং ও অবশিষ্ট ক্ষমতার চেয়ে বেশি স্তরের সংখ্যা প্রত্যাখ্যান করে; `parse_content_encoding_li` হল `Vec`-এ সংযোজনের জন্য একই প্রবেশদ্বার।
- `negotiate_accept_encoding` RFC 9110 §12.5.3 বাস্তবায়ন করে, অবস্থার সবকিছু স্ট্যাকে। নির্দিষ্ট এনকোডিং `*`-এর উপর প্রাধান্য পায়, `q=0` স্পষ্টভাবে প্রত্যাখ্যান করে, অবৈধ `q`-এর জন্য সেই আইটেমটি স্কিপ করা হয়, সমান ওজনে সার্ভারের `pref_li` ক্রম অনুযায়ী জয়ী হয়; `*` শুধুমাত্র ওজন প্রদান করে, ফলাফল সর্বদা পছন্দের তালিকার উপাদান।
- `Codec`, `OneShotEncoder`, `StreamEncoder` এবং `StreamDecoder` সম্পূর্ণ স্ট্যাটিক ডিসপ্যাচ। `CodecChain` `NoCodec`-কে সমাপ্তি ইউনিট হিসেবে ব্যবহার করে যেকোনো সংখ্যক স্তর একত্র করে, `Box<dyn ...>`-এর প্রয়োজন নেই।
- `DecodeLimit` অবিশ্বস্ত বাইট এনকোডার-ডিকোডারে প্রবেশের আগে স্লাইডিং উইন্ডো, সঞ্চয়িত আউটপুট ও নিস্তার স্তরের সংখ্যা সীমাবদ্ধ করে।
- Zstandard `mzstd` ব্যবহার করে, স্পষ্টভাবে `window_log <= 23` নির্দিষ্ট করে (RFC 9659-এর 8 MiB সীমা, Chrome 123+ ও Firefox 126+ বাধ্যতামূলক), এবং `ZSTD_e_flush` দ্বারা সিঙ্ক্রোনাস ফ্ল্যাশ পরিচালিত করে।
- Brotli-এ `brotli` ব্যবহার করা হয়, quality-এর পরিসর `0..=11`, `lgwin <= 22`; gzip এবং RFC 1950 zlib-এর (`deflate`) ক্ষেত্রে `flate2`-এর পিইর Rust `zlib-rs` ব্যাকএন্ডটি সর্বাংশে ব্যবহৃত হয়, যা কোডিং-ডিকোডিং সরাসরি লক্ষ্য ক্ষমতায় লিখে অতিরিক্ত কপি এড়াতে দেয়; এর মধ্যে gzip একাধিক সদস্য সমর্থন করে এবং সব সদস্য একই আউটপুট বাজেট ভাগ করে নেয়।
- `default-features = false`-এ কোনো কম্প্রেশন ব্যাকএন্ডই লিংক করা হয় না। `zstd` এবং `br`-কে `std` ছাড়াই বিল্ড করা যায়; `gzip` এবং `deflate`-এর সঙ্গে `std` অন্তর্নিহিত, কারণ `flate2`-এর `no_std` মোড নেই।

## ব্যবহার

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

## ইন্টারফেস

- এনকোডিং টোকেন: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (পুনরাবৃত্তি প্রতিটি ফিল্ড মান একই বফারে ক্রমিকভাবে একত্র করে)।
- ন্যাগোসিয়েশন: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`।
- এনকোড-ডিকোড ট্রেট: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`।
- স্ট্যাটিক কম্পোজিশন: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`।
- সীমাবদ্ধতা: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`।
- অন্তর্নিহিত অ্যালগরিদম (ফিচার সুইচ অনুযায়ী): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` ফিচার সক্রিয় করতে হবে; ডিফল্ট নেগোশিয়েশন তালিকায় অন্তর্ভুক্ত নয়)।
- ত্রুটি: `CompressError`।
