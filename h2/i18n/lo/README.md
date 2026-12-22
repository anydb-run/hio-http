[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![ຈີນກົງ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

ຕົວເລກພື້ນຖານຂອງແບບເສັ້ນ HTTP/2 ທີ່ເຄີມເຄນ ແລະ ເຊີເວີຂອງ hio ແບ່ງໃຊ້ຮ່ວມກັນ.

ມັນນຳສ່ວນທີ່ທັງສອງຝ່າຍຕ້ອງຮັກສາໃຫ້ແມ່ນໄດ້ວາງຢູ່ຮ່ວມກັນ: HPACK ຕາມ RFC 7541, ການເພີງ ແລະ ແກ້ມ frame ຕາມ RFC 9113, ແລະ ໄປສະນີຄາວຍການເຜີຍແຜ່ເກນໃນ core ຄຽງດຽວ. Buffer ແບ່ງໃຊ້ຮ່ວມກັນໃຊ້ `hio_buf::LocalBuf`, field ແລະ frame payload ທີ່ແກ້ມໄປແລະແນ່ໄປຫາ read window ຂອງການສົ່ງ, ບໍ່ແບ່ງຮຽບ (copy) ອີກ. ໂມດູນແຕ່ລະຕົວເປັນແຍກກັນ, ຜູ້ເອີ້ນໃຊ້ສະເພາະສ່ວນທີ່ຕ້ອງການເທົ່ານັ້ນ.

## ຄຸນສົມບັດຫຼັກ

- ຕາຕະລາງສະຖິດຂອງ HPACK ຖືກສ້າງຂຶ້ນໃນຕາວ່າງ compile-time, ການເພີງ field ທີ່ໃຊ້ທົ່ວໄປ ໃຊ້ແຕ່ການຄົ້ນຫາຕາຕະລາງຄັ້ງດຽວ, ບໍ່ສະກັບສະກາກ, ບໍ່ແບ່ງໃຊ້ (allocate).
- ຕາຕະລາງ Huffman ມາຈາກ `hio_http_base`; ການແກ້ມໃຊ້ຕາຕະລາງດວງດວງ 12-bit ແກ້ມໄດ້ 1–2 ສັນຍາລັກໃນຄັ້ງດຽວ, ໂຄ້ງຍາວກັບໄປໃຊ້ການແກ້ມ bit-by-bit ທົ່ວໄປ; padding bits, EOS ທຶງໃນ ແລະ ຂີດການຂະຫຍາຍ ທັງໝົດຖືກກວດສອບ.
- ຕາຕະລາງ dynamic ນຳ byte ຂອງ entry ທັງໝົດມາວາງຢູ່ໃນ `LocalBufMut` ຄຽງດຽວ, ສ້າງດູດຕະລາງ ring ໃຫ້ຜູ້ອະທິບາຍ (descriptor) ເທົ່ານັ້ນ; ແຖບ hash ຂອງຊື່ ເຮັດໃຫ້ exact match ແລະ name-only match ໄດ້ໃນການຊ່ອງຄັ້ງດຽວ.
- Decoder ເຖິງແມ່ນຈະຜ່ານຂີດສູງສຸດຂອງຜູ້ເອີ້ນ ກໍ່ຈະຕິດຕາມ header block ໃຫ້ສຳເລັດ, ເພື່ອຮັບປະກັນວ່າຕາຕະລາງ dynamic ທີ່ແບ່ງໃຊ້ຮ່ວມກັນຈະ sync ກັບ peer; ຜ່ານຂີດ ຈະເຮັດໃຫ້ແຕ່ stream ທີ່ກ່ຽວພັນລົງໄປເທົ່ານັ້ນ.
- Frame reader ໃຊ້ read window ຄຽງດຽວຊ້ຳໃໝ່, frame ຕັ້ງສົມບູນ ຖືກຕັດເປັນ window view ໂດຍກົງ, frame ນ້ອຍ ບໍ່ເພີ່ມຈຳນວນການອ່ານ, ແລະ ບໍ່ແບ່ງໃຊ້ແຍກ.
- ໄປສະນີຄາວຍການເຜີຍແຜ່ເກນ ໃຊ້ `Cell<u64>` ທະຊິນລະບຸເກນ; ຜູ້ຢາກຈາກລໍຖ້າ ທີ່ຮັບຕົວເກນກ່ອນ ຈຶ່ງເຮັດ registration, ການປ່ຽນແປງສະຖານະທີ່ເກີດຂຶ້ນຢູ່ຫ່າງຈາກການກວດສອບ ແລະ registration ບໍ່ຈະເສຍການ wake.
- ການລໍຖ້າແຕ່ລະຄັ້ງມີ node ຂອງຕົນເອງ, ການລໍຖ້າຫຼາຍຕົວທີ່ແບ່ງໃຊ້ task waker ຄຽງດຽວ ບໍ່ຈະ wake ຫຼື cancel ກັນ.
- ໄດ້ຖືກຄວາມຕ້ອງການແຕ່ `hio_buf`, `hio_sync` ແລະ `hio_trait` ເທົ່ານັ້ນ, ບໍ່ຈອມກັບ transport ຫຼື event loop ໂດຍສະເພາະ.

## ການໃຊ້

ໂມດູນສາມຕົວ ເປັນ import ໄດ້ແຍກກັນ. ອ່ານ frame ຄຽງດຽວ:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx ເປັນ transport ທີ່ເປັນ AsyncReadRent ເກີດໃດກໍ່ໄດ້.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id ແລະ frame.payload
}
```

ແກ້ມ header block ຂອງ request:

```rust
use hio_h2::hpack::HpackDecoder;

// raw ເປັນ header block ຕັ້ງສົມບູນ ດ້ວຍ LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size ແມ່ນ header list size ຕາມ RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name ແລະ field.val ເປັນ LocalBuf view.
  }
}
```

ເພີງ field ຄຽງດຽວ:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

ລໍຖ້າການປ່ຽນແປງຂອງສະຖານະທີ່ແບ່ງໃຊ້ຮ່ວມກັນ:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## API

- `frame`：`Frame` ແລະ `FrameReader`，`read_frame`、`read_frame_bounded`、`body_range`、`read_u32`、`frame_buf`、`head_buf`、`data_head`、`goaway_payload`、`setting_frame`，ແລະ ປະເພດ frame、flag、error code、setting identifier ແລະ ສະເປນຕ່າງໆ。
- `head`：`PendingHead`, `HeadFragErr` ແລະ `MAX_EMPTY_FRAG`, ເຊື່ອມຕໍ່ບລັອກຫົວຂໍ້ຂ້າມ `CONTINUATION` ແບບເພີ່ມລັດ ຕາມຂອບເຂດໄບຕ໌ສູງສຸດ ແລະ ງົບປະມານເຟຣມວ່າງ.
- `hpack`：`HpackEncoder`、`HpackDecoder`、`DecodedBlock`、`HpackField`、`HpackError`、`MAX_DYNAMIC_TABLE_SIZE` ແລະ `ENTRY_OVERHEAD`，ກວດສອບ trailer segment `trailer_ok`，Huffman ເພີງ/ແກ້ມ ໂດຍ `hio_http_base` ເຮັດ re-export：`huffman_encode`、`huffman_encode_into`、`huffman_len`、`huffman_decode`。
- `gate`：`Gate::new`、`ver`、`bump` ແລະ `wait`。
- `mux`：ເມຊີນສະຖານະການແບ່ງຊ່ອງສັນຍານຂອງການເຊື່ອມຕໍ່ທີ່ລູກຄ້າ ແລະ ເຊີບເວີໃຊ້ຮ່ວມກັນ（`conn::{Conn, Slot, Role, Fail}`）, ໜ້າຕ່າງຮັບ ແລະ ການວັດແທກຄະແນນເຊື່ອມໂຍງ（`flow::{ConnFlow, StreamFlow}`）, ພື້ນທີ່ລະບຸສາຍ（`id::StreamId`）, ຄິວເຟຣມສົ່ງອອກ（`out::{Out, MAX_PENDING_CTRL}`）, ງານຂຽນອອກແບບຈຸດ（`pump::{Writer, write_pump}`, ຮອງຮັບການຫຼຸດລຳດັບອັດຕະໂນມັດສຳລັບ `Unsupported`） ແລະ ການສົ່ງບົດເນື້ອຄວບຄຸມໄຫຼ（`send::{Env, SendSlot, SendEnd, send_body}`）.
