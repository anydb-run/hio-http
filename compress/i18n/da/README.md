[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engelsk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Forenklet kinesisk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

En fælles HTTP-inholdskodningskontrakt, som hio-klienten og -serveren deler.

Denne pakke har udelukkende ansvaret for tre ting, som ethvert HTTP-endpoint kræver, men som en ren linje-protokollpakke ikke bør bære: kodningstokens ifølge RFC 9110, en `Accept-Encoding`-forhandler samt en kodnings-/afkodningstrait uden `dyn` og implementeringer til Zstandard, Brotli og gzip. Den ligger over den rene grammatikpakke og under `hio_srv` og `hio_req`, så en modul, der kun analyserer felter, tvinges ikke til at medbringe ramme-kodning/-afkodning eller runtime.

## Hovedegenskaber

- `Encoding` repræsenterer `identity`, `zstd`, `br`, `gzip` samt ethvert `Custom(&'static str)`-token. Lighed for brugerdefinerede tokens afgøres ved en skilleladefølsig sammenligning af HTTP-tokens, men de er ikke ens med de indbyggede varianter.
- `parse_content_encoding_buf` analyserer `Content-Encoding`-listen i én gennemgang og skriver til en buffer, som kalderen selv råder over (stak er tilstrækkeligt, nul allokeringer). Den afviser ikke-tokens, ukendte kodninger og et antal lag, der overstiger den resterende kapacitet; `parse_content_encoding_li` er den samme indgang, men tilføjer til en `Vec`.
- `negotiate_accept_encoding` implementerer RFC 9110 §12.5.3, hvor al tilstand holdes på stakken. Præcise kodninger dækker `*`, `q=0` afvises eksplicit, ugyldige `q`-værdier springer posten over, og ved samme vægt vinder den, der står først i serverens `pref_li`; `*` tildeles kun vægt, og resultatet er altid et element fra preferenslisten.
- `Codec`, `OneShotEncoder`, `StreamEncoder` og `StreamDecoder` disponeres alle statisk. `CodecChain` kombinerer et vilkårligt antal lag med `NoCodec` som afsluttende enhed uden brug af `Box<dyn ...>`.
- `DecodeLimit` begrænser det glidende vindue, den kumulerede output og antallet af indlevede lag, før upålidelige bytes sendes ind i kodnings- eller afkodningsenheden.
- Zstandard anvender `mzstd` med eksplicit indstilling af `window_log <= 23` (8 MiB-grænsen i RFC 9659, som Chrome 123+ og Firefox 126+ kræver) og driver synkron opdatering med `ZSTD_e_flush`.
- Brotli bruger `brotli` med quality-interval `0..=11` og `lgwin <= 22`; gzip og RFC 1950 zlib (`deflate`) deler `flate2`s rene Rust-backend `zlib-rs`, hvor kodning og afkodning skrives direkte til målkapaciteten for at undgå unødvendige kopieringer; gzip understøtter flere medlemmer, som alle deler det samme outputbudget.
- `default-features = false` linker ingen komprimeringsbackend. `zstd` og `br` kan bygges uden `std`; `gzip` og `deflate` medfører `std`, fordi `flate2` ikke har en `no_std`-tilstand.

## Anvendelse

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

## Grænseflader

- Kodningstokens: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (slår hvert gentagen forekommende felt-header-værdi sammen i rækkefølge i samme buffer).
- Forhandling: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Kodnings-/afkodningstraiter: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statisk komposition: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Begrænsninger: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Indbyggede algoritmer (per feature): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (kræver, at featuren `deflate` er aktiveret; medtages ikke i standardforhandlingslisten).
- Fejl: `CompressError`.
