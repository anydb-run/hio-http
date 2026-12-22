[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![အင်္ဂလိပ်](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![တရုတ်ရိုးရာ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio ကလိုင်းန့်နှင့် ဆာဗာတို့ အတူတကွအသုံးပြုသည့် HTTP အကြောင်းအရာ encoding သဘောတူညီချက်။

ဤ package သည် HTTP endpoint တိုင်းတွင် လိုအပ်သော်လည်း pure wire-protocol package များတွင် ထည့်သွင်းမထားသင့်သည့် ကိစ္စသုံးမျိုးကိုသာ တာဝန်ယူသည် — RFC 9110 encoding token များ၊ `Accept-Encoding` negotiator နှင့် `dyn` သုံးစွဲမှု သုညဖြစ်သော codec Trait များအပြင် Zstandard၊ Brotli၊ gzip အကောင်အထည်ဖော်မှုများ။ ၎င်းသည် pure grammar package များ၏ အပေါ်တွင်၊ `hio_srv` နှင့် `hio_req` တို့၏ အောက်တွင် တည်ရှိသဖြင့် field slice များကိုသာ parse လုပ်ခြင်းသည် frame codec များ သို့မဟုတ် runtime ကို မဖြစ်မနေ ဝင်ရောက်စေမည်မဟုတ်ပေ။

## အဓိက လက္ခဏာများ

- `Encoding` သည် `identity`၊ `zstd`၊ `br`၊ `gzip` နှင့် `Custom(&'static str)` token မည်သည့်မဆိုကို ကိုယ်စားပြုသည်။ ကိုယ်ပိုင် token များ၏ တန်းတူညီမျှမှုကို HTTP token အက္ခရာကြီး/သေး မကွာခြားဘဲ နှိုင်းယှဉ်သော်လည်း အတွင်းသုံး variant များနှင့်တော့ တန်းတူမည်မဟုတ်ပေ။
- `parse_content_encoding_buf` သည် `Content-Encoding` list ကို တစ်ကြိမ်သာ လှည့်ကာ caller ၏ ကိုယ်ပိုင် buffer (stack ပေါ်တွင်ပင်ဖြစ်နိုင်သည်၊ allocation သုည) အတွင်း parse လုပ်ပြီး token မဟုတ်သောတန်ဖိုးများ၊ မသိသော encoding များနှင့် ကျန်နေသော capacity ထက် ပိုသည့် layer အရေအတွက်များကို ပယ်ချသည်။ `parse_content_encoding_li` သည် `Vec` သို့ ဆက်လက်ထည့်သွင်းသည့် အလားတူ entry point ဖြစ်သည်။
- `negotiate_accept_encoding` သည် RFC 9110 §12.5.3 ကို အကောင်အထည်ဖော်ပြီး state အားလုံးကို stack ပေါ်တွင်သာ ထိန်းသိမ်းသည်။ တိကျသော encoding များသည် `*` ကို ဖုံးအုပ်ပြီး `q=0` ကို ရှင်းလင်းစွာ ပယ်ချသည်။ မှားနေသော `q` တန်ဖိုးရှိပါက အဆိုပါ item ကို ချန်လှပ်ပြီး weight တူညီပါက ဆာဗာ၏ `pref_li` အစဉ်အလာအတိုင်း အနိုင်ရသည်။ `*` သည် weighting သက်သက်သာ ပေးပြီး ရလဒ်သည် အမြဲတမ်း preference list အတွင်းရှိ element တစ်ခု ဖြစ်သည်။
- `Codec`၊ `OneShotEncoder`၊ `StreamEncoder` နှင့် `StreamDecoder` တို့အားလုံးကို static dispatch ဖြင့် စီမံသည်။ `CodecChain` သည် `NoCodec` ကို terminal unit အဖြစ်သုံး၍ မည်သည့် layer အရေအတွက်မဆို ပေါင်းစပ်နိုင်ပြီး `Box<dyn ...>` လိုအပ်ခြင်းမရှိပေ။
- `DecodeLimit` သည် ယုံကြည်စိတ်ချရမှုမရှိသော byte များ codec ထဲသို့ ဝင်ရောက်မမီ sliding window၊ စုစုပေါင်း output နှင့် nested layer အရေအတွက်တို့ကို ကန့်သတ်သည်။
- Zstandard အတွက် `mzstd` ကို အသုံးပြုပြီး `window_log <= 23` (RFC 9659 ၏ 8 MiB အမြင့်ဆုံးကန့်သတ်ချက်၊ Chrome 123+ နှင့် Firefox 126+ တွင် အတင်းအကျပ် သတ်မှတ်ထားသည်) ဟု ရှင်းလင်းရေးသားထားပြီး `ZSTD_e_flush` ဖြင့် synchronous flush များကို လှုံ့ဆော်သည်။
- Brotli အတွက် `brotli` ကို အသုံးပြုပြီး quality range သည် `0..=11`၊ `lgwin <= 22` ဖြစ်သည်။ gzip နှင့် RFC 1950 zlib (`deflate`) တို့သည် `flate2` ၏ pure Rust `zlib-rs` backend ကို အတူတကွအသုံးပြုကြသည်။ codec များသည် target capacity ထဲသို့ တိုက်ရိုက်ရေးသွင်းသဖြင့် မလိုအပ်သော copy များကို ရှောင်ရှားပြီး gzip သည် multi-member ကို ပံ့ပိုးကာ member အားလုံးကို တစ်ခုတည်းသော output budget ဖြင့် မျှဝေစေသည်။
- `default-features = false` သည် မည်သည့် compression backend နှင့်မဆို link မလုပ်ပေ။ `zstd` နှင့် `br` တို့ကို `std` မရှိဘဲ build လုပ်နိုင်သည်။ `gzip` နှင့် `deflate` တို့တွင် `std` ပါဝင်နေသည်၊ အကြောင်းမှာ `flate2` တွင် `no_std` mode မရှိသောကြောင့် ဖြစ်သည်။

## အသုံးပြုနည်း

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

## Interface များ

- Encoding token များ — `Encoding` (`as_token`၊ `from_token`၊ `is_compress`၊ `priority`)၊ `is_token`၊ `is_tchar`၊ `trim_ows`၊ `parse_content_encoding_buf`၊ `parse_content_encoding_field_li` (ထပ်တလဲလဲပေါ်လာသော header value တိုင်းကို တစ်ခုစီ တစ်ခုတည်းသော buffer ထဲသို့ ပေါင်းစည်းသည်)။
- Negotiation များ — `negotiate_accept_encoding`၊ `negotiate_accept_encoding_owned`၊ `NEGOTIATE_MAX_PREF`။
- Codec Trait များ — `Codec`၊ `OneShotEncoder`၊ `StreamEncoder`၊ `StreamDecoder`၊ `DecodeStep`။
- Static ပေါင်းစပ်မှုများ — `CodecStack`၊ `CodecChain`၊ `NoCodec`၊ `ChainEncoder`၊ `ChainDecoder`၊ `PassEncoder`၊ `PassDecoder`။
- ကန့်သတ်ချက်များ — `DecodeLimit`၊ `DEFAULT_MAX_WINDOW_BYTE`၊ `DEFAULT_MAX_OUTPUT_BYTE`၊ `DEFAULT_MAX_LAYER_CNT`။
- အတွင်းသုံး algorithm များ (feature switch အလိုက်) — `BuiltinCodec`၊ `BuiltinOneShot`၊ `BuiltinStream`၊ `BuiltinDecoder`၊ `DEFAULT_PREF_LI`၊ `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`၊ `br::{BrCfg, BrCodec}`၊ `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`၊ `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` feature ကို enable လုပ်ရမည်၊ default negotiation list တွင် မပါဝင်ပေ)။
- အမှားများ — `CompressError`။
