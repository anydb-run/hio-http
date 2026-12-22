[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engelsk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![forenkla kinesisk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio-klienten og -tenaren delar denne HTTP-kontrakten for innhaldskoding.

Denne pakken tek seg berre av tre oppgåver som kvart HTTP-endepunkt treng, men som reine linjeprotokollpakkar ikkje bør handtere: token for RFC 9110-koding, ein `Accept-Encoding`-forhandlar, og traitar for koding og dekoding utan noko `dyn`, samt implementasjonar for Zstandard, Brotli og gzip. Han ligg over den reine grammatikkpakken og under `hio_srv` og `hio_req`, slik at parsing av berre felt-slicear ikkje tvingar med seg rammekoderar eller runtime.

## Hovudtrekk

- `Encoding` representerer `identity`, `zstd`, `br`, `gzip` og valfrie `Custom(&'static str)`-token. Likskap for tilpassa token blir avgjord med storleiksukjensleg samanlikning i samsvar med HTTP-token, men dei er ikkje like med dei innebygde variantane.
- `parse_content_encoding_buf` parsar `Content-Encoding`-lista i éin gjennomgang og skriv inn i ein buffer eigd av kallaren (ein stabelbuffer er nok, null allokering), og avviser ikkje-token, ukjende kodingar og fleire lag enn det attverande kapasiteten tillèt. `parse_content_encoding_li` er den same inngangen, men legg resultatet til ein `Vec`.
- `negotiate_accept_encoding` implementerer RFC 9110 §12.5.3, med all tilstand halden på stabelen. Eksakte kodingar dekkjer `*`, `q=0` blir avvist uttrykkeleg, ugyldig `q` hoppar over posten, og ved same vekt vinn posten som står først i tenaren sin `pref_li`. `*` får berre fullmakt; resultatet er alltid eit element frå preferanselisten.
- `Codec`, `OneShotEncoder`, `StreamEncoder` og `StreamDecoder` blir alle statisk dispatcha. `CodecChain` kombinerer valfrie lag med `NoCodec` som avsluttande element, utan behov for `Box<dyn ...>`.
- `DecodeLimit` avgrensar glidevindauge, kumulativt utdata og talet på fletta lag før utrulege byte kjem inn i koderaren eller dekoderaren.
- Zstandard bruker `mzstd`, med uttrykkeleg `window_log <= 23` (8 MiB-grensa i RFC 9659, som er obligatorisk for Chrome 123+ og Firefox 126+), og driv synkron oppdatering med `ZSTD_e_flush`.
- Brotli nyttar `brotli` med kvalitetsområde `0..=11` og `lgwin <= 22`; gzip og RFC 1950 zlib (`deflate`) deler den reine Rust-backend-en `zlib-rs` frå `flate2`, og koding og dekoding skriv direkte inn i målkapasiteten for å unngå overflødige kopier; gzip støttar fleire medlemmar som alle deler det same utdata-budsjettet.
- `default-features = false` koplar ikkje inn nokon komprimeringsbackend. `zstd` og `br` kan byggjast utan `std`; `gzip` og `deflate` krev `std`, sidan `flate2` ikkje har nokon `no_std`-modus.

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

- Kodingstoken: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (slår kvar gong eit felt dukkar opp opp i same buffer).
- Forhandling: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Traitar for koding og dekoding: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statisk kombinasjon: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Avgrensingar: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Innbygde algoritmar (styrte med funksjonsbrytarar): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (krev at funksjonen `deflate` er aktivert; leggast ikkje inn i standardavtalen).
- Feil: `CompressError`.
