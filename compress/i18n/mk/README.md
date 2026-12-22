[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Англиски](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Поедноставен кинески](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Заедничкиот договор за HTTP кодирање на содржината меѓу клиентот и серверот на hio.

Овој пакет е задолжен само за три работи што секоја HTTP крајна точка им е потребна, а чистиот линиски протоколен пакет не треба да ги презема: токени за кодирање според RFC 9110, механизам за договарање на `Accept-Encoding` и Trait за кодирање/декодирање без `dyn`, како и имплементациите за Zstandard, Brotli и gzip. Тој се наоѓа над пакетот со чиста граматика, а под `hio_srv` и `hio_req`, па затоа парсирањето само на сечки од полиња не принудува воведување кодирање/декодирање на рамки или runtime.

## Клучни карактеристики

- `Encoding` ги претставува токени `identity`, `zstd`, `br`, `gzip` и произволен `Custom(&'static str)` token. Еднаквоста на сопственичките токени се споредува без разлика на големината на буквите, според правилата за HTTP токени, но тие не се еднакви на вградените варијанти.
- `parse_content_encoding_buf` во едно поминување ја парсира листата `Content-Encoding` во сопствениот буфер на повикувачот (доволно е да биде на стека, нула алокации), отфрлајќи не-токени, непознати кодирања и повеќе слоеви од преостанатиот капацитет; `parse_content_encoding_li` е ист влезен метод што додава во `Vec`.
- `negotiate_accept_encoding` ја имплементира RFC 9110 §12.5.3, при што целата состојба останува на стека. Прецизните кодирања го покриваат `*`, `q=0` експлицитно се отфрла, неважечките вредности на `q` ја преминуваат ставката, а при иста тежина победува она според редоследот во `pref_li` на серверот; `*` добива само тежина, а резултатот секогаш е елемент од листата на преференции.
- `Codec`, `OneShotEncoder`, `StreamEncoder` и `StreamDecoder` сите користат статичка диспачија. `CodecChain` комбинира произволен број слоеви со `NoCodec` како краен елемент, без потреба од `Box<dyn ...>`.
- `DecodeLimit` ги ограничува лизгачкиот прозорец, акумулираниот излез и бројот на вгнездени слоеви пред неповерливи бајти да влезат во кодирачот/декодирачот.
- Zstandard користи `mzstd`, со експлицитно зададено `window_log <= 23` (горна граница од 8 MiB според RFC 9659, задолжителна во Chrome 123+ и Firefox 126+), а синхроното освежување се поттикнува со `ZSTD_e_flush`.
- Brotli користи `brotli`, со опсег на квалитет `0..=11` и `lgwin <= 22`; gzip и RFC 1950 zlib (`deflate`) го делат чистото Rust позадинско решение `zlib-rs` на `flate2`; кодирањето и декодирањето директно пишуваат во целната капацитетност за да се избегнат непотребни копирања, при што gzip поддржува повеќе членови и им дозволува на сите членови да ја делат истата буџетска рамка за излезот.
- `default-features = false` не поврзува ниту едно позадинско решение за компресија. `zstd` и `br` може да се изградат без `std`; `gzip` и `deflate` подразбираат `std`, бидејќи `flate2` нема режим `no_std`.

## Употреба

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

- Токени за кодирање: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (кои последователно ги спојуваат сите вредности на полињата што се појавуваат повеќепати во истиот буфер).
- Договарање: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Traits за кодирање/декодирање: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Статички комбинации: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Ограничувања: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Вградени алгоритми (според прекинувачите на карактеристиките): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (е потребно да се овозможи карактеристиката `deflate`, не се додаваат во списокот за стандардно договарање).
- Грешки: `CompressError`.
