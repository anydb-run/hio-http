[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inggris](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Tiongkok Sederhana](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Middleware HTTP umum dari [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): IP klien tepercaya, CORS, pembatasan ukuran badan permintaan, dan log durasi permintaan.

Middleware hanya membaca header permintaan, peer koneksi, dan atribut permintaan; tidak mengenali pemecahan bingkai RPC, cookie perangkat, maupun kode verifikasi, sehingga aplikasi server biasa dan kernel RPC dapat berbagi satu set lapisan yang sama.

## Fitur

- `RealIp` secara berurutan menganalisis alamat klien dari `CF-Connecting-IP`, `X-Real-IP`, dan elemen terakhir `X-Forwarded-For`, dengan dukungan format `ip:port` dan `[ipv6]:port`. Header proksi hanya dibaca jika kepercayaan diaktifkan secara eksplisit; header bernilai tunggal harus muncul tepat satu kali dan dianalisis sebagai nilai utuh—duplikat atau berisi koma akan ditolak. Header pertama yang ada dalam urutan di atas secara eksklusif digunakan untuk analisis; jika tidak ada header kandidat atau header tersebut tidak dapat dianalisis, maka beralih ke peer koneksi. Untuk menganalisis header secara terpisah, panggil `RealIp::parse_head`.
- `set_real_ip` menulis `IpAddr` yang telah dianalisis ke atribut permintaan; `real_ip_of` / `real_ip_of_attr` membacanya dan beralih ke peer jika tidak ditemukan. `Ip` membungkus alamat menjadi nilai permintaan.
- `Cors` menanggapi pra-pemeriksaan `OPTIONS` yang membawa `Access-Control-Request-Method` dengan respons `204` dan mengumumkan metode serta header permintaan yang diizinkan; `OPTIONS` biasa tetap diteruskan ke rute seperti biasa. `Cors::new` secara default mengizinkan sumber apa pun tanpa kredensial, sehingga respons membawa `*` tanpa bidang kredensial. Kredensial diaktifkan secara eksplisit melalui `with_credential(true)`; setelah itu, kebijakan wildcard akan memantulkan sumber permintaan alih-alih `*`. Kebijakan yang bergantung pada sumber permintaan selalu mengirimkan `Vary: Origin` meskipun permintaan tidak menyertakan sumber. `Origin` yang duplikat akan ditolak: tidak ikut serta dalam pra-pemeriksaan dan tidak dipantulkan. `CorsOrigin` mendukung sumber apa pun, pantulan sumber, dan daftar tetap. Header permintaan secara default hanya mengizinkan `content-type`; header lain ditambahkan secara eksplisit melalui `allow_header`.
- `BodyLimit` menolak dengan `413` jika panjang yang dinyatakan atau badan permintaan yang telah diterima melebihi batas.
- `TraceLog` menggunakan `log` untuk mengeluarkan metode, jalur, kode status akhir, alamat klien yang telah diurai, dan durasi pada target `hio_srv_mw::trace`, serta menyertakan jumlah byte respons `byte` dan hasil akhir aliran non-normal `outcome` dalam format kv terstruktur. Untuk respons penahan non-streaming, `byte` diambil dari `Response::body_len` saat middleware mengembalikan respons, yaitu sebelum kompresi bawaan server dan pengodean pada tahap penulisan oleh `CompressLayer::new` / `with_cfg`; jika menggunakan tumpukan kustom `CompressLayer::with_stack` dan ingin menghitung panjang setelah pengekodan respons penahan, `CompressLayer::with_stack` harus ditempatkan di lapisan dalam `TraceLog`. Untuk respons streaming biasa dan respons penulisan header tertunda, log ditunda hingga aliran berakhir atau terputus, dengan durasi, kode status, dan `byte` dicatat berdasarkan byte aktual yang ditulis ke jaringan setelah kompresi; tingkat log otomatis ditentukan berdasarkan kode status dan hasil akhir aliran: `Info`, `Warn` (4xx atau `aborted`), atau `Error` (5xx atau `io_err`), dan durasi tidak diukur jika target tidak mengaktifkan `Error`.

## Penggunaan

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Sumber dengan kredensial dan header kode verifikasi perlu diizinkan secara eksplisit
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Lapisan yang terdaftar kemudian berada di lapisan luar; RealIp mengurai alamat terlebih dahulu agar TraceLog dapat mencatat IP klien yang sebenarnya
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Lapisan-lapisan ini juga dapat dipasang langsung pada router `hio_srv`.

`Ip` terhubung ke kernel RPC melalui ekstraktor:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Antarmuka

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; mengimplementasikan `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: fungsi penulisan dan pembacaan bertipe; kunci atributnya adalah konstanta internal dan hanya dapat menyimpan `IpAddr`.
- `Ip`: `get`, serta bidang alamat yang dipublikasikan; mengimplementasikan `hix::Extract`, sehingga fungsi bisnis dapat menerimanya sebagai `Ext<Ip>`.
- `Cors` dan `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
