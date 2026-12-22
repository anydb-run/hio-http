[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angličtina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Jednoduchá čínština](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Zmluva o kódovaní obsahu HTTP spoločná pre klienta a server hio.

Tento balíček zodpovedá iba za tri úlohy, ktoré potrebuje každý koncový bod HTTP, no ktoré by čistý balíček liniového protokolu nemal obsahovať: tokeny kódovania podľa RFC 9110, dohadovač `Accept-Encoding` a traity na kódovanie a dekódovanie bez `dyn` spolu s implementáciami pre Zstandard, Brotli a gzip. Nachádza sa nad balíčkom čistej gramatiky a pod `hio_srv` a `hio_req`, takže parsovanie reťazcových polí vás nenúti zavádzať kódovanie a dekódovanie rámčekov ani runtime.

## Hlavné vlastnosti

- `Encoding` vyjadruje tokeny `identity`, `zstd`, `br`, `gzip` a ľubovoľný `Custom(&'static str)`. Rovnosť vlastných tokenov sa určuje bez ohľadu na veľkosť písmen podľa pravidiel HTTP tokenov, no neli sa s vstavanými variantmi.
- `parse_content_encoding_buf` pri jedinom prechode parsuje zoznam `Content-Encoding` do vyrovnávacej pamäte volajúceho (stačí zásobník, bez alokácie) a odmieta neplatné tokeny, neznáme kódovania aj počet vrstiev presahujúci zostávajúcu kapacitu; `parse_content_encoding_li` je rovnaký vstupný bod, ktorý údaje pripája do `Vec`.
- `negotiate_accept_encoding` implementuje RFC 9110 § 12.5.3, pričom celý stav zostáva na zásobníku. Presné kódovania prevyšujú `*`, `q=0` sa explicitne odmieta, neplatné hodnoty `q` danú položku preskočia a pri rovnakej váhe rozhoduje poradie z `pref_li` na serveri; `*` iba udeli váhu a výsledkom je vždy prvok zo zoznamu preferencií.
- `Codec`, `OneShotEncoder`, `StreamEncoder` a `StreamDecoder` využívajú výlučne statickú dispečerizáciu. `CodecChain` kombinuje ľubovoľný počet vrstiev s `NoCodec` ako koncovým prvkom, bez potreby `Box<dyn ...>`.
- `DecodeLimit` obmedzuje posuvné okno, kumulatívny výstup a počet vnorených vrstiev skôr, než nedôveruhodné bajty vstúpia do kódovača alebo dekódovača.
- Zstandard používa `mzstd` a explicitne zapisuje `window_log <= 23` (horná hranica 8 MiB podľa RFC 9659, ktorú vynucujú Chrome 123+ a Firefox 126+), pričom synchronizované uvoľnenie riadi `ZSTD_e_flush`.
- Brotli používa `brotli`, rozsah kvality `0..=11`, `lgwin <= 22`; gzip a RFC 1950 zlib (`deflate`) zdieľajú čistý Rustový backend `zlib-rs` knižnice `flate2`; kódovanie aj dekódovanie zapisuje priamo do cieľovej kapacity, čím sa predchádza zbytočným kópiám. Pri gzip je podporované viac členov a všetci členovia zdieľajú rovnaký rozpočet výstupu.
- `default-features = false` neinklinuje žiadny kompresný backend. `zstd` a `br` sa dajú zostaviť bez `std`; `gzip` a `deflate` implikujú `std`, pretože `flate2` nemá režim `no_std`.

## Použitie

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

## Rozhranie

- Tokeny kódovania: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (každú opakujúcu sa hodnotu hlavičky postupne zlúči do tej istej vyrovnávacej pamäte).
- Dohadzovanie: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Traity na kódovanie a dekódovanie: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statické kombinácie: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Obmedzenia: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Vstavané algoritmy (podľa prepínačov funkcií): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (vyžaduje aktiváciu funkcie `deflate`, nie je zaradené do zoznamu predvolenej dohody).
- Chyby: `CompressError`.
