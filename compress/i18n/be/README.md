[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Англійская](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Спрошчаная кітайская](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Пагадненне аб HTTP-кадаванні зместу, агульнае для кліента і сервера hio.

Гэты пакет адказвае толькі за тры рэчы, якія патрэбныя кожнаму HTTP-канчатковай кропцы, але якія не павінны ўваходзіць у пакет чыстага лінейнага пратаколу: токены кадавання паводле RFC 9110, перагаворшчык `Accept-Encoding`, а таксама Trait для кадавання і дэкадавання без `dyn` і рэалізацыі для Zstandard, Brotli і gzip. Ён размяшчаецца вышэй за пакет чыстай граматыкі, ніжэй за `hio_srv` і `hio_req`, таму разбор толькі палёў не прымусіць падключаць кадаванне/дэкадаванне кадраў або час выканання.

## Асноўныя асаблівасці

- `Encoding` абазначае `identity`, `zstd`, `br`, `gzip` і любы `Custom(&'static str)`-токен. Роўнасць карыстальніцкіх токенаў параўноўваецца без уліку рэгістра паводле правілаў HTTP-токенаў, але яны не лічацца роўнымі ўбудаваным варыянтам.
- `parse_content_encoding_buf` за адзін праход разбірае спіс `Content-Encoding` у буфер выклікальніка (дастаткова на стэку, без выдзялення памяці), адхіляючы не-токены, невядомае кадаванне і колькасць узроўняў, якая перавышае застаўшыся аб'ём; `parse_content_encoding_li` — тая ж уваходная кропка, якая дадае ў `Vec`.
- `negotiate_accept_encoding` рэалізуе RFC 9110 §12.5.3, увесь стан знаходзіцца на стэку. Канкрэтнае кадаванне перакрывае `*`, `q=0` яўна адхіляецца, нелегальны `q` прыводзіць да прапускання элемента, пры аднолькавым узвазе перамагае той элемент, які ідзе раней у спісе `pref_li` сервера; `*` толькі надае ўвагу, вынік заўсёды з'яўляецца элементам са спісу пажаданняў.
- `Codec`, `OneShotEncoder`, `StreamEncoder` і `StreamDecoder` цалкам выкарыстоўваюць статычную дыспетчарызацыю. `CodecChain` камбінуе любыя ўзроўні з `NoCodec` у якасці канчатковага элемента, без неабходнасці ў `Box<dyn ...>`.
- `DecodeLimit` абмяжоўвае слізотае акно, назапашаны аб'ём выхаду і колькасць укладзеных узроўняў перад тым, як недаверныя байты трапяць у кадавальнік або дэкадэр.
- Для Zstandard выкарыстоўваецца `mzstd`, яўна задаецца `window_log <= 23` (межа 8 MiB паводле RFC 9659, абавязковая для Chrome 123+ і Firefox 126+), сінхроннае абнаўленне ажыццяўляецца праз `ZSTD_e_flush`.
- Для Brotli выкарыстоўваецца `brotli`, дыяпазон quality `0..=11`, `lgwin <= 22`; gzip і zlib паводле RFC 1950 (`deflate`) агульна выкарыстоўваюць чысты Rust-бэкэнд `zlib-rs` у `flate2`. Кадаванне і дэкадаванне запісваюцца непасрэдна ў целевую ёмістасць, каб пазбегнуць лішніх капіраванняў; gzip падтрымлівае некалькі членаў, і ўсе яны дзяляць адзін і той сам бюджэт выхаду.
- `default-features = false` не падключае ніводнага бэкэнду сціскання. `zstd` і `br` могуць збірацца без `std`; `gzip` і `deflate` патрабуюць `std`, паколькі ў `flate2` няма рэжыму `no_std`.

## Выкарыстанне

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

## Інтэрфейсы

- Токены кадавання: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (паслядоўна аб'ядноўвае кожнае паўторнае значэнне загаловака ў той жа буфер).
- Перагаворы: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Traits для кадавання і дэкадавання: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Статычныя камбінацыі: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Абмежаванні: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Убудаваныя алгарытмы (залежна ад уключаных магчымасцей): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (патрабуе ўключэння магчымасці `deflate`, не ўваходзіць у спіс перагавораў па змаўчанні).
- Памылкі: `CompressError`.
