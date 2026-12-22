[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Svenska](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

HTTP-innehållskodningskontrakt delat mellan hio-klienter och servrar.

Detta paket tar sig enbart an tre saker som varje HTTP-slutpunkt behöver men som ett rent linje-protokollspaket bör undvika: RFC 9110-kodningstokens, en `Accept-Encoding`-förhandlare samt kodnings-/avkodningstraiter utan `dyn` med implementeringar för Zstandard, Brotli och gzip. Paketet ligger ovanför det rena grammatikpaketet och under `hio_srv` och `hio_req`, så att en skiva som enbart parsar fält tvingas inte att medföra ramkodning eller körtid.

## Nyckelfunktioner

- `Encoding` representerar `identity`, `zstd`, `br`, `gzip` samt godtyckliga `Custom(&'static str)`-tokens. Jämlikhet för anpassade tokens jämförs skiftlägesokänsligt enligt HTTP-tokenreglerna men motsvarar aldrig inbyggda varianter.
- `parse_content_encoding_buf` parsar en `Content-Encoding`-lista i en enda genomgång till anroparens egna buffert (stackbaserad, noll allokeringar) och avserjar icke-tokens, okända kodningar samt fler lager än kvarvarande kapacitet; `parse_content_encoding_li` är motsvarande inngång som tillfogar till en `Vec`.
- `negotiate_accept_encoding` implementerar RFC 9110 §12.5.3 med all tillstånd på stacken. Exakta kodningar åsidosätter `*`, `q=0` avvisar explicit, ogiltiga `q` hoppar över posten, och vid lika vikt avgörs ordningen utifrån serverns `pref_li`; `*` tilldelar enbart vikt och resultatet är alltid ett element ur preferenslistan.
- `Codec`, `OneShotEncoder`, `StreamEncoder` och `StreamDecoder` är alla statiskt dispatchade. `CodecChain` kombinerar godtyckliga lager med `NoCodec` som terminalenhet, utan `Box<dyn ...>`.
- `DecodeLimit` sätter tak på glidfönster, ackumulerad utmatning och antal nästlningsskikt innan icke-förtroendebarra byte når koden.
- Zstandard använder `mzstd` med explicit skriven `window_log <= 23` (RFC 9659:s 8 MiB-tak, tvunget i Chrome 123+ och Firefox 126+) och synkron flushing via `ZSTD_e_flush`.
- Brotli använder `brotli`, med kvalitetsintervall `0..=11` och `lgwin <= 22`; gzip och RFC 1950 zlib (`deflate`) delar `flate2`s rena Rust-baserade `zlib-rs`-backend. Kodning och avkodning skrivs direkt till målkapaciteten för att undvika onödiga kopieringar, där gzip stöder flera medlemmar och alla medlemmar delar samma utdatabudget.
- `default-features = false` länkar inte till någon komprimeringsbackend. `zstd` och `br` kan byggas utan `std`; `gzip` och `deflate` innebär `std`, eftersom `flate2` saknar ett `no_std`-läge.

## Användning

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

## Gränssnitt

- Kodningstokens: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (slår samman varje upprepande fältvärde sekventiellt i samma buffert).
- Förhandling: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Kodnings-/avkodningstraiter: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statisk komposition: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Begränsningar: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Inbyggda algoritmer (via funktionsflaggor): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (kräver att funktionsflaggan `deflate` aktiveras, tillägs inte i den förvalda förhandlingslistan).
- Fel: `CompressError`.
