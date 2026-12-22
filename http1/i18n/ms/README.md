[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inggeris](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Cina Ringkas](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio membahagikan lapisan bait HTTP/1.1 yang dikongsi antara klien dan pelayan kepada bingkai.

Kedua-dua arah menghurai format baris yang sama, justeru teras penghuraian yang sensitif kepada keselamatan hanya mengekalkan satu salinan: pemisahan baris medan, tetingkap bacaan awal, penyahkodan penghantaran chunked, serta pelipatan medan sambungan/bingkai. Jadual token RFC 9110 dan imbasan bait kawalan diambil daripada [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), dan dikongsi dengan HTTP/2 serta HTTP/3. Setiap lapisan protokol hanya mengekalkan baris permulaan, strategi arah, dan pemetaan ralatnya sendiri.

## Ciri-ciri utama

- Imbasan bait kawalan yang dikongsi menilai lapan bait sekali gus mengikut saiz perkataan mesin, manakala jadual token dijana semasa kompilasi.
- Nama medan dan nilai medan kedua-duanya merupakan julat bait pada tetingkap bacaan; pemisahan medan tidak menyalin kandungannya.
- Tetingkap bacaan hanya mara ke kedudukan yang telah digunakan tanpa mengalihkan bait, dan pengepala lengkap terus dipecahkan kepada paparan tanpa salinan dalam blok yang sama.
- Pengimbas pengepala berperingkat yang tunggal menyimpan kursor baris, penentuan CRLF dan baris kosong, bilangan medan, serta dua had maksimum; klien dan pelayan hanya menyediakan baris permulaan, strategi arah, dan pembinaan ralat.
- Pelipatan medan `Connection`, `Content-Length`, dan `Transfer-Encoding` dilaksanakan sekali sahaja dalam crate ini; kedua-dua hujung hanya memilih strategi untuk panjang berulang dan pengekodan yang tidak diketahui.
- Penyahkod chunked hanya menyimpan mesin keadaan; tetingkap bacaan, penghantaran, dan masa tamat disediakan oleh sambungan.
- Satu jenis ralat tunggal membezakan penyeludupan, protokol, medan, had dilebihi, EOF, masa tamat, dan kegagalan penghantaran; setiap sisi memetakannya kepada ralatnya sendiri.
- Hanya bergantung pada `hio_buf`, `hio_exec`, dan `hio_trait`, tanpa terikat pada penghantaran atau gelung peristiwa tertentu.

## Penggunaan

Membahagikan medan dalam satu baris:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name dan field.val meminjam bait input.
```

Membaca pengepala pada sebarang penghantaran `AsyncReadRent`, kemudian membaca badan chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Terus isi tetingkap bacaan sehingga ia mengandungi pengepala lengkap, kemudian pecahkan pengepala tersebut.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Serahkan bait kepada pemanggil, kemudian gunakannya.
  body.consume(cnt);
}
```

## Antara muka

- Tatabahasa: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Julat: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Pelipatan bingkai: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Tetingkap bacaan: `Recv`.
- Imbasan pengepala: `HeadScan`, `HeadLine`.
- Badan: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Ralat: `FrameErr`, `TXT_BARE_LF`, serta teks `text` yang dikongsi oleh klien dan pelayan.
