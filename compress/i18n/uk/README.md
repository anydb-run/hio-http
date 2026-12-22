[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Англійська](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Спрощена китайська](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Спільний для клієнта й сервера hio договір кодування вмісту HTTP.

Цей пакет відповідає лише за три речі, потрібні кожній HTTP-точці доступу, але невластиві пакету суцільного лініного протоколу: токени кодування за RFC 9110, узгоджувач `Accept-Encoding`, а також трейти кодування й декодування без жодного `dyn` і реалізації для Zstandard, Brotli та gzip. Він розташований вище за пакети чистої синтаксичної граматики й нижче за `hio_srv` та `hio_req`, тому розріз, що лише розбирає поля, не змушує підключати кодування й декодування кадрів або виконувальне середовище.

## Основні особливості

- `Encoding` позначає `identity`, `zstd`, `br`, `gzip` та будь-який власний токен `Custom(&'static str)`. Порівняння власних токенів на рівність здійснюється без урахування регістру (як для HTTP-токенів), однак вони ніколи не дорівнюватимуть вбудованим варіантам.
- `parse_content_encoding_buf` за один прохід розбирає список `Content-Encoding` у буфер, виділений викликачем (достатньо стека, нульове виділення), і відхиляє не-токени, невідомі кодування та кількість рівнів, що перевищує залишкову місткість; `parse_content_encoding_li` — це аналогічний вхідний точковий інтерфейс, що дописує результати до `Vec`.
- `negotiate_accept_encoding` реалізує RFC 9110 §12.5.3, весь стан зберігається у стеку. Точне кодування перекриває `*`, `q=0` відхиляється явно, некоректне значення `q` призводить до пропуску відповідного елемента, а за однакової ваги перемагає той, що стоїть першим у списку `pref_li` сервера; `*` лише надає право на використання, і результатом завжди є елемент із уподобаного списку.
- `Codec`, `OneShotEncoder`, `StreamEncoder` та `StreamDecoder` повністю використовують статичне розподілення. `CodecChain` поєднує довільну кількість рівнів із `NoCodec` як завершальним елементом, без потреби у `Box<dyn ...>`.
- `DecodeLimit` обмежує ковзне вікно, накопичений обсяг вихідних даних і кількість вкладених рівнів до того, як недостовірні байти потраплять до кодера чи декодера.
- Для Zstandard використовується `mzstd`, явно встановлюється `window_log <= 23` (стеля 8 MiB за RFC 9659, обов'язкова для Chrome 123+ та Firefox 126+), а синхронне спорожнення здійснюється за допомогою `ZSTD_e_flush`.
- Для Brotli використовується `brotli` з діапазоном якості `0..=11` і `lgwin <= 22`; gzip і zlib за RFC 1950 (`deflate`) спільно використовують чистий Rust-бекенд `zlib-rs` із `flate2`. Кодування та декодування пишуться безпосередньо в цільовий буфер відповідної місткості, щоб уникнути зайвих копій; gzip підтримує кілька членів, і всі вони спільно використовують один бюджет вихідного буфера.
- `default-features = false` не підключає жоден бекенд стиснення. `zstd` і `br` можна зібрати без `std`; `gzip` і `deflate` вимагають `std`, оскільки в `flate2` немає режиму `no_std`.

## Використання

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

## Інтерфейси

- Токени кодування: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (послідовно об'єднує кожне значення повторюваного заголовка в один буфер).
- Узгодження: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Трейти кодування й декодування: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Статичні комбінації: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Обмеження: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Вбудовані алгоритми (вмикаються через прапорці особливостей): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (потрібно увімкнути особливість `deflate`; до списку узгодження за замовчуванням не входить).
- Помилки: `CompressError`.
