[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Tionghoa Sederhana](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Lapisan byte HTTP/1.1 untuk pemformatan paket yang digunakan bersama oleh klien dan server hio.

Kedua arah mengurai format kawat yang sama, sehingga inti penguraian yang sensitif terhadap keamanan hanya disimpan satu kali: pemotongan baris field, jendela prabaca, dekoding transfer chunked, serta pelipatan field koneksi/framing. Tabel token RFC 9110 dan pemindaian byte kontrol berasal dari [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), dan digunakan bersama dengan HTTP/2 serta HTTP/3. Setiap lapisan protokol hanya menyimpan baris awal, kebijakan arah, dan pemetaan galatnya sendiri.

## Fitur inti

- Pemindaian byte kontrol yang digunakan bersama memeriksa delapan byte sekaligus per kata mesin, sedangkan tabel token dihasilkan saat kompilasi.
- Nama dan nilai field keduanya berupa rentang byte pada jendela baca; pemotongan field tidak menyalin isinya.
- Jendela baca hanya memajukan posisi yang telah dikonsumsi tanpa memindahkan byte, sehingga header lengkap langsung dipotong menjadi tampilan zero-copy dari blok yang sama.
- Pemindai header inkremental tunggal memegang kursor baris, penentuan CRLF dan baris kosong, penghitung field, serta dua batas atas; klien dan server hanya menyediakan baris awal, kebijakan arah, dan konstruksi galat.
- Pelipatan field `Connection`, `Content-Length`, dan `Transfer-Encoding` diimplementasikan sekali di crate ini; kedua sisi hanya memilih kebijakan untuk panjang duplikat dan coding yang tidak dikenal.
- Dekoder chunked hanya menyimpan mesin status; jendela baca, transfer, dan timeout disediakan oleh koneksi.
- Satu tipe galat membedakan smuggling, protokol, field, batas terlampaui, EOF, timeout, dan kegagalan transfer; masing-masing sisi memetakannya ke galat lokalnya.
- Hanya bergantung pada `hio_buf`, `hio_exec`, dan `hio_trait`, tanpa mengikat pada transfer atau event loop tertentu.

## Penggunaan

Memotong satu baris field:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name dan field.val meminjam byte dari input.
```

Membaca header pada transfer `AsyncReadRent` apa pun, lalu membaca badan chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Terus isi jendela baca hingga berisi header lengkap, lalu potong keluar header.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Serahkan byte ke pemanggil, lalu konsumsi.
  body.consume(cnt);
}
```

## Antarmuka

- Gramatika: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Rentang: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Pelipatan framing: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Jendela baca: `Recv`.
- Pemindaian header: `HeadScan`, `HeadLine`.
- Badan: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Galat: `FrameErr`, `TXT_BARE_LF`, serta teks `text` yang digunakan bersama oleh klien dan server.
