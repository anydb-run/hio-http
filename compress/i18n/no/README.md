[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engelsk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![forenklet kinesisk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

En felles avtale for HTTP-innholdskoding som brukes av både hio-klient og hio-server.

Denne pakken håndterer bare tre oppgaver som ethvert HTTP-endepunkt trenger, men som en ren protokollpakke ikke bør bære: kodingstokener i henhold til RFC 9110, en `Accept-Encoding`-forhandler samt koding/adekodingstraiter uten bruk av `dyn` og implementasjoner for Zstandard, Brotli og gzip. Den ligger over den rene grammatikkpakken, men under `hio_srv` og `hio_req`, slik at parsing av et felt som en slice ikke tvinger med seg rammekoding, -dekoding eller runtime-avhengigheter.

## Hovedegenskaper

- `Encoding` representerer tokenene `identity`, `zstd`, `br`, `gzip` samt eventuelle `Custom(&'static str)`-tokener. Egendefinerte tokener sammenlignes med stor-/litenbokstavuavhengig matching av HTTP-tokener, men blir aldri like med de innebygde variantene.
- `parse_content_encoding_buf` analyserer listen i `Content-Encoding` i én enkelt gjennomgang og lagrer resultatet i en buffer som anroperen selv disponerer (en stabelbuffer er tilstrekkelig, null allokeringer). Den avviser verdier som ikke er tokener, ukjente kodingsmetoder og flere kodingslag enn den gjenværende kapasiteten tillater. `parse_content_encoding_li` tilbyr samme funksjonalitet, men legger verdiene til i en `Vec`.
- `negotiate_accept_encoding` implementerer RFC 9110 §12.5.3, med all tilstandsbehandling på stabelen. Nøyaktige kodingsmetoder dekker `*`, `q=0` avvises uttrykkelig, ugyldige `q`-verdier fører til at oppføringen hoppes over, og ved lik prioritet vinner den som står først i serverens `pref_li`. `*` tildeles bare prioritet; resultatet er alltid et element fra preferanselista.
- `Codec`, `OneShotEncoder`, `StreamEncoder` og `StreamDecoder` disponeres alle statisk. `CodecChain` kombinerer et valgfritt antall lag med `NoCodec` som avsluttende enhet, uten behov for `Box<dyn ...>`.
- `DecodeLimit` begrenser glidevinduet, den kumulative utdataen og antallet nestede lag før upålitelige bytes sendes inn i koderen eller dekoderen.
- Zstandard bruker `mzstd` og skriver uttrykkelig `window_log <= 23` (8 MiB-grensen i RFC 9659, som er obligatorisk i Chrome 123+ og Firefox 126+), samtidig som synkron oppdatering styres med `ZSTD_e_flush`.
- Brotli bruker `brotli`, med kvalitetsområde `0..=11` og `lgwin <= 22`; gzip og RFC 1950 zlib (`deflate`) deler den rene Rust-baserte `zlib-rs`-backenden fra `flate2`. Koding og dekoding skriver direkte til målkapasiteten for å unngå unødvendige kopieringer, der gzip støtter flere medlemmer som alle deler samme utdatamål.
- `default-features = false` kobler ikke til noen komprimeringsbackend. `zstd` og `br` kan bygges uten `std`; `gzip` og `deflate` medfører `std`, fordi `flate2` ikke har en `no_std`-modus.

## Bruk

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

## Grensesnitt

- Kodingstokener: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf` og `parse_content_encoding_field_li` (slår sammen hver forekomst av feltverdien én etter én i samme buffer).
- Forhandling: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned` og `NEGOTIATE_MAX_PREF`.
- Traits for koding og dekoding: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder` og `DecodeStep`.
- Statisk kombinasjon: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder` og `PassDecoder`.
- Begrensninger: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE` og `DEFAULT_MAX_LAYER_CNT`.
- Innebygde algoritmer (styrt av funksjonsbrytere): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (krever at funksjonen `deflate` er aktivert; inkluderes ikke i standardforhandlingslisten).
- Feil: `CompressError`.
