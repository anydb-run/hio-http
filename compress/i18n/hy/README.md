[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Անգլերեն](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Պարզեցված չինարեն](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio-ի հաճախորդի և սերվերի միջև ընդհանուր HTTP բովանդակության կոդավորման պայմանագիր։

Այս փաթեթը պատասխանատու է միայն երեք գործի համար, որոնք անհրաժեշտ են յուրաքանչյուր HTTP կետի համար, սակայն պարզ գծային արձանագրության փաթեթը չպետք է կրի․ RFC 9110 կոդավորման թոքեններ, `Accept-Encoding` բանակցող և զրոյական `dyn`-ով կոդավորման/վերծանման Trait-եր, ինչպես նաև Zstandard, Brotli և gzip իրականացումներ։ Այն գտնվում է պարզ քերականական փաթեթից վերև, իսկ `hio_srv`-ից և `hio_req`-ից՝ ներքև, ուստի դաշտերի սլայսերի միայն վերծանումը ստիպված չէ ներկառուցել կադրերի կոդավորում/վերծանում կամ ռունթայմ։

## Հիմնական առանձնահատկություններ

- `Encoding`-ը ներկայացնում է `identity`, `zstd`, `br`, `gzip` և ցանկացած `Custom(&'static str)` թոքեն։ Հարմարեցված թոքենների հավասարությունը որոշվում է HTTP թոքենների չզգայուն մեծատառ/փոքրատառ համեմատությամբ, սակայն դրանք հավասար չեն ներկառուցված տարբերակներին։
- `parse_content_encoding_buf`-ը մեկ անցմամբ վերծանում է `Content-Encoding`-ի ցանկը՝ այն տեղադրելով կանչողի սեփական բուֆերում (կարելի է նույնիսկ կուտակային, զրոյական բաժանում), մերժելով ոչ թոքենները, անհայտ կոդավորումները և մնացած տարողությունից ավելի շատ շերտերը․ `parse_content_encoding_li`-ն նույն մուտքային ֆունկցիան է, որը ավելացնում է արդյունքները `Vec`-ի մեջ։
- `negotiate_accept_encoding`-ն իրականացնում է RFC 9110 §12.5.3-ը՝ բոլոր վիճակները պահելով կուտակայինում։ Ճշգրիտ կոդավորումները ծածկում են `*`-ը, `q=0`-ն ակնհայտորեն մերժվում է, անվավեր `q`-ով տարբերակները անտեսվում են, իսկ նույն կշռի դեպքում հաղթում է սերվերի `pref_li`-ի հերթականությամբ․ `*`-ին միայն շնորհվում է իրավունք, և արդյունքը միշտ նախընտրելի ցանկի տարբերակներից է։
- `Codec`, `OneShotEncoder`, `StreamEncoder` և `StreamDecoder` բոլորը կայունորեն դիսպեչերվում են։ `CodecChain`-ը՝ որպես ավարտող միավոր օգտագործելով `NoCodec`-ը, կարող է միավորել ցանկացած շերտերի շղթա՝ առանց `Box<dyn ...>`-ի։
- `DecodeLimit`-ը սահմանափակում է սահող պատուհանը, կուտակված ելքը և ներդրված շերտերի քանակը՝ անվստահելի բայթերը կոդավորիչ/վերծանիչ մտցնելուց առաջ։
- Zstandard-ի համար օգտագործվում է `mzstd`-ը, որտեղ պարտադիր գրվում է `window_log <= 23` (RFC 9659-ի 8 MiB վերին սահմանը, որը պարտադիր է Chrome 123+-ի և Firefox 126+-ի համար), իսկ համաժամանակյա թարմացումն իրականացվում է `ZSTD_e_flush`-ով։
- Brotli-ի համար օգտագործվում է `brotli`-ը՝ `0..=11` որակի միջակայքով և `lgwin <= 22`-ով․ gzip-ը և RFC 1950 zlib-ը (`deflate`) կիսվում են `flate2`-ի՝ ամբողջությամբ Rust-ով գրված `zlib-rs` հետնաբազայով։ Կոդավորումն ու վերծանումն անմիջապես գրվում են նպատակային տարողության մեջ՝ խուսափելով ավելորդ պատճենումներից, իսկ gzip-ը աջակցում է բազմաթիվ անդամների և թույլ է տալիս բոլոր անդամներին կիսվել նույն ելքի բյուջեով։
- `default-features = false`-ը չի կապում որևէ սեղմման հետնաբազա։ `zstd`-ը և `br`-ը կարող են կառուցվել առանց `std`-ի․ `gzip`-ը և `deflate`-ը ենթադրում են `std`-ի առկայություն, քանի որ `flate2`-ը `no_std` ռեժիմ չունի։

## Օգտագործում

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

## Հարակիցներ

- Կոդավորման թոքեններ․ `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (կրկնվող յուրաքանչյուր դաշտի արժեքը հերթով միավորում է նույն բուֆերում)։
- Բանակցություններ․ `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`։
- Կոդավորման/վերծանման Trait-եր․ `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`։
- Կայուն համակցումներ․ `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`։
- Սահմանափակումներ․ `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`։
- Ներկառուցված ալգորիթմներ (ըստ հատկանիշների անջատիչների)․ `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (պահանջում է `deflate` հատկանիշի միացում և չի ներառվում բանակցությունների լռելյայն ցանկում)։
- Սխալներ․ `CompressError`։
