[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Îngilîzî](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Çînîya sade](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Pejirandina kodkirina naverê HTTP a hevpar di navbera xerîdar û servera hio de.

Ev pakêt tenê berpirsiyariya sê karên ku her xaleke HTTP pêwende li ser wan e, lê pakêtên protokola saf divê wan hilnekin, digire: tokenên kodkirinê yên RFC 9110, danûstandera `Accept-Encoding`, û Traitên kodkirin û vekodkirinê yên bê `dyn` bi pêkanînên Zstandard, Brotli û gzip. Ew li ser pakêta gramerê ya saf û di bin `hio_srv` û `hio_req` de cih digire; ji ber vê yekê, parçekirina tenê qadan neçar nake ku kodkirina çarçoveyan an jî runtime were sepandin.

## Taybetmendiyên bingehîn

- `Encoding` nîşana tokenên `identity`, `zstd`, `br`, `gzip` û her tokena `Custom(&'static str)` dide. Wekheviya tokenên xwerû li gorî berawirdkirina tokenên HTTP ya bê alîgirîya mezin/biçûk tê kirin, lê ew bi guhertoyên hundirîn re wekhev nabin.
- `parse_content_encoding_buf` bi yek derbasbûnê lîsteya `Content-Encoding` hilavêje û wê di navbera xwe ya aliyê bangker de (ku dikare li ser stackê be, bê tu veqetandin) tomar dike; tokenên ne-token, kodên nenas û hejmareke qatên ji kapasîteya mayî zêdetir e red dike; `parse_content_encoding_li` heman xalê destpêkê ye ku li `Vec` zêde dike.
- `negotiate_accept_encoding` beşa 12.5.3 a RFC 9110 pêk tîne û hemû rewş li ser stackê dimînin. Kodên tam `*` digirin nav xwe, `q=0` bi eşkere red dike, `q`-yên neqanûnî wê hêmanê derbas dikin, û di heman giraniyê de li gorî rêza `pref_li` ya serverê serdikeve; `*` tenê destûrê dide û encam her tim yek ji hêmanên lîsteya tercîhan e.
- `Codec`, `OneShotEncoder`, `StreamEncoder` û `StreamDecoder` hemû bi awayê statîk tên belavkirin. `CodecChain` bi `NoCodec` wekî yekeya dawî her qatekê kom dike, bêyî ku `Box<dyn ...>` pêwîst be.
- `DecodeLimit` berî ku byteên neewle bikevin nav kodker an vekoder, pencereya livbar, derana komkirî û hejmareke qatên navxweyî sînordar dike.
- Zstandard `mzstd` bi kar tîne, bi eşkere `window_log <= 23` dinivîse (sînorê 8 MiB ê RFC 9659, ku Chrome 123+ û Firefox 126+ mecbûrî wê dikin), û bi `ZSTD_e_flush` nûvekirina hevdem pêk tîne.
- Brotli `brotli` bi kar tîne, bi qada kalîteyê ya `0..=11` û `lgwin <= 22`; gzip û zlib-a RFC 1950 (`deflate`) her du jî paşxaneya Rust-a saf a `zlib-rs` ya `flate2` bi kar tînin, kodkirin û vekodkirin rasterast di nav kapasîteya armancê de tên kirin da ku kopiyên zêde neyên çêkirin; di nav wan de gzip piştgirî dide gelek endaman û hemû endaman bi heman budceya deranê parve dike.
- `default-features = false` tu paşxaneya kompresyonê nagire. `zstd` û `br` dikarin bêyî `std` bên avakirin; `gzip` û `deflate` `std` bi xwe re tînin, ji ber ku `flate2` moda `no_std` tune ye.

## Bikaranîn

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

## Navber

- Tokenên kodkirinê: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (ku her nirxa qadê ya dubarebûyê bi rêzê di heman navberê de yek dike).
- Danûstandin: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Traitên kodkirin û vekodkirinê: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Komkirina statîk: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Sînor: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Algorîtmayên hundirîn (li gorî vekirina taybetmendiyan): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (pêdivî bi vekirina taybetmendiya `deflate` heye û li lîsteya danûstandina standard nayê zêdekirin).
- Çewtî: `CompressError`.
