[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angla](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Simpligita Ĉina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Kunhava kontrakto pri HTTP-inenhavaj kodadoj, uzata de la kliento kaj la servilo de hio.

Ĉi tiu pakaĵo respondecas nur pri tri aferoj, kiujn ĉiu HTTP-fina punkto bezonas, sed kiujn pura linia-protokola pakaĵo ne devus porti: kodajn jetonojn laŭ RFC 9110, interkonsentilon por `Accept-Encoding`, kaj kodadajn/alkodadajn trajtojn sen `dyn`-referencoj, kun realigoj por Zstandard, Brotli kaj gzip. Ĝi situas super la pura-sintaksa pakaĵo sed sub `hio_srv` kaj `hio_req`, do la analizo de nur kampaj tranĉaĵoj ne devigas enkonduki kadran kodadon/alkodadon aŭ rultempon.

## Ĉefaj ecoj

- `Encoding` reprezentas `identity`, `zstd`, `br`, `gzip` kaj ajnan `Custom(&'static str)`-jetonon. La ekvaleco de ĉiujaraj jetonoj estas komparata senkonsidere al majuskliĝo laŭ la HTTP-jetona regulo, sed ili ne egalas al la enkonstruitaj variantoj.
- `parse_content_encoding_buf` per unuopa trapaso analizas la liston de `Content-Encoding` al la bufero de la alvokanto (staka bufero sufiĉas, nula alokado), rifuzante ne-jetonojn, nekonatajn kodadojn kaj tro multajn tavolojn rilate al la restanta kapacito; `parse_content_encoding_li` estas la sama enira punkto, kiu aldonas rezultojn al `Vec`.
- `negotiate_accept_encoding` realigas RFC 9110 §12.5.3, kun ĉiuj statoj sur la stako. Precizaj kodadoj kovras `*`, `q=0` eksplicite rifuzas, nevalida `q` preterlasas la koncernan elementon, kaj egalaj pezoj venkas laŭ la ordo de `pref_li` de la servilo; `*` nur atribuas rajton, kaj la rezulto ĉiam estas elemento el la prefera listo.
- `Codec`, `OneShotEncoder`, `StreamEncoder` kaj `StreamDecoder` ĉiuj estas statike distribuataj. `CodecChain` kombinas ajnan nombron da tavoloj kun `NoCodec` kiel fina elemento, sen bezono de `Box<dyn ...>`.
- `DecodeLimit` limigas la glitan fenestron, la akumulan eliron kaj la nestuman profundon antaŭ ol nefidindaj bajtoj eniras la kodadilon/alkodadilon.
- Zstandard uzas `mzstd`, eksplicite limigante `window_log <= 23` (la supro de 8 MiB laŭ RFC 9659, deviga por Chrome 123+ kaj Firefox 126+) kaj regante sinkronajn malŝargojn per `ZSTD_e_flush`.
- Brotli uzas `brotli`, kun kvalito en la intervalo `0..=11` kaj `lgwin <= 22`; gzip kaj RFC 1950 zlib (`deflate`) kune uzas la purrustan `zlib-rs`-malantaŭaĵon de `flate2`; kodado kaj alkodado skribas rekte en la celan kapaciton por eviti superfluajn kopiojn, kaj gzip subtenas plurajn membrojn, lasante ĉiujn membrojn dividi la saman eliran buĝeton.
- `default-features = false` ne ligas ajnan kompresan malantaŭaĵon. `zstd` kaj `br` povas esti konstruataj sen `std`; `gzip` kaj `deflate` postulas `std`, ĉar `flate2` ne havas `no_std`-reĝimon.

## Uzo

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

## Interfaco

- Kodaj jetonoj: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (kiu sinsekve kunigas ĉiun repete aperantan valoron de kampokapo en la saman buferon).
- Interkonsento: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Kodadaj/alkodadaj trajtoj: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statikaj kombinoj: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Limigoj: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Enkonstruitaj algoritmoj (laŭ ecoŝaltiloj): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (postulas aktivigitan `deflate`-econ kaj ne estas inkluzivita en la defaŭlta interkonsenta listo).
- Eraroj: `CompressError`.
