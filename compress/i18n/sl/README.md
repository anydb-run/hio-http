[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angleščina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Preproščena kitajščina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Pogodba o HTTP kodiranju vsebine, skupna za odjemalca in strežnik hio.

Ta paket skrbi le za tri stvari, ki jih potrebuje vsaka končna točka HTTP, vendar jih paket, ki obravnavi zgolj žični protokol, ne bi smel vključevati: žetone kodiranja iz RFC 9110, soglasovalnik `Accept-Encoding` ter vmesnike za kodiranje in dekodiranje brez `dyn` s postavitvami za Zstandard, Brotli in gzip. Nahaja se nad paketom, ki temelji zgolj na sintaksi, in pod paketoma `hio_srv` ter `hio_req`, zato razčlenjevanje samih polj ne zahteva prisilne vključitve razčlenjevanja okvirjev ali runtimea.

## Ključne značilnosti

- `Encoding` predstavlja `identity`, `zstd`, `br`, `gzip` in poljuben `Custom(&'static str)` žeton. Enakost lastnih žetonov se določa po primerjanju, ki ni občutljivo na velikost znakov, kot zahtevajo HTTP žetoni, vendar se ne enačijo z vgrajenimi različicami.
- `parse_content_encoding_buf` v enem prehodu razčleni seznam `Content-Encoding` v predpomnilnik kličočega koda (zadostuje že tisti na skladu, brez alokacij), pri čemer zavrne ne-žetone, neznana kodiranja in več stopenj, kot preostaja prostora; `parse_content_encoding_li` je enakovreden vhodni funkciji, ki podatke dodaja v `Vec`.
- `negotiate_accept_encoding` implementira RFC 9110 §12.5.3, pri čemer je ves stanje na skladu. Natančna kodiranja nadomestijo `*`, `q=0` pomeni izrecno zavrnitev, neveljavne vrednosti `q` povzročijo preskok zadevnega elementa, pri enaki teži pa zmaga tisti, ki je v seznamu prednostnih nastavitev strežnika `pref_li`; `*` dodeli le utež, rezultat pa je vedno element iz seznama prednostnih nastavitev.
- `Codec`, `OneShotEncoder`, `StreamEncoder` in `StreamDecoder` se vsi statično razporejajo. `CodecChain` poljubne stopnje povezuje z `NoCodec` kot končnim elementom, brez potrebe po `Box<dyn ...>`.
- `DecodeLimit` omejuje drseče okno, kumulativni izhod in globino gnezdenja, preden nezaupljivi bajti vstopijo v kodirnik ali dekodirnik.
- Zstandard uporablja `mzstd`, pri čemer je eksplicitno nastavljeno `window_log <= 23` (zgornja meja 8 MiB iz RFC 9659, obvezna v Chrome 123+ in Firefox 126+), sinhrono praznjenje pa se izvaja z `ZSTD_e_flush`.
- Brotli uporablja `brotli` z obsegom kakovosti `0..=11` in `lgwin <= 22`; gzip in zlib iz RFC 1950 (`deflate`) skupaj uporabljata čistorustovski zaledni modul `zlib-rs` iz `flate2`. Kodiranje in dekodiranje potekata neposredno v ciljni prostor, s čimer se izognemo odvečnim kopiranjem; gzip podpira več članov, pri čemer vsi delijo isti izhodni proračun.
- `default-features = false` ne poveže nobenega zalednega modula za stiskanje. `zstd` in `br` je mogoče zgraditi brez `std`; `gzip` in `deflate` zahtevata `std`, saj `flate2` nima načina `no_std`.

## Uporaba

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

## Vmesniki

- Žetoni kodiranja: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (vsako ponovljeno vrednost glave zaporedoma združi v isti predpomnilnik).
- Soglasovanje: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Vmesniki za kodiranje in dekodiranje: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statične kombinacije: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Omejitve: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Vgrajeni algoritmi (odvisno od vklopljenih značilnosti): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (zahteva vklop značilnosti `deflate`, se ne vključi v privzeti seznam soglasovanja).
- Napake: `CompressError`.
