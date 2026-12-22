[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Saesneg](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Tsieinëeg Syml](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Contract codio cynnwys HTTP a rhannir rhwng cleient a gweinydd hio.

Nid yw'r pecyn hwn yn gyfrifol ond am dair peth sydd eu hangen ar bob pwynt derfyn HTTP, ond na ddylai pecyn protocol llinol pur eu cynnwys: tocynnau codio RFC 9110, cyfryngwr `Accept-Encoding`, a Traitiau codio/dadcodio heb unrhyw `dyn`, ynghyd ag weithrediadau Zstandard, Brotli a gzip. Mae'n gorwedd uwchben y pecyn cyfansoddiol pur ac islaw `hio_srv` a `hio_req`, felly ni fydd sliwiau sy'n dadansoddi ffeiliau yn unig yn gorfodi cyflwyno codio/dadcodio fframiau na amser rhedeg.

## Nodweddion Canolbwynt

- Mae `Encoding` yn cynrychioli `identity`, `zstd`, `br`, `gzip` a phob tocyn `Custom(&'static str)` arall. Defnyddir cymhariaeth anystyried achos ar gyfer tocynnau addasol, ond ni fyddant yn hafal i'r amrywiadau mewnol.
- Mae `parse_content_encoding_buf` yn dadansodchi rhestr `Content-Encoding` mewn un tro i grynfa wrthdaro (gall fod ar y stac, heb neilltuo), gan wrthod tocynnau anghywir, codiadau anhysbys a nifer haenau sy'n fwy na'r cyfanswm sydd ar goll; `parse_content_encoding_li` yw'r un porth mynediad sy'n ychwanegu at `Vec`.
- Mae `negotiate_accept_encoding` yn gweithredu RFC 9110 §12.5.3, gyda'r holl statws ar y stac. Mae codiadau manwl yn cwmpasu `*`, mae `q=0` yn gwrthod yn benodol, mae `q` annilys yn neilltuo'r eitem, ac mae'r un pwysau yn ennill yn ôl trefn `pref_li` y gweinydd; dim ond awdurdod y mae `*` ei roi, ac mae'r canlyniad bob amser yn elfen o'r rhestr ffafro.
- Mae `Codec`, `OneShotEncoder`, `StreamEncoder` a `StreamDecoder` i gyd yn cael eu dosbarthu'n statig. Mae `CodecChain` yn cyfuno haenau o unrhyw nifer gan ddefnyddio `NoCodec` fel uned derfynol, heb angen `Box<dyn ...>`.
- Mae `DecodeLimit` yn cyfyngu ar y ffenestr llithro, y cynnyrch cyfanswm a nifer yr haenau nythol cyn i bythau anhyder adael gyrraedd y codwr/dadcodwr.
- Mae Zstandard yn defnyddio `mzstd`, gan ysgrifennu'n benodol `window_log <= 23` (terfyn 8 MiB RFC 9659, a gorfodir gan Chrome 123+ a Firefox 126+), ac yn gyrru diweddariadau cydamserol gyda `ZSTD_e_flush`.
- Mae Brotli yn defnyddio `brotli`, gyda ystod ansawdd `0..=11` a `lgwin <= 22`; mae gzip a zlib RFC 1950 (`deflate`) yn rhannu cefndir `zlib-rs` Rust pur o `flate2`, gan ysgrifennu'n uniongyrchol i grynfa darged i osgoi copïo diangen, ac mae gzip yn cefnogi aelodau lluosog gan adael i bob aelod rannu'r un gyllideb allbynnol.
- Nid yw `default-features = false` yn cysylltu unrhyw gefndir cywasgu. Gellir adeiladu `zstd` a `br` heb `std`; mae `gzip` a `deflate` yn cynnwys `std`, gan nad oes modd `no_std` gan `flate2`.

## Defnydd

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

## Rhyngwyneb

- Tocynnau codio: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (sy'n cyfuno gwerthoedd pennod penodol sy'n ymddangos yn ail i'r grynfa honno yn dilyn).
- Cyfranu: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Traitiau codio/dadcodio: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Cyfuniadau statig: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Cyfyngiadau: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Algorithmau mewnol (yn ôl switsh nodwedd): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (mae angen galluogi'r nodwedd `deflate`, ac ni chaiff ei ychwanegu at y rhestr gyfryngu ddiofyn).
- Gwallau: `CompressError`.
