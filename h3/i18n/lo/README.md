# hio_h3

ວັດທະນະການ HTTP/3 ແລະ QPACK ທີ່ສ້າງຂຶ້ນອີງໃສ່ຊັ້ງການສົ່ງຜ່ານ [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

crate ນີ້ປະສານງານເຟຣມ, ຮ່ອງຄວບຄຸມ ແລະ ຮ່ອງຄົ້ນຫາຄາບທາງຕາມ RFC 9114, ບວກກັບຕາຕະລາງສະຖິຕິຂອງ QPACK ຕາມ RFC 9204 ແລະ ຕາຕະລາງດີນາມິກມີຂີດຈຳກັດທີ່ແບ່ງປັນລະຫ່ວງການຄົ້ນຫາທັງໝົດໃນເສັ້ນເຊື່ອມຕໍ່ດຽວກັນ. ແຕ່ລະເສັ້ນເຊື່ອມຕໍ່ໃຊ້ພຽງເສັ້ນ QUIC ດຽວ, ຮ່ອງທັງໝົດຢູ່ໃນຄໍທີ່ເປັນຂອງມັນ, ໃນເສັ້ນທາງຄົ້ນຫາບໍ່ມີ `Arc`, ຄລັອກ, ອົບເຈັກ `dyn` ຫຼື future ທີ່ຖືກປົກ.

## ການປະເມີນປະສິດທິພາບ

ປຽບທຽບຕົ້ນສຸດຜ່ານເຊີວເຣສອງຕົ້ງຂອງ [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). ປະຕິບັດໃນຄອມພິວເຕີຂອງທ້ອງຖິ່ນ, ຄ່າໃນທີຣມິນານທັງໝົດເປັນການວັດຈິງ:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## ຂໍ້ເດັ່ນຂອງແກນ

- ປະສານງານເຟຣມ `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` ແລະ `MAX_PUSH_ID` ຕາມ RFC 9114.
- ເຟຣມຄວບຄຸມເລື່ອນຕົ້ນຕ້ອງເປັນ `SETTINGS`, ຕຳໄລ່ຮ່ອງໜຶ່ງທາງທີ່ຊ້ອນ, ແລະ ຕຳໄລ່ການຄົ້ນຫາໃໝ່ຕາມເລກຮ່ອງໃນ `GOAWAY`.
- ໄຄລີແນບໍ່ເຄີຍກາງເລີຍ `MAX_PUSH_ID`, ເມື່ອຮັບ `PUSH_PROMISE` ຫຼື ຮ່ອງ push ຈະປິດເສັ້ນເຊື່ອມຕໍ່ດ້ວຍ `H3_ID_ERROR`; ເຊີວເຣຮັບ `PUSH_PROMISE` ກໍຍັງຕຳໄລ່ດ້ວຍ `H3_FRAME_UNEXPECTED`.
- ປະເພດເຟຣມບໍ່ຮູ້, ເຟຣມ GREASE ແລະ ການຕັ້ງຄວາມບໍ່ຮູ້ຈະຖືກຍອມຮັບຢ່າງປອດໄພ; ເລກເຟຣມທີ່ຖືກຮັກສາໄວ້ສຳຫວັດ HTTP/2 ຈະຖືກຕຳໄລ່ດ້ວຍ `H3_FRAME_UNEXPECTED`.
- ຕາຕະລາງສະຖິຕິ QPACK, ເລກເຕີບໜຶ່ງເມື່ອ, ສາຍອັກສອນ Huffman ທີ່ແບ່ງປັນຜ່ານ [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), ຮ່ອງໜຶ່ງທາງຂອງ encoder ແລະ decoder, ການເຊື່ອງຕາຕະລາງດີນາມິກ, ການຄື, ການຖອນອອກຢ່າງຮີງ, ການຢືນຢັນສ່ວນ, ການຍົກເລີກຮ່ອງ ແລະ ການເພີ່ມໜັງສະເດືອນເຊື່ອງ. ສາຍອັກສອນຊາຍສຳຫວັດທີ່ບໍ່ແມ່ນ Huffman ຈະໄດ້ຮັບອ້າງ buffer ເຟຣມ HEADERS ໂດຍກົງ, ບໍ່ຕ້ອງຄືຕໍ່ແຕ່ລະສາຍອັກສອນ.
- ເມື່ອໜັງສະເດືອນເຊື່ອງທີ່ສ່ວນສາຍອັກສອນຕ້ອງການຍັງບໍ່ມາເຖິງ, ຈະລໍຖ້າຮ່ອງ encoder ຂອງຝ່າຍສູນ, ເມື່ອສາມາດແມ່ນປີກຂຶ້ນໄດ້ທັນທີ, ແລະ ຖືກກຳກັບດ້ວຍຂີດຈຳກັດຮ່ອງທີ່ຖືກກາງເລີຍ.
- ຕົວອັດລັບຈະຍ້າຍຈຳນວນການດ້ວຍຖືກຮັບຕາມການຢືນຢັນຕາມຊ່ວງ, ແລະ ຫຼັງຈາກຈຳນວນນັ້ນບວກກັບຈອມຂໍ້ໃນໃບເຄື່ອນແລ້ວໃຊ້ຖ້ຽວ, ຈະຢຸດການດ້ວຍຖືກເຂົ້າໃນໃບເຄື່ອນ, ແລະ Required Insert Count ຈະບໍ່ຖືກຄູ່ສຳຮາດອ່ານເປັນຄ່າຟອກຕ້ອງ.
- ເສັ້ນເຊື່ອມຕໍ່ຂອງເຊີວເຣ ແລະ ໄຄລີແນໃຫ້ເລກສາຍອັກສອນຄົ້ນຫາ, ຮ່ອງຂໍ້ມູນຄົ້ນຫາ, trailer, ຮ່ອງຕອບ ແລະ `GOAWAY`.
- ເຊີວເຣແກ້ໄຂເລກສາຍອັກສອນຄົ້ນຫາແຕ່ລະຮ່ອງໃນແຕ່ລະວັນ, ເລກສາຍອັກສອນຊ້າຍຈະບໍ່ກ້າງຮ່ອງທີ່ຖືກຮັບຕໍ່ມາ.
- ເມື່ອຂໍ້ມູນຄົ້ນຫາ ຫຼື ຂໍ້ມູນຕອບທີ່ຍັງບໍ່ອ່ານຖ້ວມຖືກຖອນອອກ, ຈະສົ່ງ `STOP_SENDING` ໄປຫາຝ່າຍສູນ, ແລະ ເປີດຮ່ອງ ແລະ ເງື່ອນໃຈຄວບຄຸມເສັ້ນເຊື່ອມຕໍ່.
- `read_timeout` ກຳກັບພຽງການເຊື່ອມຕໍ່ຮ່ອງໜຶ່ງທາງ ແລະ ການອ່ານຄັ້ງດຽວຂອງຮ່ອງຄົ້ນຫາ ຫຼື ຮ່ອງຕອບ; ຮ່ອງຄວບຄຸມ ແລະ ຮ່ອງ QPACK ທີ່ຖືກສ້າງແລ້ວສາມາດຢູ່ຊ້ອນໄດ້ດົນ, ດັ່ງນັ້ນມັນບໍ່ແມ່ນໄລຍະວັກເວນຂອງເສັ້ນເຊື່ອມຕໍ່.
- `head_timeout` ກຳກັບເວລາລວມຈາກການເລີ່ມອ່ານເລກສາຍອັກສອນຄົບເຫຼືອ (ລວມທັງລໍຖ້າບາດທຳອິດ) ຈາກການແກ້ໄຂສາຍອັກສອນສຳເລັດ, ລວມທັງການລໍຖ້າ QPACK ທີ່ຖືກກ້າງ, ເລກສາຍອັກສອນຊ້າ ຫຼື ທີ່ຖືກກ້າງຈະບໍ່ກ້າງໜ້າທີ່ເລກສາຍອັກສອນດົນ; ການອ່ານ body ຍັງຖືກກຳກັບດ້ວຍ `read_timeout` ເທົ່າ.
- ການຂຽນຕອບໃນຂະນະລໍຖ້າຕາເນັ່ງຕໍ່ໄປຈະກຳລັງກວດເບິ່ງ `STOP_SENDING` ຂອງຝ່າຍສູນ, ເມື່ອຮ່ອງຖືກຍົກເລີກຈະຕື້ນຜູ້ຜະລິດອອກແທ້ທັນທີ.
- ເລກສາຍອັກສອນຄົ້ນຫາຖືກກວດສອບຕາມ RFC 9114: ນາມສາຍອັກສອນຕ້ອງເປັນຕົວຜັກ, ຄ່າສາຍອັກສອນບໍ່ໄດ້ເລີ່ມ ຫຼື ສິ້ນສຸດດ້ວຍ SP ຫຼື HTAB, ຊື້ນສາຍອັກສອນຕ້ອງຢູ່ກ່ອນສາຍອັກສອນທຳມະດາ, ຊື້ນສາຍອັກສອນບໍ່ໄດ້ຊ້ອນ, ຫ້າມສາຍອັກສອນ per-hop, ແລະ ກວດ `content-length`.

## ການນຳໃຊ້

ຕົວຢ່າງຄົບຖ້ວນທີ່ປະຕິບັດໄດ້ເຫຼືອໃນ `examples/echo.rs`: ມັນເປີດຕໍ່ QUIC ທີ່ແນມຕົນເອງ, ພິຈາລະນາການຄົ້ນຫາດຽວ ແລະ ປີກຕອບ.

ເຊີວເຣຫຼັງຈາກການເຊື່ອມຕໍ່ QUIC ສຳເລັດ:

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

ໄຄລີແນ:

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

ການຕັ້ງຄວາມ TLS ຂອງ QUIC ຕ້ອງລຽງ `hio_h3::ALPN_H3` ໃນ `alpn_protocols`.

## ເນື້ອໃນ

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: ການຕັ້ງຄວາມໃນເຟຣມ `SETTINGS` ຂອງຝ່າຍສູນ.
- `QpackEncoder` ແລະ `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` ແລະ `static_entry`: ຕາຕະລາງດີນາມິກ ແລະ ສາມາດຕາຕະລາງສະຖິຕິ RFC.
- `HeaderField`、`RequestHead`、`ResponseHead` ແລະ `validate_field`: ປະເພດສ່ວນຫົວທີ່ຖືກຖອດລະຫັດ ແລະ ການກວດສອບໄວຍາກາດຂອງຟີລດ.
- `response_from_field` ແລະ `trailer_from_field`: ວິເຄາະສ່ວນຕົວພັນ response ແລະ ສ່ວນ trailer, ຕົ້ນແຕ່ລະຂໍ້ຈະວິເຄາະພຽງຄັ້ງດຽວ, `content-length` ຖືກວິເຄາະໃນການວິເຄາະຄັ້ງດຽວກັນນັ້ນ.
- `Error`、`Result`、`code` ແລະ `ALPN_H3`: ປະເພດຂໍ້ຜິດພາດ ແລະ ຄ່າຄົງທີ່ຂອງໂປຣໂຕຄອນ.
