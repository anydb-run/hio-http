[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Татарча](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio клиентлары белән серверлар уртак куллана торган HTTP эчтәлек кодлау шартлары.

Бу пакет һәр HTTP очы ноктасына кирәк булган, ләкин саф сызык протоколы пакеты йөртмәскә тиеш булмаган өч эшне генә җаваплылыгына ала: RFC 9110 кодлау токеннары, `Accept-Encoding` килештергече, шулай ук бернинди `dyn` кулланмый торган кодлау-кодтан чыгару Traitлары һәм Zstandard, Brotli, gzip гамәлләштерүләре. Ул саф грамматика пакеты өстендә, ә `hio_srv` белән `hio_req` астында урнашкан, шуңа күрә кырларның слайсларын гына парслый алу кадр кодлау-кодтан чыгаруны яки чыгарылыш чылбырын мәҗбүри итми.

## Төп үзенчәлекләр

- `Encoding` — `identity`, `zstd`, `br`, `gzip` һәм теләсә нинди `Custom(&'static str)` токенын күрсәтә. Үзгәртелгән токеннарның тигезлеге HTTP токеннарындагы кебек бөек-кечкенә хәрефләргә карамыйча чагыштырыла, ләкин алар эчке вариантлар белән тигез булмый.
- `parse_content_encoding_buf` бер тапкыр үтеп, `Content-Encoding` исемлеген чакыручы якның үз буферына (стекта да җитә, бернинди бүленешсез) парслия; токен булмаган элементларны, билгесез кодлауларны һәм калган сыйдырыштан артык катламнарны кире кага; `parse_content_encoding_li` — шул ук функциянең `Vec`кә өстәп эшләүче кереш ноктасы.
- `negotiate_accept_encoding` RFC 9110 §12.5.3 таләпләрен гамәлгә ашыра, барлык халәтләр стекта саклана. Төгәл кодлаулар `*`не каплый, `q=0` ачыктан-ачык кире кагыла, ялгыш `q` кыйммәтле вариантлар үткәрелми, ә бер үк авырлыкта серверның `pref_li` тәртибе буенча җиңүче сайлана; `*`ка бары тик хокук бирелә, нәтиҗә һәрвакыт өстенлекле исемлектәге элемент була.
- `Codec`, `OneShotEncoder`, `StreamEncoder` һәм `StreamDecoder` — барысы да статик рәвештә таркала. `CodecChain` теләсә нинди катламнарны `NoCodec` белән тәмамланган рәткә берләштерә, моның өчен `Box<dyn ...>` кирәкми.
- `DecodeLimit` ышанычсыз байтлар кодлау-кодтан чыгаручыга кергәнче, сурешле тәрәзәне, җыелган чыгарылышны һәм катламнар санын чикли.
- Zstandard өчен `mzstd` кулланыла, `window_log <= 23` ачыктан-ачык языла (RFC 9659дагы 8 MiB чиге; Chrome 123+ һәм Firefox 126+ моны мәҗбүри итә), ә синхрон яңартулар `ZSTD_e_flush` ярдәмендә башкарыла.
- Brotli өчен `brotli` кулланыла, quality диапазоны — `0..=11`, `lgwin <= 22`; gzip белән RFC 1950 zlib (`deflate`) бер үк `flate2`нең саф Rust `zlib-rs` эчкегесен куллана. Кодлау һәм кодтан чыгару максат сыйдырышына турыдан-туры языла, шуңа күрә артык күчерүләр булмый; gzip берничә әгъзаны хуплый һәм барлык әгъзаларга бер үк чыгарыш бюджетын бирә.
- `default-features = false` бернинди компрессия эчкесен дә бәйләми. `zstd` белән `br` `std`сез төзелә ала; `gzip` һәм `deflate` исә `std`не таләп итә, чөнки `flate2`нең `no_std` режимы юк.

## Куллану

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

## Интерфейс

- Кодлау токеннары: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (кабатланган һәр кыр кыйммәтен бер үк буферга чиратлап берләштерә).
- Килешү: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Кодлау-кодтан чыгару Traitлары: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Статик берләштерү: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Чикләүләр: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Эчке алгоритмнар (үзенчәлекләр кабызуы буенча): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` үзенчәлеген кабызырга кирәк; ул килешүнең стандарт исемлегенә кертелми).
- Хаталар: `CompressError`.
