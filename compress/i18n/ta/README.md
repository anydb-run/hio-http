[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ஆங்கிலம்](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![சரளமான சீனம்](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio கிளையன்ட் மற்றும் சர்வர் இரண்டுக்கும் பொதுவான HTTP உள்ளடக்கக் குறியாக்க ஒப்பந்தம்.

இந்தப் பொட்டலம், ஒவ்வொரு HTTP முனையத்திற்கும் தேவைப்படும் ஆனால் வெறும் வரி-நெறிமுறைப் பொட்டலம் ஏற்றுக்கொள்ளக்கூடாத மூன்று பொறுப்புகளை மட்டுமே கையாள்கிறது: RFC 9110 குறியாக்க token, `Accept-Encoding` பேரம்பேச்சுப் பொறி, மேலும் `dyn` இல்லாத குறியாக்க/விலக்கல் Trait-களும் Zstandard, Brotli, gzip செயலாக்கங்களும். இது வெறும் இயல்பியல் பொட்டலத்திற்கு மேலாகவும், `hio_srv` மற்றும் `hio_req`-க்கு கீழாகவும் அமைந்துள்ளது; எனவே புலங்களின் சுருக்கங்களை மட்டும் பகுப்பாய்வு செய்யும்போது, கட்டமைப்பு குறியாக்க/விலக்கல் அல்லது இயங்குநேர அமைப்புகளைக் கட்டாயமாக அறிமுகப்படுத்த வேண்டியதில்லை.

## முக்கிய அம்சங்கள்

- `Encoding` என்பது `identity`, `zstd`, `br`, `gzip` மற்றும் எந்தவொரு `Custom(&'static str)` token-ஐயும் குறிக்கிறது. தனிப்பயன் token-களின் சமத்துவம் HTTP token-களின் பெரிய/சிறிய எழுத்துப்புலம் சாராத ஒப்பீட்டு விதியின்படி தீர்மானிக்கப்படும்; ஆனால் அவை உள்ளமைக்கப்பட்ட மாறுபாடுகளுடன் சமமாகக் கருதப்படாது.
- `parse_content_encoding_buf` ஒரே சுற்றில் `Content-Encoding` பட்டியலைப் பகுப்பாய்வு செய்து, அழைப்பாளரின் சொந்த மறைவுப்பகுதிக்கு (திணலிலேயே போதும்; புதிய ஒதுக்கல் இல்லை) எழுதுகிறது; token அல்லாதவை, அறியப்படாத குறியாக்கங்கள் மற்றும் மீதமுள்ள கொள்ளளவை மீறும் அடுக்கு எண்ணிக்கைகளை நிராகரிக்கிறது. `parse_content_encoding_li` என்பது இதே வகையிலான, `Vec`-க்குச் சேர்க்கும் நுழைவாயிலாகும்.
- `negotiate_accept_encoding` RFC 9110 §12.5.3-ஐச் செயல்படுத்துகிறது; அதன் நிலைகள் அனைத்தும் திணலிலேயே வைக்கப்படுகின்றன. துல்லியமான குறியாக்கங்கள் `*`-ஐ மூடிமறைக்கின்றன; `q=0` தெளிவாக நிராகரிக்கப்படுகிறது; செல்லுபடியில்லாத `q` மதிப்புகள் அந்த உள்ளீட்டைத் தவிர்க்கின்றன; ஒரே முன்னுரிமை கொண்டவற்றில் சர்வரின் `pref_li` வரிசை வெல்லும்; `*`-க்கு அதிகாரம் மட்டுமே வழங்கப்படும், முடிவு எப்போதும் முன்னுரிமைப் பட்டியலிலுள்ள ஒரு உறுப்பாகவே இருக்கும்.
- `Codec`, `OneShotEncoder`, `StreamEncoder` மற்றும் `StreamDecoder` ஆகியவை அனைத்தும் நிலையான வழிவழியில் பிரிக்கப்படுகின்றன. `CodecChain` என்பது `NoCodec`-ஐ இறுதி அலகாகக் கொண்டு எத்தனை அடுக்குகளையும் இணைக்கிறது; `Box<dyn ...>` தேவையில்லை.
- `DecodeLimit` நம்பகத்தன்மையற்ற பைட்டுகள் குறியாக்க/விலக்கலியில் நுழைவதற்கு முன், நழுவும் சாளரம், குவிக்கப்பட்ட வெளியீடு மற்றும் குவிந்த அடுக்கு எண்ணிக்கை ஆகியவற்றுக்கு வரம்புகளை விதிக்கிறது.
- Zstandard-க்கு `mzstd` பயன்படுத்தப்படுகிறது; `window_log <= 23` தெளிவாக எழுதப்படுகிறது (RFC 9659-இன் 8 MiB உச்சவரம்பு; Chrome 123+ மற்றும் Firefox 126+ கட்டாயப்படுத்துகின்றன), மேலும் `ZSTD_e_flush` மூலம் ஒருங்கிணைந்த புதுப்பிப்புகள் இயக்கப்படுகின்றன.
- Brotli-க்கு `brotli` பயன்படுத்தப்படுகிறது; quality வரம்பு `0..=11`, `lgwin <= 22`. gzip மற்றும் RFC 1950 zlib (`deflate`) ஆகியவை `flate2`-இன் முழு Rust `zlib-rs` பின்னணியைப் பகிர்ந்துகொள்கின்றன; குறியாக்கமும் விலக்கலும் கூடுதல் நகல்களைத் தவிர்த்து இலக்குக் கொள்ளளவுக்கு நேரடியாக எழுதப்படுகின்றன; gzip பல உறுப்புகளை ஆதரிப்பதுடன், அனைத்து உறுப்புகளும் ஒரே வெளியீட்டு பட்ஜெட்டைப் பகிர்ந்துகொள்ளச் செய்கிறது.
- `default-features = false` என்பது எந்தக் குறிக்காக்கப் பின்னணியையும் இணைக்காது. `zstd` மற்றும் `br` ஆகியவை `std` இல்லாமலேயே கட்டமைக்கப்படலாம்; `gzip` மற்றும் `deflate` ஆகியவை `std`-ஐ உள்ளடக்குகின்றன, ஏனெனில் `flate2`-க்கு `no_std` பயன்முறை இல்லை.

## பயன்பாடு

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

## இடைமுகம்

- குறியாக்க token: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (மீண்டும் வரும் ஒவ்வொரு தலைப்பு மதிப்பையும் ஒரே மறைவுப்பகுதிக்குத் தொடர்ச்சியாக ஒருங்கிணைக்கிறது).
- பேரம்பேச்சு: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- குறியாக்க/விலக்கல் Trait-கள்: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- நிலையான இணைப்புகள்: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- வரம்புகள்: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- உள்ளமைக்கப்பட்ட வழிமுறைகள் (அம்ச இயக்கிகளைப் பொறுத்து): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` அம்சம் இயக்கப்பட வேண்டும்; இது இயல்புநிலைப் பேரம்பேச்சுப் பட்டியலில் சேர்க்கப்படாது).
- பிழைகள்: `CompressError`.
