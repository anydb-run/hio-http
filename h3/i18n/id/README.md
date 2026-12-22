# hio_h3

HTTP/3 dan QPACK yang diimplementasikan berdasarkan lapisan transmisi [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Crate ini mengimplementasikan frame, alur kontrol, dan alur permintaan dua arah sesuai RFC 9114, serta tabel statis QPACK dan tabel dinamis terbatas yang dibagikan semua permintaan dalam satu koneksi sesuai RFC 9204. Setiap koneksi hanya menggunakan satu koneksi QUIC, semua alur tetap berada pada inti yang menjadi miliknya, dan tidak ada `Arc`, kunci, objek `dyn`, atau future yang di-box dalam jalur permintaan.

## Penilaian Kinerja

Perbandingan ujung-ke-ujung dilakukan menggunakan server tumpukan ganda [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Dijalankan di mesin lokal, semua nilai dalam terminal diperoleh dari pengujian langsung:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Fitur Utama

- Mengimplementasikan frame `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY`, dan `MAX_PUSH_ID` dari RFC 9114.
- Frame pertama dalam alur kontrol harus berupa `SETTINGS`, menolak alur satu arah kunci yang berulang, dan menolak permintaan baru berdasarkan nomor alur dalam `GOAWAY`.
- Klien tidak pernah mendeklarasikan `MAX_PUSH_ID`; jika menerima `PUSH_PROMISE` atau alur push, klien menutup koneksi dengan `H3_ID_ERROR`; jika server menerima `PUSH_PROMISE`, server tetap menolaknya dengan `H3_FRAME_UNEXPECTED`.
- Jenis frame yang tidak diketahui, jenis frame GREASE, dan item pengaturan yang tidak dikenal diabaikan secara aman; nomor frame yang dicadangkan oleh HTTP/2 ditolak dengan `H3_FRAME_UNEXPECTED`.
- Tabel statis QPACK, bilangan bulat berawalan, string Huffman yang dibagikan melalui [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), alur satu arah encoder dan decoder, penyisipan tabel dinamis, penyalinan, penggantian melingkar, konfirmasi segmen, pembatalan alur, dan penambahan hitungan penyisipan. Nama dan nilai field panjang yang bukan Huffman langsung merujuk ke buffer frame HEADERS, sehingga tidak perlu menyalin per field.
- Saat hitungan penyisipan yang diperlukan untuk segmen field belum terpenuhi, sistem menunggu alur encoder di sisi lain; setelah entri tiba, langsung didekodekan dan dibatasi oleh batas alur tertahan yang telah dideklarasikan.
- Encoder mendorong kemajuan penghitung penyisipan yang telah diterima seiring konfirmasi segmen, dan setelah jendela entri tabel dinamis pada jumlah tersebut habis, tidak lagi menyisipkan ke tabel dinamis. Required Insert Count tidak akan dibaca oleh pihak seberang sebagai nilai yang melingkar.
- Jenis koneksi server dan klien menyediakan header permintaan, badan permintaan berstream, trailer, respons berstream, dan `GOAWAY`.
- Server menganalisis header permintaan secara terpisah untuk setiap alur permintaan, sehingga header yang lambat tidak menghalangi alur yang diterima setelahnya.
- Saat badan permintaan atau respons yang belum selesai dibaca dibuang, `STOP_SENDING` dikirim ke sisi lain untuk membebaskan alur dan kuota kontrol aliran koneksi.
- `read_timeout` hanya membatasi jabat tangan alur satu arah serta setiap pembacaan pada alur permintaan atau respons; alur kontrol dan alur QPACK yang sudah terbentuk dapat tetap diam dalam waktu lama, sehingga ini bukan timeout koneksi menganggur.
- `head_timeout` membatasi total durasi dari mulai membaca satu header lengkap (termasuk menunggu byte pertama) hingga selesai mendekodekan field, termasuk penantian karena QPACK tertahan; header yang lambat atau tertahan tidak akan lama menempati tugas header. Pembacaan body tetap hanya dibatasi oleh `read_timeout`.
- Saat respons ditulis dan menunggu blok berikutnya, sistem juga memantau `STOP_SENDING` dari sisi lain; jika alur dibatalkan, produsen segera dibangunkan untuk keluar.
- Header permintaan divalidasi sesuai RFC 9114: nama header harus huruf kecil, nilai field tidak boleh diawali atau diakhiri SP atau HTAB, pseudo-header harus muncul sebelum field biasa, pseudo-header tidak boleh berulang, field per-hop dilarang, dan `content-length` diperiksa.

## Penggunaan

Contoh lengkap yang dapat dijalankan tersedia di `examples/echo.rs`: contoh ini memulai endpoint QUIC dengan tanda tangan mandiri, memproses satu permintaan, lalu mencetak responsnya.

Server setelah jabat tangan QUIC selesai:

```rust
use hio_h3::{H3ConnCfg, H3ServerConn, ResponseHead};

let mut h3 = H3ServerConn::accept(conn, H3ConnCfg::default()).await?;
while let Some(req) = h3.accept_request().await? {
  let (head, mut body, writer) = req.into_part();
  let data = body.read_all(1 << 20).await?;
  writer
    .write_head(ResponseHead::new(200), false)
    .await?;
  writer.write_chunk(&data, true).await?;
}
```

Klien:

```rust
use hio_h3::{H3ClientConn, H3ConnCfg, HeaderField, RequestHead};
use hio_buf::LocalBuf;

let h3 = H3ClientConn::connect(conn, H3ConnCfg::default()).await?;
let resp = h3
  .request(
    RequestHead {
      method: LocalBuf::from_static(b"POST"),
      scheme: Some(LocalBuf::from_static(b"https")),
      authority: Some(LocalBuf::from_static(b"localhost")),
      path: Some(LocalBuf::from_static(b"/echo")),
      field_li: vec![HeaderField::new(b"x-trace".to_vec(), b"demo".to_vec())],
      content_length: None,
    },
    b"hello",
  )
  .await?;
```

Konfigurasi TLS untuk QUIC harus mencantumkan `hio_h3::ALPN_H3` dalam `alpn_protocols`.

## Antarmuka

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Pengaturan dari frame `SETTINGS` sisi lain.
- `QpackEncoder` dan `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE`, dan `static_entry`: tabel dinamis dan entri statis RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` dan `validate_field`: jenis header hasil dekode serta validasi sintaks field.
- `response_from_field` dan `trailer_from_field`: mengurai segmen header respons dan segmen trailer, setiap bidang hanya menjalani satu kali pindaian gramatikal, `content-length` diurai dalam pindaian yang sama.
- `Error`, `Result`, `code` dan `ALPN_H3`: jenis kesalahan dan konstanta protokol.
