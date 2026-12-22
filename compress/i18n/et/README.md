[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inglise](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Lihtsustatud hiina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio kliendi ja serveri ühine HTTP sisukodeerimise leping.

See pakend käsitseb ainult kolme asja, mida iga HTTP lõpp-punkt vajab, kuid puhas liini protokollipakend ei tohiks kannada: RFC 9110 kodeerimistokenid, `Accept-Encoding` läbirääkijad ja null `dyn` kodeerimis- ning dekodeerimistraitidega Zstandardi, Brotli ja gzip rakendused. See asub puhta grammatikapakendi kohal ja `hio_srv` ning `hio_req` all, mistõttu väljade lõikude lahtimõtestamine ei sunni kaadrite kodeerimist ega käituskeskkonda sisse tooma.

## Põhiomadused

- `Encoding` tähistab `identity`, `zstd`, `br`, `gzip` ning suvalist `Custom(&'static str)` tokenit. Kohandatud tokenite võrdlus toimub HTTP tokeni suurtähe- ja väiketundlikkust ignoreerides, kuid need ei ole võrdsed sisseehitatud variantidega.
- `parse_content_encoding_buf` lahtimõtestab `Content-Encoding` loendi ühe läbimänguga kutsele kuuluvasse puhvrisse (piisab hunnikupuhvrist, null jagunemist), lükkab tagasi mittetokenid, tundmatud kodeeringud ja ülejäänud mahutavust ületavad kihid; `parse_content_encoding_li` on sama sisendusfunktsioon, mis lisab tulemused `Vec`i.
- `negotiate_accept_encoding` rakendab RFC 9110 §12.5.3, kogu olek hoitakse hunnikus. Täpne kodeering hõlmab `*`, `q=0` lükkab selgesõnaliselt tagasi, kehtetu `q` jätab elementi vahele, sama kaalu korral võidab serveri `pref_li` järjekord; `*` annab ainult volituse ja tulemus on alati eelistusloendis esinev element.
- `Codec`, `OneShotEncoder`, `StreamEncoder` ja `StreamDecoder` kasutavad kõiki staatilist hajutamist. `CodecChain` ühendab suvalised kihid `NoCodec` lõppühikuna, ilma `Box<dyn ...>` vajaduseta.
- `DecodeLimit` piirab libisevat akent, koguväljundit ja sisselükatud kihtide arvu enne, kui usaldamatu baetid jõuavad kodeerija või dekodeerija juurde.
- Zstandard kasutab `mzstd`, kirjutab selgesõnaliselt `window_log <= 23` (RFC 9659 8 MiB piir, mida Chrome 123+ ja Firefox 126+ kohustuslikult rakendavad) ning ajab sünkroonse tühjendamise `ZSTD_e_flush` abil.
- Brotli kasutab `brotli`, kvaliteedi vahemik `0..=11`, `lgwin <= 22`; gzip ja RFC 1950 zlib (`deflate`) jagavad `flate2` puhtalt Rustist `zlib-rs` tagaosa, kodeerimine ja dekodeerimine kirjutavad otse sihtruumi vältimaks lisakoopiaid, millest gzip toetab mitut liiget ja laseb kõigil liigetel jagada sama väljundieelarvet.
- `default-features = false` ei lülita ühtegi kompressiooni tagaosa. `zstd` ja `br` saab ehitada ilma `std`ita; `gzip` ja `deflate` eeldavad `std`i, kuna `flate2`-l puudub `no_std` režiim.

## Kasutamine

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

## Liides

- Kodeerimistokenid: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (ühendab iga korduvaid pealkirjaväärtuseid järjest samasse puhvrisse).
- Läbirääkimised: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Kodeerimis- ja dekodeerimistraitid: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Staatilised kombinatsioonid: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Piirangud: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Sisseehitatud algoritmid (funktsionaalsuste lülitega): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (nõuab `deflate` funktsionaalsuse lubamist, ei lisandu vaikimisi läbirääkimiste loendisse).
- Vead: `CompressError`.
