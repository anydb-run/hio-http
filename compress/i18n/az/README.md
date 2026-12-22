[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![İngilis](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Sad Çini](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio müştərisi və serveri üçün ortaq HTTP məzmun kodlaşdırma müqaviləsi.

Bu paket yalnız hər bir HTTP nöqtəsinin ehtiyac duyduğu, lakin sırf xətt protokolu paketinin daşımamalı olduğu üç məsələni həll edir: RFC 9110 kodlaşdırma tokenləri, `Accept-Encoding` danışıq mexanizmi və heç bir `dyn` tələb etməyən kodlaşdırma/şifrəni açma Trait-i ilə Zstandard, Brotli və gzip reallaşdırmaları. O, sırf qrammatika paketinin üstündə, `hio_srv` və `hio_req` paketlərinin altında yerləşir; buna görə də yalnız sahə parçalarını parçalayan slice-lər çərçivə kodlaşdırma/şifrəni açma və ya çalışma zamanı komponentlərinin daxil edilməsinə məcbur edilmir.

## Əsas xüsusiyyətlər

- `Encoding` `identity`, `zstd`, `br`, `gzip` və istənilən `Custom(&'static str)` tokenini ifadə edir. Fərdi tokenlərin bərabərliyi HTTP tokenlərində olduğu kimi böyük/kiçik hərflərdən asılı olmayaraq müqayisə edilir, lakin onlar daxili variantlarla bərabər sayılmır.
- `parse_content_encoding_buf` `Content-Encoding` siyahısını yalnız bir keçidlə çağırıcının öz buferinə (yığımda da yerləşə bilər, sıfır ayırma) parçalayır; token olmayanları, naməlum kodlaşdırmaları və qalan tutuma sığmayan qat sayını rədd edir; `parse_content_encoding_li` isə eyni giriş funksiyasının `Vec`-ə əlavə edən versiyasıdır.
- `negotiate_accept_encoding` RFC 9110 §12.5.3-ü reallaşdırır və bütün vəziyyətlər yığımda saxlanılır. Dəqiq kodlaşdırma `*`-i əhatə edir, `q=0` açıq şəkildə rədd edilir, qeyri-düzgün `q` qiymətləri olan elementlər keçilir və eyni çəkiyə malik elementlərdən serverin `pref_li` sırasına uyğun olanı qalib gəlir; `*` yalnız icazə verir və nəticə həmişə üstünlük siyahısındakı elementlərdən biri olur.
- `Codec`, `OneShotEncoder`, `StreamEncoder` və `StreamDecoder` bütün statik şəkildə yönləndirilir. `CodecChain` istənilən sayda qatı `NoCodec` ilə başa çatdıraraq birləşdirir və `Box<dyn ...>` tələb etmir.
- `DecodeLimit` etibarlı olmayan baytlar kodlaşdırma/şifrəni açma mexanizminə daxil olmadan əvvəl sürüşən pəncərəni, yığılan çıxışı və qövbə qat sayını məhdudlaşdırır.
- Zstandard üçün `mzstd` istifadə olunur, `window_log <= 23` açıq şəkildə yazılır (RFC 9659-da nəzərdə tutulan 8 MiB həddi; Chrome 123+ və Firefox 126+ bunu məcbur edir) və `ZSTD_e_flush` vasitəsilə sinxron yeniləmə idarə olunur.
- Brotli üçün `brotli` istifadə olunur; keyfiyyət aralığı `0..=11`, `lgwin <= 22`-dir. gzip və RFC 1950 zlib (`deflate`) üçün `flate2`-nin sırf Rust olan `zlib-rs` arxa ucu ortaq istifadə olunur; kodlaşdırma və şifrəni açma əməliyyatları artıq köçürmələrdən qaçmaq üçün birbaşa hədəf tutumuna yazılır. gzip çoxsaylı üzvləri dəstəkləyir və bütün üzvlərin eyni çıxış büdcəsini paylaşmasına imkan verir.
- `default-features = false` heç bir sıxma arxa ucuna bağlanmır. `zstd` və `br` `std` olmadan quraşdırıla bilər; `gzip` və `deflate` isə `std` tələb edir, çünki `flate2`-nin `no_std` rejimi yoxdur.

## İstifadə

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

## Arayüz

- Kodlaşdırma tokenləri: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (təkrarlanan hər bir başlıq dəyərini ardıcıl olaraq eyni buferə birləşdirir).
- Danışıq: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Kodlaşdırma/şifrəni açma Trait-ləri: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statik birləşdirmələr: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Məhdudiyyətlər: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Daxili alqoritmlər (xüsusiyyət açarlarına görə): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` xüsusiyyətinin aktivləşdirilməsi tələb olunur və ötürücü danışıq siyahısına daxil edilmir).
- Xətalar: `CompressError`.
