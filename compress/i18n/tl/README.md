[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Chinese (Simplified)](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Kontrata para sa HTTP content encoding na pinagsasaluhan ng client at server ng hio.

Ang package na ito ay responsable lamang sa tatlong bagay na kailangan ng bawat HTTP endpoint, ngunit hindi dapat pasanin ng isang purong line-protocol package: ang mga encoding token ayon sa RFC 9110, isang `Accept-Encoding` negotiator, at mga zero-`dyn` na codec Trait kasama ang mga implementasyon para sa Zstandard, Brotli, at gzip. Nasa itaas ito ng mga pure-grammar package at sa ibaba ng `hio_srv` at `hio_req`, kaya ang pag-parse lamang sa mga field slice ay hindi mapipilitang magdala ng frame codec o runtime.

## Mga pangunahing katangian

- Kinakatawan ng `Encoding` ang mga token na `identity`, `zstd`, `br`, `gzip`, at anumang `Custom(&'static str)`. Ang pagkakapantay-pantay ng mga custom token ay sinusuri nang case-insensitive ayon sa HTTP token rules, ngunit hindi ito magiging katumbas ng mga built-in na variant.
- Isang beses na nilalakbay ng `parse_content_encoding_buf` ang `Content-Encoding` list at ini-parse ito sa buffer na pag-aari ng tumatawag (sapat na ang stack-based, zero allocation), habang tinatanggihan ang mga non-token, hindi kilalang encoding, at mga layer na hihigit sa natitirang kapasidad; ang `parse_content_encoding_li` naman ay katulad na entry point na nag-a-append sa isang `Vec`.
- Ipina-implementa ng `negotiate_accept_encoding` ang RFC 9110 §12.5.3, kung saan ang buong state ay nananatili sa stack. Tumpak na sinasaklaw ng exact encoding ang `*`, hayagang tinatanggihan ang `q=0`, nilalaktawan ang item kung ilegal ang `q`, at para sa magkaparehong weight, nananalo ang ayon sa `pref_li` order ng server; para sa `*`, ito ay nagbibigay lamang ng q-value at ang resulta ay palaging isang elemento mula sa preference list.
- Ang `Codec`, `OneShotEncoder`, `StreamEncoder`, at `StreamDecoder` ay pawang static-dispatched. Pinagsasama ng `CodecChain` ang anumang bilang ng layer gamit ang `NoCodec` bilang terminating unit, nang hindi nangangailangan ng `Box<dyn ...>`.
- Nililimitahan ng `DecodeLimit` ang sliding window, cumulative output, at nesting depth bago pa man makapasok ang hindi mapagkakatiwalaang bytes sa codec.
- Ginagamit ng Zstandard ang `mzstd`, na may hayagang pagtatakda ng `window_log <= 23` (ang 8 MiB na limitasyon sa RFC 9659, na sapilitan sa Chrome 123+ at Firefox 126+), at gumagamit ng `ZSTD_e_flush` para sa synchronous flush.
- Ginagamit ng Brotli ang `brotli`, na may quality range na `0..=11` at `lgwin <= 22`; ang gzip at RFC 1950 zlib (`deflate`) ay parehong gumagamit ng pure-Rust na `zlib-rs` backend ng `flate2`. Direktang isinusulat ang encoding at decoding sa target capacity para maiwasan ang hindi kinakailangang copy; sinusuportahan din ng gzip ang multiple members at pinagsasaluhan ng lahat ng members ang iisang output budget.
- Ang `default-features = false` ay hindi nagli-link ng anumang compression backend. Ang `zstd` at `br` ay maaaring i-build nang walang `std`; ang `gzip` at `deflate` ay nangangailangan ng `std` dahil walang `no_std` mode ang `flate2`.

## Paggamit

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

## Mga interface

- Mga encoding token: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (pinagsasama ang bawat paulit-ulit na field value sa iisang buffer).
- Negotiation: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Mga codec Trait: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Static na komposisyon: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Mga limitasyon: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Mga built-in na algorithm (nakadepende sa feature switch): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (nangangailangan ng `deflate` feature at hindi kasama sa default negotiation list).
- Error: `CompressError`.
