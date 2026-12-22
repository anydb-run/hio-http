[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Инглизӣ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Чинии содда](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Шартномаи рамзгузории муҳтавои HTTP, ки байни клиент ва сервери hio муштарак аст.

Ин баста танҳо се вазифаро иҷро мекунад, ки ҳар як нуқтаи ниҳоии HTTP ба онҳо ниёз дорад, аммо бастаи протоколи холиси хат набояд онҳоро бардошта бошад: токени рамзгузории RFC 9110, музокиракунандаи `Accept-Encoding` ва инчунин Trait-ҳои рамзгузорӣ/рамзкушоӣ бе ягон `dyn` бо татбиқҳои Zstandard, Brotli ва gzip. Он болои бастаи грамматикии холис ва поён аз `hio_srv` ва `hio_req` ҷойгир аст, бинобар ин таҳлили танҳо слайсҳои майдонҳо маҷбур намекунад, ки рамзгузорӣ/рамзкушоии кадрҳо ё муҳити иҷро ворид карда шаванд.

## Хусусиятҳои асосӣ

- `Encoding` токени `identity`, `zstd`, `br`, `gzip` ва ҳар гуна `Custom(&'static str)`-ро ифода мекунад. Баробарии токенҳои муайянкунандашуда мутобиқи муқоисаи токенҳои HTTP, ки ба ҳарфҳои калону хурд вобаста нест, анҷом дода мешавад, аммо бо вариантҳои сохташуда баробар намешаванд.
- `parse_content_encoding_buf` дар як гузариш рӯйхати `Content-Encoding`-ро ба буфери худии тарафи даъваткунанда (ки метавонад дар стек бошад, бе ҷудокунии хотира) таҳлил мекунад; токенҳои ғайримуайян, рамзгузории ношинос ва шумораи қабатҳои аз иқтидори боқимонда зиёдаро рад мекунад; `parse_content_encoding_li` ҳамон функсияест, ки натиҷаро ба `Vec` илова мекунад.
- `negotiate_accept_encoding` моддаи 12.5.3-и RFC 9110-ро татбиқ мекунад ва ҳамаи ҳолатҳо дар стек нигоҳ дошта мешаванд. Рамзгузории дақиқ `*`-ро фаро мегирад, `q=0`-ро ба таври возеҳ рад мекунад, `q`-и ғайриқонуниро сипас мегузаронад ва дар сурати баробар будани вазнҳо тибқи тартиби `pref_li`-и сервер ғолиб мешавад; `*` танҳо иҷозат медиҳад ва натиҷа ҳамеша яке аз унсурҳои рӯйхати афзал аст.
- `Codec`, `OneShotEncoder`, `StreamEncoder` ва `StreamDecoder` ҳама бо тақсимоти статикӣ кор мекунанд. `CodecChain` бо `NoCodec` ҳамчун воҳиди поёнӣ ҳар гуна қабатро муттаҳид мекунад ва ба `Box<dyn ...>` ниёз надорад.
- `DecodeLimit` пеш аз ворид шудани байтҳои эътимоднопазир ба рамзгузор/рамзкушоӣ тирезаи лағжанда, ҳаҷми маҷмӯии баромад ва шумораи қабатҳои ҷойгиршударо маҳдуд мекунад.
- Zstandard аз `mzstd` истифода мекунад ва ба таври возеҳ `window_log <= 23`-ро менависад (ҳадди болоии 8 MiB дар RFC 9659, ки Chrome 123+ ва Firefox 126+ онро маҷбур мекунанд), инчунин бо `ZSTD_e_flush` навсозии ҳамзамонро пеш мебарад.
- Brotli аз `brotli` истифода мекунад, ки диапазони quality-и он `0..=11` ва `lgwin <= 22` аст; gzip ва zlib-и RFC 1950 (`deflate`) бэкэнди холиси Rust-и `zlib-rs`-ро дар `flate2` ба мусҳарам мекунад; рамзгузорӣ ва рамзкушоӣ мустақиман ба иқтидори ҳадаф менависанд, то нусхабардории иловагӣ пешгирӣ шавад; gzip чанд узвро дастгирӣ мекунад ва ба ҳамаи онҳо имкон медиҳад, ки як буҷети якхелаи баромадро башарканд.
- `default-features = false` ба ҳеҷ кадом бэкэнди фишурдасозӣ пайваст намешавад. `zstd` ва `br`-ро бе `std` сохтан мумкин аст; `gzip` ва `deflate` мавҷудияти `std`-ро талаб мекунанд, зеро `flate2` реҷаи `no_std` надорад.

## Истифода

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

## Интерфейсҳо

- Токени рамзгузорӣ: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (ҳар як арзиши такроршудаи сарлавҳаро пайдарпай бо ҳамон буфер муттаҳид мекунад).
- Музокира: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Trait-ҳои рамзгузорӣ/рамзкушоӣ: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Комбинатсияҳои статикӣ: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Маҳдудиятҳо: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Алгоритмҳои сохташуда (мутобиқи фаъолсозии хусусиятҳо): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (хусусияти `deflate`-ро фаъол кардан лозим аст ва ба рӯйхати музокираи пешфарз дохил намешавад).
- Хатоҳо: `CompressError`.
