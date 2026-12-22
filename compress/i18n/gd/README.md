[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Beurla](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Sìneach shìmplidh](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Co-chùmhnas còdachaidh susbaint HTTP a tha co-roinnte eadar neach-cleachdaidh is frithealaiche hio.

Chan eil am pasgan seo ach an urra ri trì nithean a bhios a dhìth air gach deireadh-àrd HTTP, ach nach bu chòir do phasgan protacail-sruth sìoda a ghiùlan: tokenan còdachaidh RFC 9110, co-chomhairliche `Accept-Encoding`, agus traits còdachaidh is dì-chòdachaidh gun `dyn` sam bith a bharrachd air co-dhàimhean Zstandard, Brotli agus gzip. Tha e suidhichte os cionn a' phasgain chanaidh shìoda, fo `hio_srv` agus `hio_req`; mar sin, cha tèid slaod a bhios a' mìneachadh raointean a-mhàin a sparradh gu còdachadh is dì-chòdachadh fhrèam no don àm-ruith.

## Prìomh fheartan

- Tha `Encoding` a' riochdachadh `identity`, `zstd`, `br`, `gzip` agus token `Custom(&'static str)` sam bith. Thèid co-ionannachd tokenan gnàthaichte a dhearbhadh a rèir coimeas neo-euslainteach litrichean a rèir protacail tokenan HTTP, ach chan eil iad co-ionann ri caochlaidhean togte.
- `parse_content_encoding_buf` a' mìneachadh liosta `Content-Encoding` ann an aon shìol gu bhufair a' neach-gairm fhèin (faodar a chumail air a' phuinnsean, gun sgaoileadh sam bith), a' diùltadh nithean nach e tokenan a th' ann, còdachaidhean neo-aithnichte agus ìrean a bharrachd air an comas a th' air fhàgail; 's e `parse_content_encoding_li` an aon phuing-tòiseachaidh a chuireas ris `Vec`.
- `negotiate_accept_encoding` a' cur an gnìomh RFC 9110 §12.5.3, le a h-uile staid air a' phuinnsean. Gabhaidh còd mionaideach `*` a-steach, `q=0` a' diùltadh gu soilleir, `q` mì-laghail a' leigeil seachad an earrann sin, agus ma tha an aon chuideam aca bidh an tè a tha nas àirde ann an `pref_li` an fhrithealaiche a' buannachadh; chan eil `*` ach a' toirt cead, agus bidh an toradh an-còmhnaidh na eileamaid bhon liosta roghainnean.
- Tha `Codec`, `OneShotEncoder`, `StreamEncoder` agus `StreamDecoder` uile air an sgaoileadh gu statigeach. Bidh `CodecChain` a' cothlamadh ìrean sam bith le `NoCodec` mar an aonad crìochnachaidh, gun `Box<dyn ...>` a bhith a dhìth.
- Tha `DecodeLimit` a' cur crìoch air an fhionnarachadh sleamhainn, an toradh cruinnichte agus an àireamh de ìrean nestichte mus tèil baithean mì-chreidsinneach a-steach don chòdaiche no don dì-chòdaiche.
- Tha Zstandard a' cleachdadh `mzstd`, agus sgrìobhaidh e gu soilleir `window_log <= 23` (crìoch 8 MiB aig RFC 9659, air a sparradh le Chrome 123+ agus Firefox 126+), agus bidh e a' cleachdadh `ZSTD_e_flush` gus ùrachadh co-aimsireil a stiùireadh.
- Tha Brotli a' cleachdadh `brotli`, le raon càileachd `0..=11` agus `lgwin <= 22`; tha gzip agus zlib a rèir RFC 1950 (`deflate`) a' co-roinn cùl-taice Rust-shìoda `zlib-rs` bho `flate2`. Bidh còdachadh is dì-chòdachadh a' sgrìobhadh dìreach dhan chomas targaid gus còpaighean gun fheum a sheachnadh; tha gzip a' toirt taic do iomadh ball agus a' leigeil leis a h-uile ball an aon bhuidseit toraidh a cho-roinn.
- Le `default-features = false`, cha tèil ceangal ri cùl-taicean compraise sam bith. Faodar `zstd` agus `br` a thogail gun `std`; tha `gzip` agus `deflate` a' toirt `std` leotha, oir chan eil modh `no_std` aig `flate2`.

## Cleachdadh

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

## Eadar-aghaidhean

- Tokenan còdachaidh: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (a' co-aonachadh gach luach ceann-ràite a nochdas a-rithist is a-rithist dhan aon bhufair gu sreathach).
- Co-chomhairle: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Traits còdachaidh is dì-chòdachaidh: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Cothlamaidhean statigeach: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Cuingealachaidhean: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Algorithmean togte (a rèir suidseachadh nan feartan): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (feumar am feart `deflate` a chur air; chan eil e air a chur ris an liosta co-chomhairle àbhaisteach).
- Mearachdan: `CompressError`.
