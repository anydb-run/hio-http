[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Cina Ringkas](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Middleware HTTP umum untuk [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): IP klien yang dipercayai, CORS, had saiz badan permintaan dan log tempoh masa permintaan.

Middleware hanya membaca pengepala permintaan, rakan sebaya sambungan dan atribut permintaan; ia tidak mengenali pembingkaian RPC, kuki peranti atau kod pengesahan, jadi aplikasi pelayan biasa dan teras RPC boleh berkongsi set lapisan yang sama.

## Ciri-ciri

- `RealIp` menganalisis alamat klien secara berturut-turut daripada `CF-Connecting-IP`, `X-Real-IP` dan nilai terakhir `X-Forwarded-For`, serta menyokong `ip:port` dan `[ipv6]:port`. Pengepala proksi hanya dibaca apabila kepercayaan diaktifkan secara eksplisit; pengepala bernilai tunggal mesti muncul tepat sekali dan dianalisis sebagai nilai penuh, manakala nilai berulang atau mengandungi koma akan ditolak. Pengepala pertama yang wujud mengikut urutan di atas digunakan secara eksklusif; jika tiada pengepala calon atau ia tidak dapat dianalisis, ia beralih kepada rakan sebaya sambungan. Apabila pengepala perlu dianalisis secara berasingan, panggil `RealIp::parse_head`.
- `set_real_ip` menulis `IpAddr` yang telah dianalisis ke dalam atribut permintaan, manakala `real_ip_of` / `real_ip_of_attr` membacanya dan beralih kepada rakan sebaya jika tiada. `Ip` membungkus alamat sebagai nilai permintaan.
- `Cors` membalas `OPTIONS` pra-pemeriksaan yang mengandungi `Access-Control-Request-Method` dengan `204` dan mengumumkan kaedah serta pengepala permintaan yang dibenarkan; `OPTIONS` biasa diteruskan ke penghalaan seperti biasa. `Cors::new` secara lalai membenarkan sebarang sumber tanpa kredensial, jadi respons membawa `*` dan tiada medan kredensial; kredensial diaktifkan secara eksplisit melalui `with_credential(true)`, dan selepas itu strategi wildcard akan memaparkan semula sumber permintaan dan bukannya `*`. Strategi yang bergantung pada sumber permintaan akan sentiasa menghantar `Vary: Origin` walaupun permintaan tidak mengandungi sumber. `Origin` yang berulang akan ditolak: ia tidak terlibat dalam pra-pemeriksaan mahupun dipaparkan semula. `CorsOrigin` menyokong sebarang sumber, paparan semula sumber dan senarai tetap. Secara lalai, hanya `content-type` dibenarkan dalam pengepala permintaan; pengepala lain perlu ditambah secara eksplisit melalui `allow_header`.
- `BodyLimit` menolak permintaan dengan `413` apabila panjang yang diisytiharkan atau badan permintaan yang telah diterima melebihi had.
- `TraceLog` menggunakan `log` untuk mengeluarkan kaedah, laluan, kod status akhir, alamat klien yang telah dihurai dan tempoh masa pada sasaran `hio_srv_mw::trace`, serta melampirkan bilangan bait respons `byte` dan hasil akhir aliran tidak normal `outcome` dalam bentuk kv berstruktur. Untuk respons penimbalan bukan penstriman, `byte` mengambil nilai `Response::body_len` apabila middleware kembali, iaitu sebelum pemampatan terbina dalam pelayan dan pengekodan `CompressLayer::new` / `with_cfg` pada peringkat penulisan; jika menggunakan tindanan tersuai `CompressLayer::with_stack` dan ingin memasukkan panjang respons penimbalan selepas pengekodan, `CompressLayer::with_stack` hendaklah diletakkan di lapisan dalam `TraceLog`. Untuk respons penstriman biasa dan respons pengepala tertunda, log ditangguhkan sehingga aliran berakhir atau dibatalkan, dan tempoh masa, kod status serta `byte` semuanya direkodkan berdasarkan bait sebenar yang ditulis dalam talian selepas pemampatan; tahap log secara automatik ditetapkan kepada `Info`, `Warn` (4xx atau `aborted`) atau `Error` (5xx atau `io_err`) berdasarkan kod status dan hasil akhir aliran, dan tempoh masa tidak diukur jika sasaran tidak mengaktifkan `Error`.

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
      // Sumber dengan kredensial dan pengepala kod pengesahan perlu dibenarkan secara eksplisit
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Lapisan yang didaftarkan kemudian terletak di lapisan luar; RealIp menghurai alamat terlebih dahulu supaya TraceLog dapat merekodkan IP klien sebenar.
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Lapisan-lapisan ini juga boleh dipasang terus pada penghala `hio_srv`.

`Ip` disepadukan ke dalam teras RPC melalui pengekstrak:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Antara muka

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`, dan melaksanakan `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: fungsi penulisan dan pembacaan bertipe; kunci atribut ialah pemalar dalaman dan hanya boleh menyimpan `IpAddr`.
- `Ip`: `get`, serta medan alamat yang didedahkan; melaksanakan `hix::Extract`, fungsi perniagaan menerimanya sebagai `Ext<Ip>`.
- `Cors` dan `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
