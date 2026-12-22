[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Английский](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Упрощённый китайский](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Соглашение по кодированию содержимого HTTP, общее для клиентской и серверной частей hio.

Этот пакет отвечает только за три задачи, необходимые каждой HTTP-точке, но не принадлежащие к чисто линковому протоколу: токены кодировки RFC 9110, согласователь `Accept-Encoding` и трейты кодирования/декодирования без `dyn` с реализациями Zstandard, Brotli и gzip. Он расположен над пакетом чистой грамматики и ниже `hio_srv` и `hio_req`, поэтому парсер полей, работающий только со срезами, не вынужден подключать кодирование/декодирование фреймов или среду выполнения.

## Основные особенности

- `Encoding` представляет токены `identity`, `zstd`, `br`, `gzip`, а также произвольный токен вида `Custom(&'static str)`. Равенство пользовательских токенов проверяется без учёта регистра (как для HTTP-токенов), однако они не считаются равными встроенным вариантам.
- `parse_content_encoding_buf` за один проход разбирает список `Content-Encoding` в буфер, выделенный вызывающей стороной (достаточно стека, без выделения памяти), и отклоняет не-токены, неизвестные кодировки и число уровней, превышающее оставшийся объём; `parse_content_encoding_li` — аналогичная точка входа, добавляющая результаты в `Vec`.
- `negotiate_accept_encoding` реализует RFC 9110 §12.5.3, все состояния находятся в стеке. Точные кодировки перекрывают `*`, `q=0` является явным отклонением, некорректное `q` пропускает запись, при равных весах побеждает запись из `pref_li` сервера в указанном порядке; `*` только предоставляет право, а результат всегда является элементом списка предпочтений.
- `Codec`, `OneShotEncoder`, `StreamEncoder` и `StreamDecoder` полностью используют статическую диспетчеризацию. `CodecChain` объединяет произвольное число уровней с `NoCodec` в качестве завершающего элемента без необходимости `Box<dyn ...>`.
- `DecodeLimit` ограничивает скользящее окно, накопленный объём вывода и глубину вложенности до того, как недоверенные байты попадут в кодировщик/декодировщик.
- Для Zstandard используется `mzstd` с явным указанием `window_log <= 23` (верхний предел 8 МиБ из RFC 9659, обязательный для Chrome 123+ и Firefox 126+), а синхронные сбросы управляются через `ZSTD_e_flush`.
- Для Brotli используется `brotli` с диапазоном качества `0..=11` и `lgwin <= 22`; для gzip и zlib из RFC 1950 (`deflate`) используется чистый Rust-бэкенд `zlib-rs` из `flate2`. Кодирование и декодирование выполняются непосредственно в целевой буфер, что исключает лишние копии; при этом gzip поддерживает несколько записей и позволяет всем им совместно использовать один бюджет вывода.
- `default-features = false` не подключает ни один бэкенд сжатия. `zstd` и `br` можно собрать без `std`; `gzip` и `deflate` требуют `std`, поскольку у `flate2` нет режима `no_std`.

## Использование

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

## Интерфейсы

- Токены кодировки: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (последовательно объединяет все значения повторяющегося заголовка в один буфер).
- Согласование: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Трейты кодирования/декодирования: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Статические комбинации: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Ограничения: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Встроенные алгоритмы (включаются через фичи): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (требуется включение фичи `deflate`, не добавляется в список согласования по умолчанию).
- Ошибки: `CompressError`.
