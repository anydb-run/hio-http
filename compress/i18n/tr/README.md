[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![İngilizce](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Basitleştirilmiş Çince](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio istemcisi ile sunucusu tarafından ortak kullanılan HTTP içerik kodlama sözleşmesi.

Bu paket, her HTTP uç noktasının ihtiyaç duyduğu ancak saf hat protokolü paketlerinin üstlenmemesi gereken yalnızca üç görevden sorumludur: RFC 9110 kodlama belirteçleri, `Accept-Encoding` uzlaşma mekanizması ve sıfır `dyn` içeren kodlama/çözme Trait'leri ile Zstandard, Brotli ve gzip uygulamaları. Saf sözdizimi paketinin üzerinde, `hio_srv` ve `hio_req` paketlerinin altında konumlanır; bu nedenle yalnızca alanları ayrıştıran bir dilimleme işlemi, çerçeve kodlama/çözmesini veya çalışma zamanını zorunlu olarak gerektirmez.

## Temel Özellikler

- `Encoding`, `identity`, `zstd`, `br`, `gzip` ve herhangi bir `Custom(&'static str)` belirtecini temsil eder. Özel belirteçlerin eşitliği, HTTP belirteçlerinin büyük/küçük harfe duyarlı olmayan karşılaştırmasına göre yapılır, ancak yerleşik varyantlarla eşit kabul edilmez.
- `parse_content_encoding_buf`, `Content-Encoding` listesini tek bir geçişte çağırıcının kendi arabelleğine (yığın üzerinde yeterli, sıfır bellek tahsisi) ayrıştırır; belirteç olmayanları, bilinmeyen kodlamaları ve kalan kapasiteyi aşan katman sayılarını reddeder. `parse_content_encoding_li` ise aynı işlevi `Vec`'e ekleyen bir giriş noktasıdır.
- `negotiate_accept_encoding`, RFC 9110 §12.5.3'ü uygular ve tüm durumu yığın üzerinde tutar. Tam kodlama kapsaması `*` işaretini içerir, `q=0` açıkça reddedilir, geçersiz `q` değerleri ilgili öğeyi atlar ve aynı ağırlıkta sunucunun `pref_li` sırasına göre kazanan belirlenir; `*` yalnızca yetki atar ve sonuç her zaman tercih listesindeki bir elemandır.
- `Codec`, `OneShotEncoder`, `StreamEncoder` ve `StreamDecoder` tümü statik olarak dağıtılır. `CodecChain`, `NoCodec`'i sonlandırma birimi olarak kullanarak herhangi bir katman sayısını birleştirir ve `Box<dyn ...>` gerektirmez.
- `DecodeLimit`, güvenilmeyen baytlar kodlama/çözme birimine girmeden önce kayan pencereyi, kümülatif çıktıyı ve iç içe katman sayısını sınırlar.
- Zstandard için `mzstd` kullanılır; `window_log <= 23` açıkça yazılır (RFC 9659'daki 8 MiB üst sınırı; Chrome 123+ ve Firefox 126+ bunu zorunlu kılar) ve `ZSTD_e_flush` ile senkronize yenileme tetiklenir.
- Brotli için `brotli` kullanılır; kalite aralığı `0..=11`, `lgwin <= 22`'dir. gzip ve RFC 1950 zlib (`deflate`) için `flate2`'nin saf Rust `zlib-rs` arka ucu ortak kullanılır. Kodlama/çözme işlemleri doğrudan hedef kapasiteye yazılarak gereksiz kopyalamalar önlenir; gzip çoklu üyeyi destekler ve tüm üyelerin aynı çıktı bütçesini paylaşmasını sağlar.
- `default-features = false` olduğunda hiçbir sıkıştırma arka ucu bağlanmaz. `zstd` ve `br`, `std` olmadan derlenebilir; `gzip` ve `deflate` ise `std` gerektirir, çünkü `flate2`'nin `no_std` modu yoktur.

## Kullanım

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

## Arayüzler

- Kodlama belirteçleri: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (tekrarlanan her alan değerini aynı arabelleğe sırayla birleştirir).
- Uzlaşma: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Kodlama/çözme Trait'leri: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statik birleştirme: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Sınırlamalar: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Yerleşik algoritmalar (özellik anahtarlarına göre): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` özelliğinin etkinleştirilmesi gerekir, varsayılan uzlaşma listesine dahil edilmez).
- Hata: `CompressError`.
