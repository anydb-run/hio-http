[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Sodda xitoycha](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio klient va server ortiq umumiy HTTP kontent kodlash shartnomasi.

Bu paket faqat har bir HTTP nuqtasi uchun zarur bo'lgan, ammo sof chiziqli protokol paketi ko'tarmasligi kerak bo'lgan uchta vazifani bajaradi: RFC 9110 kodlash tokenni, `Accept-Encoding` kelishuvchisi va `dyn`siz kodlash-koddan chiqarish Trait'lari hamda Zstandard, Brotli, gzip implementatsiyalari. U sof grammatika paketidan yuqorida, `hio_srv` va `hio_req`dan esa pastda joylashgan, shuning uchun faqat maydonlarni tahlil qiladigan kod kadr kodlash-koddan chiqarish yoki runtime'ni majburan jalb qilmaydi.

## Asosiy xususiyatlar

- `Encoding` `identity`, `zstd`, `br`, `gzip` hamda istalgan `Custom(&'static str)` tokenni ifodalaydi. O'zlashtirilgan tokenni tengligi HTTP tokendagidek katta-kiçük harflarga nisbatan befarq solishtiriladi, ammo u qo'shishgan variantlar bilan teng hisoblanmaydi.
- `parse_content_encoding_buf` `Content-Encoding` ro'yxatini bir marta kesib o'tib, uni chaqiruvchining o'z buferiga (stakda ham joylashishi mumkin, nol ajratish) ajratadi; to'kin bo'lmagan qimmatlar, noma'lum kodlashlar va qolgan sig'imdan oshiq qatlamlar rad etiladi; `parse_content_encoding_li` esa shu ishlovni `Vec`ga qo'shib bajaradigan analog kirish nuqtasidir.
- `negotiate_accept_encoding` RFC 9110 §12.5.3ni amalga oshiradi va butun holat stakda saqlanadi. Aniq kodlashlar `*`ni qamrab oladi, `q=0` ochiq rad etiladi, no'rin `q` qiymatiga ega variantlar o'tkazib yuboriladi, bir xil vaznli variantlardan esa server `pref_li` tartibiga ko'ra bittasi yutadi; `*` faqat huquq beraadi va natija doimo ustuvorlik ro'yxatidagi element bo'ladi.
- `Codec`, `OneShotEncoder`, `StreamEncoder` va `StreamDecoder`ning barchasi statik tarzdada taqsimlanadi. `CodecChain` istalgan qatlamlarni `NoCodec` bilan yakunlab birlashtiradi va `Box<dyn ...>`ni talab qilmaydi.
- `DecodeLimit` ishonchsiz baytlar kodlash-koddan chiqarish modullariga kiradidan oldin sirpanib turuvchi oyna, jami chiqarish va qatlamlar sonini cheklaydi.
- Zstandard uchun `mzstd` ishlatiladi, `window_log <= 23` ochiq belgilanadi (RFC 9659dagi 8 MiB yuqori chegara; Chrome 123+ va Firefox 126+ buni majburiy qiladi), sinxron yangilash esa `ZSTD_e_flush` orqali amalga oshiriladi.
- Brotli uchun `brotli` ishlatiladi, sifati oraliqi `0..=11`, `lgwin <= 22`; gzip va RFC 1950 zlib (`deflate`) uchun `flate2`ning sof Rust `zlib-rs` orqa qismi umumiy ishlatiladi. Kodlash va koddan chiqarish bevosita maqsadli sig'imga yozilib, ortiqcha ko'chirishlarning oldi olinadi; gzip ko'p a'zoli formatlarni qo'llab-quvvatlaydi va barcha a'zolarga bir xil chiqarish byudjetini taqsimlaydi.
- `default-features = false` hech qanday siqib qo'yish orqa qismini bog'lamaydi. `zstd` va `br`ni `std`siz ham qurish mumkin; `gzip` va `deflate` esa `std`ni talab qiladi, chunki `flate2`da `no_std` rejimi yo'q.

## Ishlatish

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

## Interfeyslar

- Kodlash toкенları: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (takrorlanadigan har bir maydon qiymatini bir xil buferga navbatma-navbat birlashtiradi).
- Kelishish: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Kodlash-koddan chiqarish Trait'lari: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statik birlashtirish: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Cheklovlar: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Qo'shishgan algoritmalar (xususiyat kalitlari orqali yonadi): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` xususiyatini yonish talab qilinadi, u kelishishning ta'limiy ro'yxatiga kiritilmaydi).
- Xatolar: `CompressError`.
