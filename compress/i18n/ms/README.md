[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inggeris](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Cina Ringkas](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Kontrak pengekodan kandungan HTTP yang dikongsi antara klien dan pelayan hio.

Pakej ini hanya bertanggungjawab bagi tiga perkara yang diperlukan oleh setiap titik akhir HTTP tetapi tidak sepatutnya ditanggung oleh pakej protokol talian tulen: token pengekodan RFC 9110, perunding `Accept-Encoding`, serta Trait pengekodan/nyahkodan tanpa `dyn` dan pelaksanaan Zstandard, Brotli, serta gzip. Ia terletak di atas pakej tatabahasa tulen dan di bawah `hio_srv` serta `hio_req`, maka pemotongan yang hanya menghurai medan tidak akan terpaksa memperkenalkan pengekodan/nyahkodan bingkai atau masa jalan.

## Ciri teras

- `Encoding` mewakili `identity`, `zstd`, `br`, `gzip` serta sebarang token `Custom(&'static str)`. Kesamaan token tersuai ditentukan melalui perbandingan token HTTP yang tidak peka huruf besar-kecil, tetapi tidak akan dianggap sama dengan varian terbina dalam.
- `parse_content_encoding_buf` menghurai senarai `Content-Encoding` dalam satu laluan ke dalam penimbal milik pemanggil (penimbal tindanan sudah memadai, tanpa pengagihan), dan menolak bukan token, pengekodan yang tidak dikenali serta bilangan lapisan yang melebihi kapasiti baki; `parse_content_encoding_li` pula ialah titik masuk yang sama tetapi menambah ke dalam `Vec`.
- `negotiate_accept_encoding` melaksanakan RFC 9110 §12.5.3, dengan semua keadaan disimpan dalam tindanan. Pengekodan tepat merangkumi `*`, `q=0` ditolak secara jelas, `q` yang tidak sah menyebabkan item tersebut dilangkau, dan jika pemberat sama, urutan `pref_li` pelayan menentukan pemenang; `*` hanya diberi kuasa, dan hasilnya sentiasa merupakan elemen dalam senarai keutamaan.
- `Codec`, `OneShotEncoder`, `StreamEncoder` dan `StreamDecoder` semuanya diagihkan secara statik. `CodecChain` menggabungkan sebarang lapisan dengan `NoCodec` sebagai unit penamat, tanpa memerlukan `Box<dyn ...>`.
- `DecodeLimit` mengehadkan tetingkap gelongsor, output terkumpul dan bilangan lapisan bersarang sebelum bait yang tidak dipercayai memasuki pengekod/penyahkod.
- Zstandard menggunakan `mzstd`, dengan `window_log <= 23` ditulis secara eksplisit (had 8 MiB dalam RFC 9659, yang diwajibkan oleh Chrome 123+ dan Firefox 126+), dan menggunakan `ZSTD_e_flush` untuk memacu penyegaran segerak.
- Brotli menggunakan `brotli`, dengan julat kualiti `0..=11` dan `lgwin <= 22`; gzip dan zlib RFC 1950 (`deflate`) berkongsi bahagian belakang `zlib-rs` Rust tulen daripada `flate2`. Pengekodan dan nyahkodan ditulis terus ke dalam kapasiti sasaran untuk mengelakkan salinan berlebihan; gzip juga menyokong berbilang ahli dan membenarkan semua ahli berkongsi bajet output yang sama.
- `default-features = false` tidak menghubungkan mana-mana bahagian belakang pemampatan. `zstd` dan `br` boleh dibina tanpa `std`; `gzip` dan `deflate` memerlukan `std` kerana `flate2` tidak mempunyai mod `no_std`.

## Penggunaan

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

## Antara muka

- Token pengekodan: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (menggabungkan setiap nilai kepala yang muncul berulang kali secara berurutan ke dalam penimbal yang sama).
- Perundingan: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Trait pengekodan/nyahkodan: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Gabungan statik: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Had: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Algoritma terbina dalam (bergantung pada suis ciri): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (memerlukan ciri `deflate` diaktifkan, tidak disertakan dalam senarai perundingan lalai).
- Ralat: `CompressError`.
