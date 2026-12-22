[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![ସରଳ ଚୀନୀ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio କ୍ଲାଇଆଣ୍ଟ ଓ ସର୍ଭର ଦ୍ୱାରା ସାଧାରଣ ଭାବେ ବ୍ୟବହୃତ HTTP କଣ୍ଟେଣ୍ଟ ଏନକୋଡିଂ କଣ୍ଟ୍ରାକ୍ଟ।

ଏହି ପ୍ୟାକେଜ ମାତ୍ର ତିନୋଟି କାର୍ଯ୍ୟର ଦାୟିତ୍ୱ ଗ୍ରହଣ କରେ, ଯାହା ପ୍ରତ୍ୟେକ HTTP ଏଣ୍ଡପଏଣ୍ଟର ଆବଶ୍ୟକତା ହେଲେ ମଧ୍ୟ ପୁରା ଲାଇନ୍ ପ୍ରୋଟୋକୋଲ ପ୍ୟାକେଜ ବହନ କରିବା ଉଚିତ୍ ନୁହେଁ: RFC 9110 ଏନକୋଡିଂ ଟୋକେନ୍, `Accept-Encoding` ନିଗୋସିଏଟର, ଏବଂ ଶୂନ୍ୟ `dyn` କୋଡିଂ/ଡିକୋଡିଂ ଟ୍ରେଟ୍ ଓ Zstandard, Brotli, gzip ଅବକୈନ୍ତିକ। ଏହା ପୁରା ଗ୍ରାମାତିକା ପ୍ୟାକେଜର ଉପରେ, `hio_srv` ଓ `hio_req` ର ତଳେ ଅବସ୍ଥିତ, ତେଣୁ କେବଳ ଫିଲ୍ଡ ପାର୍ସ୍ କରିବାକୁ ଚାହେଁଥିବା ସ୍ଲାଇସ୍ କୁ ଫ୍ରେ କୋଡିଂ/ଡିକୋଡିଂ କିମ୍ବା ରଣତାଇମ୍ ଭୂକ୍ତ କରିବାକୁ ବାଧ୍ୟ ନୁହେଁ।

## ମୁଖ୍ୟ ବୈଶିଷ୍ଟ୍ୟ

- `Encoding` `identity`, `zstd`, `br`, `gzip` ଏବଂ ଯେକୌଣସି `Custom(&'static str)` ଟୋକେନ୍ ପ୍ରତିନିଧି କରେ। ସ୍ୱ-ଚଳିତ ଟୋକେନ୍ର ସମାନତା HTTP ଟୋକେନ୍ କେସ୍-ଅବିଚାରକ ତୁଳନା ଅନୁସାରେ ମାପିଯାଏ, କିନ୍ତୁ ନିର୍ମିତ ଭେରିଏଣ୍ଟ ସହିତ ସମାନ ନୁହେଁ।
- `parse_content_encoding_buf` ଏକକ ଗତିରେ `Content-Encoding` ତାଲିକାକୁ କଲରର ନିଜଡ଼ା ବୁଫରରେ (ଷ୍ଟାକ୍ ଉପରଥା ଯଥେଷ୍ଟ, ଶୂନ୍ୟ ଅଲୋକେସନ୍) ପାର୍ସ୍ କରେ, ଅଟୋକେନ୍, ଅଜଣା ଏନକୋଡିଂ ଓ ଅବଶିଷ୍ଟ କ୍ୟାପାସିଟି ଅତିକ୍ରମ କରା ଲେୟର ସଂଖ୍ୟାକୁ ଅଗ୍ରାହ୍ୟ କରେ; `parse_content_encoding_li` `Vec` କୁ ଯୋଡ଼ିବା ସମ୍ପର୍କିତ ସମାନ ଏଣ୍ଟ୍ରିପଏଣ୍ଟ ଅଟେ।
- `negotiate_accept_encoding` RFC 9110 §12.5.3 କୁ ଅବକୈନ୍ତିକ କରେ, ଅବସ୍ଥା ସମ୍ପୂର୍ଣ୍ଣ ଷ୍ଟାକ୍ ଉପରେ। ସଠିକ୍ ଏନକୋଡିଂ `*` କୁ ଆବୃତ୍ତି କରେ, `q=0` ପ୍ରକାରେ ଅଗ୍ରାହ୍ୟ, ଅବୈଧ `q` ସେହି ଆଇଟମ୍ ଛାଡ଼ିଯାଏ, ସମାନ ଭାର ପାଇଁ ସର୍ଭରର `pref_li` କ୍ରମ ଅନୁସାରେ ଜିତିବ; `*` କେବଳ ଭାର ଅବମୁକ୍ତି କରେ, ଫଳସ୍ୱରୂପ ସର୍ବଦା ପ୍ରାଧାନ ତାଲିକାର ଉପାଦାନ ଅଟେ।
- `Codec`, `OneShotEncoder`, `StreamEncoder` ଓ `StreamDecoder` ସମ୍ପୂର୍ଣ୍ଣ ସ୍ତାଟିକ୍ ଡିସ୍ପାଚ୍। `CodecChain` `NoCodec` କୁ ସମାପତି ଏକକ ଭାବେ ଗ୍ରହଣ କରି ଯେକୌଣସି ଲେୟର ସଂଯୋଜନ କରେ, `Box<dyn ...>` ଆବଶ୍ୟକ ନାହିଁ।
- `DecodeLimit` ଅବିଶ୍ୱସନୀୟ ବାଇଟ୍ କୋଡିଂ/ଡିକୋଡିଂର ଆନ୍ତର୍ଗତ ହେବା ପୂର୍ବରୁ ସ୍ଲାଇଡିଂ ଓିଣ୍ଡୋ, ମୋଟ ଆଉଟପୁଟ୍ ଓ ନେଷ୍ଟେଡ୍ ଲେୟର ସଂଖ୍ୟାକୁ ସୀମା କରେ।
- Zstandard `mzstd` ବ୍ୟବହାର କରେ, ପ୍ରକାରେ `window_log <= 23` ଲେଖାଏ (RFC 9659 ର 8 MiB ସର୍ବାଧିକ ସୀମା, Chrome 123+ ଓ Firefox 126+ ଦ୍ୱାରା ବାଧ୍ୟତାମୂଳକ), ଏବଂ `ZSTD_e_flush` ଦ୍ୱାରା ସିଙ୍କ୍ରୋନସ୍ ଫ୍ଲଷ୍ ଚାଳିତ କରେ।
- Brotli `brotli` ବ୍ୟବହାର କରେ; quality ପରିସର `0..=11`, `lgwin <= 22`; gzip ଏବଂ RFC 1950 zlib (`deflate`) `flate2` ର ଶୁଦ୍ଧ Rust `zlib-rs` ବ୍ୟାକଏଣ୍ଡ ସେୟାର କରେ; ଏନ୍କୋଡିଂ ଓ ଡିକୋଡିଂ ସିଧାସଳଖ ଲକ୍ଷ୍ୟ କ୍ଷମତାରେ ଲେଖାଯାଏ, ଯାହା ଅତିରିକ୍ତ କପିକୁ ରୋକେ; gzip ଏକାଧିକ ମେମ୍ବରକୁ ସମର୍ଥନ କରେ ଏବଂ ସମସ୍ତ ମେମ୍ବର ସମାନ ଆଉଟପୁଟ୍ ବଜେଟ୍ ସେୟାର କରନ୍ତି।
- `default-features = false` କୌଣସି କମ୍ପ୍ରେସନ୍ ବ୍ୟାକଏଣ୍ଡକୁ ଲିଙ୍କ କରେ ନାହିଁ। `zstd` ଏବଂ `br` କୁ `std` ବିନା ଅବସ୍ଥାରେ ବିଲ୍ଡ କରାଯାଇପାରିବ; `gzip` ଏବଂ `deflate` ରେ `std` ଅନ୍ତର୍ଭୁକ୍ତ, କାରଣ `flate2` ରେ `no_std` ମୋଡ୍ ନାହିଁ।

## ବ୍ୟବହାର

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

## ଇଣ୍ଟରଫେସ

- ଏନ୍କୋଡିଂ token: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (ପୁନରାବୃତ୍ତି ହେଉଥିବା ପ୍ରତ୍ୟେକ ହେଡର ମୂଲ୍ୟକୁ କ୍ରମାନୁସାରେ ସମାନ ବଫରରେ ମର୍ଜ କରେ)।
- ନେଗୋସିଏସନ୍: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`।
- ଏନ୍କୋଡିଂ/ଡିକୋଡିଂ Trait: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`।
- ଷ୍ଟାଟିକ୍ ସଂଯୋଜନ: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`।
- ସୀମା: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`।
- ଅନ୍ତର୍ନିହିତ ଆଲଗୋରିଦମ୍ (ଫିଚର୍ ସ୍ୱିଚ୍ ଅନୁସାରେ): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` ଫିଚର୍ ସକ୍ରିୟ କରିବା ଆବଶ୍ୟକ; ଡିଫଲ୍ଟ ନେଗୋସିଏସନ୍ ତାଲିକାରେ ସାମିଲ୍ ନୁହେଁ)।
- ତ୍ରୁଟି: `CompressError`।
