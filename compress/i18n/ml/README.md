[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![ലളിത ചൈനീസ്](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio ക്ലയന്റും സർവറും പങ്കിടുന്ന HTTP ഉള്ളടക്ക എൻകോഡിങ് കരാർ.

ഓരോ HTTP എൻഡ്പോയിന്റിനും ആവശ്യമാണെങ്കിലും പ്രോട്ടോകോൾ പാക്കേജ് ഏറ്റെടുക്കേണ്ടതില്ലാത്ത മൂന്ന് കാര്യങ്ങൾ മാത്രമാണ് ഈ പാക്കേജ് നിർവഹിക്കുന്നത്: RFC 9110 എൻകോഡിങ് ടോക്കണുകൾ, `Accept-Encoding` നെഗോഷിയേറ്റർ, കൂടാതെ `dyn` ഇല്ലാത്ത എൻകോഡിങ്/ഡീകോഡിങ് Trait-കളും Zstandard, Brotli, gzip നടപ്പിലാക്കലുകളും. ഇത് പ്രോട്ടോകോൾ പാക്കേജിന് മുകളിലും `hio_srv`, `hio_req` എന്നിവയ്ക്ക് താഴെയും സ്ഥിതിചെയ്യുന്നതിനാൽ, ഫീൽഡുകളുടെ സ്ലൈസുകൾ മാത്രം പാർസ് ചെയ്യുമ്പോൾ ഫ്രെയിം എൻകോഡിങ്/ഡീകോഡിങ്ങോ റൺടൈമോ നിർബന്ധമായി ഉൾപ്പെടുത്തേണ്ടിയില്ല.

## പ്രധാന സവിശേഷതകൾ

- `Encoding` എന്നത് `identity`, `zstd`, `br`, `gzip` എന്നിവയും ഏതെങ്കിലും `Custom(&'static str)` ടോക്കണും സൂചിപ്പിക്കുന്നു. കസ്റ്റം ടോക്കണുകളുടെ തുല്യത HTTP ടോക്കൺ കേസ്-അസെൻസിറ്റീവ് താരതമ്യമനുസരിച്ചാണ് നിർണയിക്കുന്നത്; എന്നാൽ അവ ഡിഫോൾട്ട് വേരിയന്റുകളുമായി തുല്യമായി കണക്കാക്കപ്പെടില്ല.
- `parse_content_encoding_buf` ഒരൊറ്റ പാസ്സിലൂടെ `Content-Encoding` ലിസ്റ്റ് കോൾ ചെയ്യുന്നവരുടെ സ്വന്തം ബഫറിലേക്ക് (സ്റ്റാക്കിൽ മതി, പൂജ്യം അലോകേഷൻ) പാർസ് ചെയ്യുന്നു; ടോക്കണല്ലാത്തവയും അജ്ഞാത എൻകോഡിങ്ങുകളും ശേഷിക്കുന്ന കapasിറ്റിയെ മറികടക്കുന്ന ലെയർ എണ്ണവും നിരസിക്കുന്നു; `parse_content_encoding_li` എന്നത് `Vec`-ലേക്ക് ചേർക്കുന്ന ഇതേ തരത്തിലുള്ള എൻട്രി പോയിന്റാണ്.
- `negotiate_accept_encoding` RFC 9110 §12.5.3 നടപ്പിലാക്കുന്നു; എല്ലാ അവസ്ഥകളും സ്റ്റാക്കിലാണ്. കൃത്യമായ എൻകോഡിങ്ങുകൾ `*`-നെ മറികടക്കും, `q=0` വ്യക്തമായി നിരസിക്കും, അസാധുവായ `q` ഉള്ള ഐറ്റം വിട്ടുകളയും, ഒരേ ഭാരമുള്ളവയിൽ സർവറിന്റെ `pref_li` ക്രമമനുസരിച്ച് ഒന്ന് വിജയിക്കും; `*`-ന് ഭാരം നൽകുക മാത്രമാണ്, ഫലം എല്ലായ്പ്പോഴും മുൻഗണനാ ലിസ്റ്റിലെ ഒരു ഐറ്റമായിരിക്കും.
- `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder` എന്നിവയെല്ലാം സ്റ്റാറ്റിക്കായി ഡിസ്പാച്ച് ചെയ്യുന്നു. `CodecChain` ഒരു `NoCodec` ടെർമിനേറ്റർ ഉപയോഗിച്ച് ഏതെങ്കിലും ലെയർകൾ സംയോജിപ്പിക്കുന്നു; `Box<dyn ...>` ആവശ്യമില്ല.
- `DecodeLimit` വിശ്വസനീയമല്ലാത്ത ബൈറ്റുകൾ എൻകോഡർ/ഡീകോഡറിലേക്ക് പ്രവേശിക്കുന്നതിന് മുമ്പ് സ്ലൈഡിങ് വിൻഡോ, സഞ്ചിത ഔട്ട്പുട്ട്, നെസ്റ്റഡ് ലെയർ എണ്ണം എന്നിവ പരിമിതപ്പെടുത്തുന്നു.
- Zstandard-ന് `mzstd` ഉപയോഗിക്കുന്നു; `window_log <= 23` എന്ന് വ്യക്തമായി എഴുതുന്നു (RFC 9659-ലെ 8 MiB പരമാവധി, Chrome 123+-ഉം Firefox 126+-ഉം നിർബന്ധമാക്കുന്നത്), കൂടാതെ `ZSTD_e_flush` ഉപയോഗിച്ച് സിംഗിൾ-ത്വര ഫ്ലഷുകൾ പ്രേരിപ്പിക്കുന്നു.
- Brotli-ന് `brotli` ഉപയോഗിക്കുന്നു; ഗുണനിലവാര പരിധി `0..=11`, `lgwin <= 22`. gzip-ഉം RFC 1950 zlib-ഉം (`deflate`) `flate2`-ന്റെ ശുദ്ധ Rust `zlib-rs` ബാക്കൻഡ് പങ്കിടുന്നു; എൻകോഡിങ്/ഡീകോഡിങ് നേരിട്ട് ലക്ഷ്യ കapasിറ്റിയിലേക്ക് എഴുതുന്നതിനാൽ അനാവശ്യ കോപ്പികൾ ഒഴിവാക്കുന്നു; gzip-ന് മൾട്ടി-മെംബർ പിന്തുണയും എല്ലാ മെംബറുകളും ഒരേ ഔട്ട്പുട്ട് ബജറ്റ് പങ്കിടാനുള്ള സൗകര്യവുമുണ്ട്.
- `default-features = false` ആണെങ്കിൽ ഒരു കമ്പ്രഷൻ ബാക്കൻഡും ലിങ്ക് ചെയ്യില്ല. `zstd`, `br` എന്നിവ `std` ഇല്ലാതെ ബിൽഡ് ചെയ്യാം; `gzip`, `deflate` എന്നിവ `std` ആവശ്യപ്പെടുന്നു, കാരണം `flate2`-ന് `no_std` മോഡില്ല.

## ഉപയോഗം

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

## ഇന്റർഫേസുകൾ

- എൻകോഡിങ് ടോക്കണുകൾ: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (ആവർത്തിക്കുന്ന ഓരോ ഫീൽഡ് മൂല്യവും ഒരേ ബഫറിലേക്ക് ക്രമമായി സംയോജിപ്പിക്കുന്നു).
- നെഗോഷിയേഷൻ: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- എൻകോഡിങ്/ഡീകോഡിങ് Trait-കൾ: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- സ്റ്റാറ്റിക്കൽ സംയോജനം: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- പരിമിതികൾ: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- അകമളിച്ച ആൽഗോരിതങ്ങൾ (ഫീച്ചർ സ്വിച്ചുകൾ അനുസരിച്ച്): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` ഫീച്ചർ സജീവമാക്കണം; ഡീഫോൾട്ട് നെഗോഷിയേഷൻ ലിസ്റ്റിൽ ഉൾപ്പെടുത്തിയിട്ടില്ല).
- തെറ്റുകൾ: `CompressError`.
