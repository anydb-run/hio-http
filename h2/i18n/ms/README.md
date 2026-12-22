[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inggeris](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Cina Ringkas](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitif format talian HTTP/2 yang dikongsi antara klien dan pelayan hio.

Ia mengumpulkan bersama bahagian yang mesti dipelihara secara konsisten oleh kedua-dua pihak: HPACK RFC 7541, pengekodan dan penyahkodan bingkai RFC 9113, serta get siaran generasi pada teras tunggal. Penimbal secara seragam menggunakan `hio_buf::LocalBuf`; medan yang dinyahkod dan muatan bingkai merujuk terus ke tetingkap bacaan penghantaran, tanpa penyalinan lagi. Modul-modulnya saling bebas, dan pemanggil hanya perlu menyertakan bahagian yang diperlukan.

## Ciri-ciri teras

- Jadual statik HPACK dijana semasa masa kompilasi; pengekodan medan yang kerap digunakan hanya memerlukan satu carian padanan jadual, tanpa imbasan atau peruntukan.
- Jadual Huffman diperoleh daripada `hio_http_base`; penyahkodan menggunakan jadual pantas 12 bit untuk menyahkod satu hingga dua simbol sekaligus, manakala kod panjang kembali kepada penyahkodan bit demi bit mengikut spesifikasi; bit tambahan, EOS terbenam, dan had pengembangan semuanya disemak.
- Jadual dinamik mengumpulkan bait entri dalam satu `LocalBufMut`, dan hanya mengekalkan indeks gelung untuk deskriptor; rantaian cincangan nama membolehkan padanan tepat dan padanan nama sahaja diselesaikan dengan satu laluan sahaja.
- Penyahkod akan tetap menggunakan blok pengepala yang lengkap walaupun melebihi had pemanggil, bagi memastikan jadual dinamik yang dikongsi kekal segerak dengan pihak jauh; had yang dilampaui hanya menyebabkan aliran berkenaan gagal.
- Pembaca bingkai menggunakan semula tetingkap bacaan yang sama; bingkai lengkap terus dipecahkan kepada paparan tetingkap, manakala bingkai kecil tidak menambah bilangan bacaan atau membuat peruntukan berasingan.
- Get siaran generasi menggunakan `Cell<u64>` untuk merekodkan generasi; pihak yang menunggu menggantikan generasi terlebih dahulu sebelum mendaftar, supaya perubahan keadaan yang berlaku antara semakan dan pendaftaran tidak menyebabkan kejutannya terlepas.
- Setiap pihak yang menunggu memegang nod yang berasingan; pelbagai pihak yang menunggu yang berkongsi penggera tugas yang sama tidak akan mengejutkan atau membatalkan satu sama lain.
- Hanya bergantung pada `hio_buf`, `hio_sync`, dan `hio_trait`, tanpa terikat pada penghantaran atau gelung peristiwa tertentu.

## Penggunaan

Tiga modul ini boleh disertakan secara berasingan. Membaca satu bingkai:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx ialah sebarang penghantaran AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id, dan frame.payload
}
```

Menyahkod blok pengepala permintaan:

```rust
use hio_h2::hpack::HpackDecoder;

// raw ialah LocalBuf yang mengandungi blok pengepala lengkap.
let mut dec = HpackDecoder::new();
// max_list_size ialah header list size dalam RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name dan field.val ialah paparan LocalBuf.
  }
}
```

Mengekod satu medan:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Menunggu perubahan keadaan yang dikongsi:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Antara muka

- `frame`: `Frame` dan `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, serta pemalar untuk jenis bingkai, tanda, kod ralat, pengecam tetapan, dan saiz.
- `head`：`PendingHead`、`HeadFragErr` dan `MAX_EMPTY_FRAG`，menggabungkan blok pengepala merentas `CONTINUATION` secara berperingkat mengikut had bait dan bajet bingkai kosong.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE`, dan `ENTRY_OVERHEAD`; semakan bahagian akhir `trailer_ok`; pengekodan dan penyahkodan Huffman dieksport semula daripada `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump`, dan `wait`.
- `mux`：mesin keadaan multipleks sambungan yang dikongsi antara klien dan pelayan（`conn::{Conn, Slot, Role, Fail}`）、tetingkap penerimaan dan pengukuran kredit（`flow::{ConnFlow, StreamFlow}`）、ruang pengenal pasti aliran（`id::StreamId`）、baris gilir bingkai keluar（`out::{Out, MAX_PENDING_CTRL}`）、tugas penulisan berkelompok（`pump::{Writer, write_pump}`，menyokong penurunan balik berurutan automatik untuk `Unsupported`）dan penghantaran kandungan terkawal aliran（`send::{Env, SendSlot, SendEnd, send_body}`）.
