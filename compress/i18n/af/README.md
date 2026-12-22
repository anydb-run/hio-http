[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engels](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Simplifiseerde Chinees](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio se gedeelde HTTP-inhoudskoderingskontrak vir kliënte en bedieners.

Hierdie pakket is slegs verantwoordelik vir drie sake wat elke HTTP-eindpunt benodig, maar wat suiwer protokolpakke nie behoort te dra nie: RFC 9110-koderingstokens, `Accept-Encoding`-onderhandeling, en 'n koderings-/dekodeertrait sonder `dyn` saam met Zstandard, Brotli en gzip-implementasies. Dit lê bo die suiwer grammatikapakkette en onder `hio_srv` en `hio_req`, daarom dwing die ontleding van velde alleen nie die invoering van raamkodering/dekodering of 'n tydsbestuur nie.

## Kernkenmerke

- `Encoding` verteenwoordig `identity`, `zstd`, `br`, `gzip` en enige `Custom(&'static str)`-token. Pasgemaakte tokens word volgens HTTP-tokens se nie-hoofletter-gevoelige vergelyking as gelyk beskou, maar hulle is nie gelyk aan die ingeboude variante nie.
- `parse_content_encoding_buf` ontleed die `Content-Encoding`-lys in 'n enkele deurgang na die aanroeper se eie buffer (stapelruimte is voldoende, geen toewysing nie), en verwerp items wat nie tokens is nie, onbekende koderings en lae wat die oorblywende kapasiteit oorskry; `parse_content_encoding_li` is dieselfde invoerpunt, maar voeg resultate by 'n `Vec` toe.
- `negotiate_accept_encoding` implementeer RFC 9110 §12.5.3, met alle toestand op die stapel. Presiese koderings dek `*`, `q=0` word uitdruklik verwerp, ongeldige `q`-waardes slaan die betrokke item oor, en items met dieselfde gewig wen volgens die bediener se `pref_li`-volgorde; `*` verleen slegs magtiging, en die resultaat is altyd 'n element uit die voorkeurslys.
- `Codec`, `OneShotEncoder`, `StreamEncoder` en `StreamDecoder` word almal staties opgestuur. `CodecChain` kombineer enige aantal lae met `NoCodec` as eindeenheid, sonder `Box<dyn ...>`.
- `DecodeLimit` beperk die glyraam, gekumulêre uitvoer en geneste lae voordat onbetroubare grepe die koderings-/dekodeerder binnegaan.
- Zstandard gebruik `mzstd`, met `window_log <= 23` uitdruklik geskryf (die 8 MiB-limiet van RFC 9659, wat Chrome 123+ en Firefox 126+ afdwing), en dryf sinchroniese verversing aan met `ZSTD_e_flush`.
- Brotli gebruik `brotli`, met 'n kwaliteitreeks van `0..=11` en `lgwin <= 22`; gzip en RFC 1950 zlib (`deflate`) deel `flate2` se suiwer Rust-`zlib-rs`-agterkant. Kodering en dekodeer skryf direk na die teikenkapasiteit om oorbodige kopieë te vermy, en gzip ondersteun veelvuldige lede en laat almal dieselfde uitvoerbegroting deel.
- `default-features = false` koppel geen kompressie-agterkante nie. `zstd` en `br` kan sonder `std` gebou word; `gzip` en `deflate` vereis `std`, omdat `flate2` geen `no_std`-modus het nie.

## Gebruik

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

## Koppelvlakke

- Koderingstokens: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (voeg elke herhalende veldwaarde een vir een by dieselfde buffer).
- Onderhandeling: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Koderings-/dekodeertraits: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statiese kombinasies: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Beperkings: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Ingeboude algoritmes (volgens funksies): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (vereis dat die `deflate`-funksie ingeskakel word; word nie by die standaardonderhandelingslys ingesluit nie).
- Foute: `CompressError`.
