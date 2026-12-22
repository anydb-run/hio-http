# hio_h3

HTTP/3 dan QPACK yang dilaksanakan berasaskan lapisan penghantaran [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Crate ini melaksanakan bingkai, aliran kawalan dan aliran permintaan dua hala seperti yang ditetapkan dalam RFC 9114, serta jadual statik dan jadual dinamik terhad yang dikongsi oleh semua permintaan dalam satu sambungan mengikut QPACK RFC 9204. Setiap sambungan hanya menggunakan satu sambungan QUIC, semua aliran kekal pada teras masing-masing, dan tiada `Arc`, kunci, objek `dyn` atau future yang dibungkus dalam laluan permintaan.

## Penilaian Prestasi

Perbandingan hujung ke hujung dilakukan menggunakan pelayan dwi-tindan [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Ujian dijalankan pada mesin tempatan dan semua nilai dalam terminal adalah hasil pengukuran sebenar:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Ciri-ciri Utama

- Melaksanakan bingkai `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` dan `MAX_PUSH_ID` seperti yang ditetapkan dalam RFC 9114.
- Bingkai pertama dalam aliran kawalan mestilah `SETTINGS`; aliran sehala utama yang berulang akan ditolak, dan permintaan baharu akan ditolak mengikut nombor aliran dalam `GOAWAY`.
- Klien tidak pernah mengisytiharkan `MAX_PUSH_ID`; jika menerima `PUSH_PROMISE` atau aliran tolakan, ia akan menutup sambungan dengan `H3_ID_ERROR`; pelayan pula akan menolak `PUSH_PROMISE` dengan `H3_FRAME_UNEXPECTED`.
- Jenis bingkai tidak dikenali, jenis bingkai GREASE dan item tetapan tidak dikenali diabaikan dengan selamat; nombor bingkai yang dikhaskan untuk HTTP/2 ditolak dengan `H3_FRAME_UNEXPECTED`.
- Jadual statik QPACK, integer berawalan, rentetan Huffman yang dikongsi melalui [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), aliran sehala pengekod dan penyahkod, sisipan jadual dinamik, penyalinan, penyingkiran melingkar, pengesahan segmen, pembatalan aliran dan penambahan kiraan sisipan. Nama medan dan nilai medan panjang bukan Huffman dirujuk terus daripada penimbal bingkai HEADERS, tanpa lagi menyalin setiap medan secara berasingan.
- Apabila kiraan sisipan yang diperlukan untuk segmen medan belum tercapai, tunggu aliran pengekod pihak lawan; sebaik sahaja entri tiba, nyahkod serta-merta dan tertakluk pada had aliran terhalang yang telah diisytiharkan.
- Pengekod mengesahkan kemajuan mengikut segmen dan mengemas kini kiraan sisipan yang telah diterima, dan selepas tetingkap entri jadual dinamik bagi kiraan tersebut habis digunakan, ia tidak lagi menyisip ke dalam jadual dinamik; Required Insert Count tidak akan dibaca oleh pihak lawan sebagai nilai lilitan.
- Jenis sambungan pelayan dan klien menyediakan pengepala permintaan, badan permintaan penstriman, trailer, respons penstriman dan `GOAWAY`.
- Pelayan menghurai pengepala permintaan secara berasingan untuk setiap aliran permintaan; pengepala permintaan yang perlahan tidak akan menghalang aliran yang diterima selepas itu.
- Apabila badan permintaan atau badan respons yang belum selesai dibaca dibuang, hantar `STOP_SENDING` kepada pihak lawan dan bebaskan aliran serta kuota kawalan aliran sambungan.
- `read_timeout` hanya mengekang pengesahan aliran sehala serta bacaan tunggal bagi aliran permintaan atau respons; aliran kawalan dan aliran QPACK yang telah diwujudkan boleh kekal senyap untuk jangka masa yang lama, oleh itu ia bukan masa tamat kelesuan sambungan.
- `head_timeout` mengekang jumlah masa untuk satu pengepala lengkap sejak mula dibaca (termasuk menunggu bait pertama) sehingga penyahkodan medan selesai, termasuk masa menunggu QPACK terhalang; pengepala yang perlahan atau terhalang tidak akan menempah tugas pengepala untuk jangka masa yang lama; bacaan badan masih hanya dikekang oleh `read_timeout`.
- Penulisan respons semasa menunggu blok seterusnya turut memantau `STOP_SENDING` daripada pihak lawan; apabila aliran dibatalkan, pengeluar segera dibangkitkan untuk keluar.
- Pengepala permintaan disemak mengikut RFC 9114: nama pengepala mesti huruf kecil, nilai medan tidak boleh bermula atau berakhir dengan SP atau HTAB, pengepala pseudo mesti mendahului medan biasa, pengepala pseudo tidak boleh berulang, medan per-hentian dilarang, dan `content-length` disemak.

## Penggunaan

Contoh lengkap yang boleh dijalankan terdapat dalam `examples/echo.rs`: ia memulakan titik akhir QUIC yang ditandatangani sendiri, memproses satu permintaan dan mencetak respons.

Selepas pengesahan QUIC selesai, pelayan:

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

Konfigurasi TLS untuk QUIC mesti menyenaraikan `hio_h3::ALPN_H3` dalam `alpn_protocols`.

## Antara muka

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Tetapan dalam bingkai `SETTINGS` pihak lawan.
- `QpackEncoder` dan `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` dan `static_entry`: jadual dinamik dan entri statik RFC.
- `HeaderField`、`RequestHead`、`ResponseHead` dan `validate_field`: jenis pengepala yang dinyahkod dan pengesahan sintaks medan.
- `response_from_field` dan `trailer_from_field`: menghurai segmen pengepala respons dan segmen trailer, setiap medan hanya menjalani imbasan tatabahasa sekali sahaja, `content-length` turut dihurai dalam imbasan yang sama.
- `Error`、`Result`、`code` dan `ALPN_H3`: jenis ralat dan pemalar protokol.
