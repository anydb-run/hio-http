[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Англи](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Хятад (хялбарчилсан)](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio-ийн клиент болон серверийн хамтарсан HTTP агуулгын кодчлолын гэрээ.

Энэ багц нь HTTP цэг бүрд шаардлагатай боловч цэвэр шугаман протоколын багц дээр орших ёсгүй гурван үүрэгтэй: RFC 9110 кодчлолын токен, `Accept-Encoding` хэлэлцүүлэгч, мөн `dyn` ашигладаггүй кодчлол/түгээлтийн Trait болон Zstandard, Brotli, gzip-ийн хэрэгжүүлэлтүүд. Энэ нь цэвэр грамматикийн багцын дээр, `hio_srv` болон `hio_req`-ийн доор байрладаг тул зөвхөн талбарын slice-ийг задлахдаа фреймийн кодчлол/түгээлт эсвэл ажиллах үеийн системийг албадан оруулах шаардлагагүй.

## Үндсэн онцлогууд

- `Encoding` нь `identity`, `zstd`, `br`, `gzip` болон дурын `Custom(&'static str)` token-ыг илэрхийлнэ. Захиалагчийн token-уудын тэнцүү байдлыг HTTP token-ын тохиолдлын ялгааг үл тоомсорлон харьцуулна, гэхдээ тэдгээр нь суурь хувилбаруудтай тэнцэхгүй.
- `parse_content_encoding_buf` нь `Content-Encoding` жагсаалтыг нэг удаа давтан уншиж, дуудлагчийн өөрийн буферт (завад дээр байрлах бөгөөд тэг хуваарилалттай) задлана; токен биш үнэмлэх, мэдэгдэхгүй кодчлол болон үлдсэн багтаамжаас давсан давхаргын тоог татгалзана. `parse_content_encoding_li` нь `Vec`-д нэмж оруулдаг ижил оролтын функц юм.
- `negotiate_accept_encoding` нь RFC 9110 §12.5.3-ыг хэрэгжүүлэх бөгөөд бүх төлөвийг завад дээр хадгална. Нарай кодчлол `*`-ийг бүрэн хамарна, `q=0` нь ил тодорхой татгалзал, буруу `q` нь тухайн элементийг алгасна, ижил жинтэй элементүүд серверийн `pref_li` дарааллаар ялana; `*` зөвхөн эрх олгох бөгөөд үр дүн нь үргэлж сонирхлын жагсаалтад багтсан элемент байна.
- `Codec`, `OneShotEncoder`, `StreamEncoder` болон `StreamDecoder` бүгд статик санал болголттой. `CodecChain` нь `NoCodec`-ийг төгсгөлийн нэгж болгон ашиглан дурын тооны давхаргыг нийлбэрлэдэг бөгөөд `Box<dyn ...>` шаарддаггүй.
- `DecodeLimit` нь итгэлцэхгүй байт кодчлол/түгээлтийн хэрэгсэл рүү орохоос өмнө гулгах цонх, нийлбэрлэгдсэн гаралт болон шигтгэсэн давхаргын тоог хязгаарлана.
- Zstandard нь `mzstd`-ийг ашиглан `window_log <= 23`-ыг ил тодорхой заана (RFC 9659-ийн 8 MiB дээд хязгаар, Chrome 123+ болон Firefox 126+-д албаат), мөн `ZSTD_e_flush`-ээр уялдаа өгөж шинэчлэлтийг хөтөлдөг.
- Brotli нь `brotli`-ийг ашиглан чанарын хүрээ `0..=11`, `lgwin <= 22` байна; gzip болон RFC 1950 zlib (`deflate`) нь `flate2`-ийн цэвэр Rust `zlib-rs` арын системийг хамтран ашиглана, кодчлол/түгээлт нь зорилтот багтаамжид шууд бичигдэж илүүдэл хуулалт гарахгүй, мөн gzip нь олон гишүүнтэй бичгийг дэмжиж бүх гишүүн нэг гаралтын төсвийг хуваасан болно.
- `default-features = false` нь ямар ч шахалтын арын системтэй холбогдохгүй. `zstd` болон `br`-ийг `std`-гүй нөхцөлд барьж болно; `gzip` болон `deflate` нь `std`-ийг агуулдаг, учир нь `flate2`-д `no_std` горим байхгүй.

## Ашиглалт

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

- Кодчлолын токен: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (давтагдсан талбарын утга бүрийг буферт дараалан нэгтгэнэ).
- Хэлэлцүүлэг: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Кодчлол/түгээлтийн Trait: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Статик нийлбэр: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Хязгаарлалт: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Суурь алгоритмууд (түлхүүр погонгоор): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` түлхүүрийг идэвхжүүлэх шаардлагатай, анхны хэлэлцүүлгийн жагсаалтад багтахгүй).
- Алдаа: `CompressError`.
