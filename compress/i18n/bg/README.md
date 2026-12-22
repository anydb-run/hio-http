[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Английски](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Опростен китайски](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Съвместен за клиента и сървъра на hio протокол за кодиране на HTTP съдържание.

Този пакет отговаря само за три неща, необходими на всеки HTTP крайна точка, но които пакетът с чистия протоколен синтаксис не би трябвало да включва: токени за кодиране по RFC 9110, споразумител за `Accept-Encoding` и trait за кодиране/декодиране без `dyn`, както и реализации за Zstandard, Brotli и gzip. Той се намира над пакета с чистия синтаксис, но под `hio_srv` и `hio_req`, поради което разглобяването само на полета не принуждава към включване на кодиране/декодиране на рамки или на runtime.

## Основни характеристики

- `Encoding` представлява `identity`, `zstd`, `br`, `gzip` и произволен `Custom(&'static str)` токен. Равенството между потребителски токени се определя според несензитивното към регистър сравнение на HTTP токени, но те не са равни на вградените варианти.
- `parse_content_encoding_buf` разглобява списъка `Content-Encoding` при едно преминаване към буфер, предоставен от повикващия (достатъчен е стекът, без разпределяне), като отхвърля не-токени, неизвестни кодирания и брой слоеве, надхвърлящ останалия капацитет; `parse_content_encoding_li` е аналогична входна точка, която добавя резултатите към `Vec`.
- `negotiate_accept_encoding` реализира RFC 9110 §12.5.3, като цялото състояние се държи на стека. Точното кодиране покрива `*`, `q=0` се отхвърля явно, невалидният `q` пропуска съответния елемент, а при еднаква тежест печели този, който е по-напред в `pref_li` на сървъра; `*` само предоставя право на избор, а резултатът винаги е елемент от предпочитания списък.
- `Codec`, `OneShotEncoder`, `StreamEncoder` и `StreamDecoder` се разпределят статично. `CodecChain` комбинира произволен брой слоеве с `NoCodec` като крайен елемент, без да се налага `Box<dyn ...>`.
- `DecodeLimit` ограничава плъзгащия се прозорец, натрупания изход и дълбочината на вложените слоеве, преди недоверените байтове да влязат в кодера или декодера.
- Zstandard използва `mzstd`, като явно задава `window_log <= 23` (горната граница от 8 MiB по RFC 9659, задължителна за Chrome 123+ и Firefox 126+) и принуждава синхронното изчистване чрез `ZSTD_e_flush`.
- Brotli използва `brotli`, с диапазон на качеството `0..=11` и `lgwin <= 22`; gzip и zlib по RFC 1950 (`deflate`) споделят чистия Rust бекенд `zlib-rs` на `flate2`. Кодирането и декодирането записват директно в целевия капацитет, за да се избегнат излишни прехвърляния, като gzip поддържа множество членове и позволява на всички да споделят един и същ бюджет за изхода.
- `default-features = false` не свързва никакви бекенди за компресия. `zstd` и `br` могат да бъдат компилирани без `std`; `gzip` и `deflate` изискват `std`, тъй като `flate2` няма режим `no_std`.

## Използване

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

## Интерфейси

- Токени за кодиране: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (обединява последователно всяко повторно появяващо се стойност на заглавката в един и същ буфер).
- Споразумение: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Trait за кодиране/декодиране: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Статични комбинации: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Ограничения: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Вградени алгоритми (в зависимост от включените функции): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (изисква включена функция `deflate`, не се добавя към списъка по подразбиране за споразумение).
- Грешки: `CompressError`.
