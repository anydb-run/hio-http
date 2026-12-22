[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engels](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Vereenvoudigd Chinees](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Het HTTP-inhoudscoderingscontract dat door de hio-client en -server gedeeld wordt.

Dit pakket is uitsluitend verantwoordelijk voor drie zaken die elk HTTP-eindpunt nodig heeft maar die een puur lineair protocolpakket niet zou moeten dragen: de coderingstokens uit RFC 9110, de `Accept-Encoding`-onderhandelaar en de coderings- en decoderingstrait zonder enige `dyn`-afhankelijkheid, inclusief de Zstandard-, Brotli- en gzip-implementaties. Het bevindt zich boven het puur grammaticale pakket en onder `hio_srv` en `hio_req`, zodat een module die alleen velden parst niet gedwongen wordt om framecodering/decodering of een runtime te introduceren.

## Kernkenmerken

- `Encoding` vertegenwoordigt `identity`, `zstd`, `br`, `gzip` en een willekeurige `Custom(&'static str)`-token. De gelijkheid van aangepaste tokens wordt vergeleken volgens de hoofdletterongevoelige vergelijking van HTTP-tokens, maar ze zijn nooit gelijk aan de ingebouwde varianten.
- `parse_content_encoding_buf` parst in één enkele doorloop de `Content-Encoding`-lijst naar een buffer die de aanroeper zelf beheert (een stackbuffer volstaat, zero-allocatie) en weigert niet-tokenwaarden, onbekende coderingen en een aantal lagen dat de resterende capaciteit overschrijdt; `parse_content_encoding_li` is een vergelijkbaar instappunt dat de waarden aan een `Vec` toevoegt.
- `negotiate_accept_encoding` implementeert RFC 9110 §12.5.3, waarbij alle statusinformatie op de stack wordt bewaard. Een exacte codering overschrijft `*`, `q=0` wordt expliciet afgewezen, ongeldige `q`-waarden worden overgeslagen en bij gelijke prioriteit wint de optie die het eerst in de `pref_li`-lijst van de server staat; `*` verleent alleen toestemming en het resultaat is altijd een element uit de voorkeurslijst.
- `Codec`, `OneShotEncoder`, `StreamEncoder` en `StreamDecoder` worden allemaal statisch ingeschakeld. `CodecChain` combineert willekeurige lagen met `NoCodec` als eindpunt, zonder `Box<dyn ...>`.
- `DecodeLimit` beperkt het sliding window, de cumulatieve uitvoer en het aantal geneste lagen voordat onbetrouwbare bytes de coderings- of decoderingsmodule bereiken.
- Zstandard gebruikt `mzstd`, waarbij expliciet `window_log <= 23` wordt ingesteld (de limiet van 8 MiB uit RFC 9659, verplicht sinds Chrome 123+ en Firefox 126+), en `ZSTD_e_flush` wordt aangewend voor synchrone flushes.
- Brotli gebruikt `brotli`, met een quality-bereik van `0..=11` en `lgwin <= 22`; gzip en RFC 1950 zlib (`deflate`) delen de pure Rust-backend `zlib-rs` van `flate2`. Codering en decodering schrijven rechtstreeks naar de doelcapaciteit om overbodige kopieën te vermijden; gzip ondersteunt bovendien meerdere leden en laat alle leden dezelfde uitvoerbudget delen.
- `default-features = false` linkt geen enkele compressiebackend. `zstd` en `br` kunnen zonder `std` worden gebouwd; `gzip` en `deflate` vereisen `std`, omdat `flate2` geen `no_std`-modus heeft.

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

## Interfaces

- Coderingstokens: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (voegt elk herhaald veldwaarden achtereenvolgens samen in dezelfde buffer).
- Onderhandeling: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Coderings- en decoderingstrait: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statische combinaties: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Limieten: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Ingebouwde algoritmen (afhankelijk van feature-flags): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (vereist dat de `deflate`-feature is ingeschakeld; wordt niet toegevoegd aan de standaardonderhandelingslijst).
- Fouten: `CompressError`.
