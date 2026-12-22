[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Bahasa Indonesia](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Kontrak pengodean konten HTTP yang digunakan bersama oleh klien dan server hio.

Paket ini hanya menangani tiga hal yang diperlukan oleh setiap titik akhir HTTP, tetapi tidak seharusnya dimuat oleh paket protokol murni: token pengodean RFC 9110, negosiator `Accept-Encoding`, serta Trait pengodean-dekodean tanpa `dyn` dan implementasi Zstandard, Brotli, dan gzip. Paket ini berada di atas paket gramatika murni, tetapi di bawah `hio_srv` dan `hio_req`, sehingga potongan yang hanya mengurai bidang tidak akan terpaksa memperkenalkan pengodean-dekodean bingkai atau runtime.

## Fitur utama

- `Encoding` merepresentasikan token `identity`, `zstd`, `br`, `gzip`, serta `Custom(&'static str)` apa pun. Kesetaraan token kustom ditentukan berdasarkan perbandingan token HTTP yang tidak peka huruf besar-kecil, tetapi tidak akan dianggap sama dengan varian bawaan.
- `parse_content_encoding_buf` mengurai daftar `Content-Encoding` dalam satu kali lewati ke buffer milik pemanggil (cukup di tumpukan, tanpa alokasi), serta menolak token yang tidak sah, pengodean yang tidak dikenal, dan jumlah lapisan yang melebihi sisa kapasitas; `parse_content_encoding_li` adalah antarmuka serupa yang menambahkan hasil ke `Vec`.
- `negotiate_accept_encoding` mengimplementasikan RFC 9110 §12.5.3, dengan semua status disimpan di tumpukan. Pengodean yang tepat mencakup `*`, `q=0` secara eksplisit ditolak, `q` yang tidak sah membuat item tersebut dilewati, dan jika bobotnya sama, urutan `pref_li` server menentukan pemenangnya; `*` hanya memberikan bobot, dan hasilnya selalu merupakan elemen dari daftar preferensi.
- `Codec`, `OneShotEncoder`, `StreamEncoder`, dan `StreamDecoder` semuanya didistribusikan secara statis. `CodecChain` menggabungkan lapisan apa pun dengan `NoCodec` sebagai unit penutup, tanpa memerlukan `Box<dyn ...>`.
- `DecodeLimit` membatasi jendela geser, output kumulatif, dan jumlah lapisan bersarang sebelum byte yang tidak tepercaya masuk ke pengkode-dekode.
- Zstandard menggunakan `mzstd`, dengan penulisan eksplisit `window_log <= 23` (batas atas 8 MiB menurut RFC 9659, yang diwajibkan oleh Chrome 123+ dan Firefox 126+), serta mendorong penyegaran sinkron melalui `ZSTD_e_flush`.
- Brotli menggunakan `brotli`, dengan rentang kualitas `0..=11`, `lgwin <= 22`; gzip dan zlib RFC 1950 (`deflate`) berbagi backend `zlib-rs` murni Rust dari `flate2`. Proses dekode/enkode ditulis langsung ke kapasitas target untuk menghindari salinan berlebih, di mana gzip mendukung multi-anggota dan memungkinkan semua anggota berbagi anggaran output yang sama.
- `default-features = false` tidak menautkan backend kompresi apa pun. `zstd` dan `br` dapat dibangun tanpa `std`; `gzip` dan `deflate` mengimplikasikan `std` karena `flate2` tidak memiliki mode `no_std`.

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

## Antarmuka

- Token pengodean: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (menggabungkan setiap nilai header yang muncul secara berurutan ke dalam buffer yang sama).
- Negosiasi: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Trait pengodean-dekodean: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Kombinasi statis: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Batasan: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Algoritma bawaan (diaktifkan melalui fitur): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (memerlukan fitur `deflate` diaktifkan, tidak ditambahkan ke daftar negosiasi default).
- Kesalahan: `CompressError`.
