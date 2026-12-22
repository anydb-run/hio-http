[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![енглески](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![поједностављени кинески](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Уговор за HTTP кодирање садржаја који деле hio клијент и сервер.

Овај пакет је задужен искључиво за три ствари које су потребне сваком HTTP крајњој тачки, али које чист пакет линијског протокола не би требало да обухвата: токене кодирања из RFC 9110, споразумевач за `Accept-Encoding` и traitове за кодирање и декодирање без иједне `dyn` реализације, уз реализације за Zstandard, Brotli и gzip. Пакет се налази изнад пакета чисте синтаксе, а испод `hio_srv` и `hio_req`, па парсирање поља у облику сечива не приморава увођење кодирања/декодирања оквира ни рунтајма.

## Кључне карактеристике

- `Encoding` представља токене `identity`, `zstd`, `br`, `gzip` и произвољне `Custom(&'static str)`. Једнакост прилагођених токена утврђује се према HTTP правилу да се велико и мало слово не разликују, али се они не сматрају једнаким уграђеним варијантама.
- `parse_content_encoding_buf` једним преласком парсира листу `Content-Encoding` у буфер који припада позивачу (може бити на стеку, без алокација), одбацујући нетокене, непозната кодирања и више нивоа од преосталог капацитета; `parse_content_encoding_li` представља исти улазни метод који податке дописује у `Vec`.
- `negotiate_accept_encoding` реализује RFC 9110 §12.5.3, при чему се целокупно стање чува на стеку. Прецизно кодирање покрива `*`, `q=0` се изричито одбацује, неважећи `q` изоставља одговарајући елемент, а при једнакој тежини побеђује онај који се први налази у `pref_li` сервера; `*` се само овлашћује, па је резултат увек један од елемената у листи преференција.
- `Codec`, `OneShotEncoder`, `StreamEncoder` и `StreamDecoder` сви се статички распоређују. `CodecChain` повезује произвољан број слојева са `NoCodec` као завршним елементом, без потребе за `Box<dyn ...>`.
- `DecodeLimit` ограничава клизни прозор, укупни излаз и уложеност слојева пре него што непоуздани бајтови уђу у кодирач или декодирач.
- Zstandard користи `mzstd`, при чему се изричито поставља `window_log <= 23` (граница од 8 MiB из RFC 9659, обавезна у Chrome 123+ и Firefox 126+), а синхрона испирања покрећу се помоћу `ZSTD_e_flush`.
- Brotli користи `brotli`, са опсегом квалитета `0..=11` и `lgwin <= 22`; gzip и zlib из RFC 1950 (`deflate`) деле `zlib-rs` бекенд у чистом Rust-у из `flate2`, при чему се кодирање и декодирање директно записују у циљни капацитет како би се избегле непотребне копије. gzip подржава више чланова и омогућава свим члановима да деле исти буџет излаза.
- `default-features = false` не повезује ниједан бекенд за компресију. `zstd` и `br` могу се компилирати без `std`; `gzip` и `deflate` подразумевају `std`, јер `flate2` нема `no_std` режим.

## Коришћење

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

## Интерфејси

- Токени кодирања: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (који свако поновљено појављивање вредности заглавља по редоследу спаја у исти буфер).
- Споразумевање: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Traitови за кодирање и декодирање: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Статичке комбинације: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Ограничења: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Уграђени алгоритми (у зависности од омогућених функција): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (захтева омогућавање функције `deflate` и не улази у подразумевану листу споразумевања).
- Грешке: `CompressError`.
