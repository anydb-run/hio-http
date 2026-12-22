[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inggris](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Bahasa Mandarin Sederhana](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitif format lini HTTP/2 yang digunakan bersama oleh klien dan server hio.

Bagian yang harus konsisten di kedua sisi disatukan: HPACK RFC 7541, penyandian dan penguraian bingkai RFC 9113, serta gerbang siaran generasi pada satu inti. Buffer secara seragam menggunakan `hio_buf::LocalBuf`; bidang yang telah diuraikan dan muatan bingkai menunjuk ke jendela baca transmisi, sehingga tidak perlu menyalin lagi. Modul-modulnya saling independen, dan pemanggil hanya menyertakan bagian yang dibutuhkan.

## Fitur Inti

- Tabel statis HPACK dihasilkan saat kompilasi; pengodean bidang yang umum digunakan hanya memerlukan satu kali pencocokan tabel, tanpa pemindaian maupun alokasi.
- Tabel Huffman berasal dari `hio_http_base`; penguraian menggunakan tabel cepat 12 bit untuk menguraikan satu hingga dua simbol sekaligus, sedangkan kode panjang kembali ke penguraian bit demi bit sesuai spesifikasi. Bit pengisi, EOS yang disematkan, serta batas ekspansi semuanya diverifikasi.
- Untuk tabel dinamis, byte entri dipusatkan dalam satu `LocalBufMut`, dan hanya deskriptor yang mempertahankan indeks melingkar. Rantai hash nama memungkinkan pencocokan persis maupun pencocokan berdasarkan nama saja diselesaikan dengan satu kali penelusuran.
- Meskipun melebihi batas yang ditetapkan pemanggil, pengurai tetap mengonsumsi seluruh blok header untuk memastikan tabel dinamis yang dibagikan tetap sinkron dengan pihak lawan; pelampauan batas hanya membuat aliran terkait gagal.
- Pembaca bingkai menggunakan kembali jendela baca yang sama. Bingkai utuh langsung diiris menjadi tampilan jendela; bingkai kecil tidak menambah jumlah pembacaan maupun memerlukan alokasi terpisah.
- Gerbang siaran generasi menggunakan `Cell<u64>` untuk mencatat generasi. Penunggu terlebih dahulu menggantikan nilai generasi lalu mendaftar, sehingga perubahan status yang terjadi antara pemeriksaan dan pendaftaran tidak akan membuat notifikasi bangun terlewat.
- Setiap penunggu memegang node independen; beberapa penunggu yang berbagi pemanggil tugas yang sama tidak akan saling membangunkan atau membatalkan.
- Hanya bergantung pada `hio_buf`, `hio_sync`, dan `hio_trait`, tanpa terikat pada transmisi atau event loop tertentu.

## Penggunaan

Tiga modul dapat disertakan secara terpisah. Membaca satu bingkai:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx adalah transmisi AsyncReadRent apa pun.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id, dan frame.payload
}
```

Menguraikan blok header permintaan:

```rust
use hio_h2::hpack::HpackDecoder;

// raw adalah LocalBuf yang berisi seluruh blok header.
let mut dec = HpackDecoder::new();
// max_list_size adalah header list size sebagaimana ditentukan dalam RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name dan field.val adalah tampilan LocalBuf.
  }
}
```

Mengodekan sebuah bidang:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Menunggu perubahan status yang dibagikan:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Antarmuka

- `frame`: `Frame` dan `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, serta konstanta tipe bingkai, flag, kode kesalahan, pengidentifikasi pengaturan, dan ukuran.
- `head`: `PendingHead`, `HeadFragErr` dan `MAX_EMPTY_FRAG`, menggabungkan blok header lintas `CONTINUATION` secara bertahap sesuai batas byte dan kuota frame kosong.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE`, dan `ENTRY_OVERHEAD`; verifikasi segmen penutup `trailer_ok`; penyandian dan penguraian Huffman diekspor ulang dari `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump`, dan `wait`.
- `mux`: mesin status multiplexing koneksi yang digunakan bersama klien dan server (`conn::{Conn, Slot, Role, Fail}`), jendela penerimaan dan pengukuran kredit (`flow::{ConnFlow, StreamFlow}`), ruang pengidentifikasi aliran (`id::StreamId`), antrean frame keluar (`out::{Out, MAX_PENDING_CTRL}`), tugas penulisan batch (`pump::{Writer, write_pump}`, mendukung fallback urutan otomatis untuk `Unsupported`), serta pengiriman body dengan kontrol aliran (`send::{Env, SendSlot, SendEnd, send_body}`).
