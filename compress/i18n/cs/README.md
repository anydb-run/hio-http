[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angličtina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Zjednodušená čínština](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Kontraktní specifikace kódování obsahu HTTP sdílená klientem a serverem hio.

Tento balíček se stará pouze o tři věci, které potřebuje každý HTTP koncový bod, ale které by čistě linkový protokolický balíček neměl obsahovat: tokeny kódování podle RFC 9110, vyjednavač `Accept-Encoding` a traity pro kódování a dekódování bez jakéhokoli `dyn` spolu s implementacemi pro Zstandard, Brotli a gzip. Nachází se nad balíčky úrovně čisté gramatiky a pod `hio_srv` a `hio_req`, takže parsování řezů polí ho nenutí zavádět kódování rámů ani běhové prostředí.

## Klíčové vlastnosti

- `Encoding` představuje tokeny `identity`, `zstd`, `br`, `gzip` i libovolný `Custom(&'static str)`. Rovnost vlastních tokenů se určuje podle HTTP tokenů bez rozlišování velkých a malých písmen, tyto tokeny se však nebudou rovnat vestavěným variantám.
- `parse_content_encoding_buf` při jediném průchodu parsuje seznam `Content-Encoding` do vyrovnávací paměti volajícího (stačí zásobníková, bez alokace), přičemž odmítá netokeny, neznámá kódování a větší počet vrstev, než zbývá kapacita; `parse_content_encoding_li` je obdobný vstupní bod, který data přidává do `Vec`.
- `negotiate_accept_encoding` implementuje RFC 9110 §12.5.3 a veškerý stav udržuje na zásobníku. Přesné kódování pokrývá `*`, explicitně odmítá `q=0`, neplatné hodnoty `q` danou položku přeskočí a při stejné váze vítězí podle pořadí v `pref_li` serveru; `*` pouze uděluje oprávnění a výsledkem je vždy prvek z preferovaného seznamu.
- `Codec`, `OneShotEncoder`, `StreamEncoder` i `StreamDecoder` jsou všechny staticky dispatchovány. `CodecChain` kombinuje libovolný počet vrstev s `NoCodec` jako koncovým článkem, bez potřeby `Box<dyn ...>`.
- `DecodeLimit` omezuje posuvné okno, kumulativní výstup i počet vnořených vrstev ještě předtím, než nedůvěryhodná data vstoupí do kodéru či dekodéru.
- Zstandard používá `mzstd`, explicitně nastavuje `window_log <= 23` (horní mez 8 MiB podle RFC 9659, povinná pro Chrome 123+ a Firefox 126+) a řídí synchronní flushování pomocí `ZSTD_e_flush`.
- Brotli používá `brotli` s rozsahem kvality `0..=11` a `lgwin <= 22`; gzip a zlib podle RFC 1950 (`deflate`) sdílejí čistě rustový backend `zlib-rs` z `flate2`. Kódování i dekódování zapisují přímo do cílové kapacity, čímž se vyhýbají zbytečným kopiím; gzip navíc podporuje více členů a umožňuje všem sdílet stejný rozpočet pro výstup.
- `default-features = false` neovládá žádné kompresní back-endy. `zstd` a `br` lze sestavit bez `std`; `gzip` a `deflate` vyžadují `std`, protože `flate2` nemá režim `no_std`.

## Použití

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

## Rozhraní

- Tokeny kódování: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (která opakovaně se objevující hodnoty polí postupně slučuje do stejné vyrovnávací paměti).
- Vyjednávání: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Traity pro kódování a dekódování: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statické kombinace: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Omezení: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Vestavěné algoritmy (podle zapnutých funkcí): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (vyžaduje zapnutí funkce `deflate`, není zahrnuto ve výchozím seznamu pro vyjednávání).
- Chyby: `CompressError`.
