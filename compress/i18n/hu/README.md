[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angol](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Egyszerűsített kínai](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

A hio kliens és szerver által közösen használt HTTP-tartalom-kódolási szerződés.

Ez a csomag csak három olyan feladatot lát el, amelyre minden HTTP-végpontnak szüksége van, de amelyet egy tisztán protokollalapú csomag nem hordozhat: az RFC 9110 szerinti kódolási tokenek, az `Accept-Encoding`-alkutató, valamint a nulla `dyn`-t igénylő kódolási és dekódolási Trait-ek és a Zstandard-, Brotli- és gzip-megvalósítások. A tisztán szintaktikai csomagok felett, az `hio_srv` és az `hio_req` alatt helyezkedik el, ezért a mezőszeletek elemzésével foglalkozó kód nem kényszerül a keretkódolás vagy a futásidejű komponensek beemelésére.

## Főbb jellemzők

- `Encoding` az `identity`, a `zstd`, a `br`, a `gzip`, valamint bármely `Custom(&'static str)` tokent jelöli. A testreszabott tokenek egyenlőségét az HTTP-tokenekre érvényes, kis- és nagybetűket figyelmen kívül hagyó összehasonlítás alapján állapítják meg, de ezek nem lesznek egyenlők a beépített változatokkal.
- `parse_content_encoding_buf` egyetlen átfutással elemzi a `Content-Encoding` listát a hívó által biztosított pufferbe (amely akár a veremben is lehet, allokáció nélkül), és elutasít minden nem tokenértéket, ismeretlen kódolást, valamint a rendelkezésre álló kapacitást meghaladó rétegszámot; a `parse_content_encoding_li` ugyanezt a funkciót biztosítja, de egy `Vec`-hez hozzáadva.
- `negotiate_accept_encoding` megvalósítja az RFC 9110 §12.5.3 szakaszát, miközben az összes állapot a veremben marad. A pontos kódolások lefedik a `*`-t, a `q=0` kifejezetten elutasítást jelent, az érvénytelen `q` értékek kihagyják az adott bejegyzést; azonos súly esetén a szerver `pref_li` szerinti sorrendje dönt; a `*` csak jogosítványt ad, így az eredmény mindig a preferencialista valamely eleme.
- `Codec`, `OneShotEncoder`, `StreamEncoder` és `StreamDecoder` mind statikus diszpécseléssel működik. A `CodecChain` a `NoCodec`-et végpontként használva tetszőleges rétegszámot kombinál, `Box<dyn ...>` nélkül.
- `DecodeLimit` korlátozza a csúszóablak méretét, a kumulatív kimenetet és a beágyazott rétegek számát, mielőtt a megbízhatatlan bájtok eljutnának a kódolóhoz vagy dekódolóhoz.
- A Zstandard a `mzstd` könyvtárat használja, expliciten `window_log <= 23` értéket ír (az RFC 9659 szerinti 8 MiB felső határ, amelyet a Chrome 123+ és a Firefox 126+ is kötelezően alkalmaz), és a `ZSTD_e_flush` segítségével szinkronos flusholást hajt végre.
- A Brotli a `brotli` könyvtárat használja, `0..=11` minőségtartománnyal és `lgwin <= 22` értékkel; a gzip és az RFC 1950 szerinti zlib (`deflate`) egyaránt a `flate2` tisztán Rustos `zlib-rs` háttérrendszerét használja. A kódolás és dekódolás közvetlenül a célkapacitásba ír, így felesleges másolás nélkül zajlik; a gzip több tagot is támogat, és minden tag számára ugyanazt a kimeneti keretet biztosítja.
- `default-features = false` esetén egyetlen tömörítési háttérrendszer sem kerül bekötésre. A `zstd` és a `br` `std` nélkül is összeállítható; a `gzip` és a `deflate` a `std`-t igényli, mivel a `flate2` nem rendelkezik `no_std` móddal.

## Használat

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

## Interfészek

- Kódolási tokenek: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (amely az ismétlődő fejlécértékeket egymás után egyesíti ugyanabban a pufferben).
- Alkudozás: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Kódolási és dekódolási Trait-ek: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statikus kombinációk: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Korlátozások: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Beépített algoritmusok (a funkciókapcsolók szerint): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (a `deflate` funkciókapcsoló engedélyezését igényli, és nem kerül be az alapértelmezett alkudozási listába).
- Hibák: `CompressError`.
