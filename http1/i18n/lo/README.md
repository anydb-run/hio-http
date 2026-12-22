[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![ຈີນເກົ້າງ່າຍ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

ຊັ້ນໄບຕ໌ HTTP/1.1 ສຳລັບການແບ່ງເຟຣມ ທີ່ໃຊ້ຮ່ວມກັນລະຫວ່າງໂຄລຍັນຕ໌ ແລະ ເຊີບເວີຂອງ hio.

ທັງສອງທິດທາງແຍກສ່ວນຮູບແບບເສັ້ນດຽວກັນ, ດັ່ງນັ້ນໂຄເອີແຍກສ່ວນທີ່ອ່ອນໄຫວຕໍ່ຄວາມປອດໄພຈຶ່ງຮັກສາໄວ້ພຽງຊຸດດຽວ: ການແບ່ງແຖວຟີລດ໌, ໜ້າຕ່າງອ່ານລ່ວງໜ້າ, ການແກ້ລະຫັດການສົ່ງແບບ chunked ແລະ ການຫົດຟີລດ໌ Connection/ການແບ່ງເຟຣມ. ແຖວ token ຂອງ RFC 9110 ແລະ ການສະແກນໄບຕ໌ຄວບຄຸມແມ່ນມາຈາກ [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) ແລະ ໃຊ້ຮ່ວມກັບ HTTP/2, HTTP/3. ແຕ່ລະຊັ້ນໂປຣໂຕຄອນຈະຮັກສາໄວ້ພຽງແຕ່ແຖວເລີ່ມຕົ້ນ, �

## ຄຸນສົມບັດຫຼັກ

- ການສະແກນໄບຕ໌ຄວບຄຸມທີ່ໃຊ້ຮ່ວມກັນຈະກວດສອບແປດໄບຕ໌ໃນເທື່ອດຽວຕາມຂະໜາດວໍ່ມືຊີ, ແຖວ token ຖືກສ້າງຂຶ້ນໃນໄລຍະເຄມພິນ.
- ຊື່ຟີລດ໌ ແລະ ຄ່າຟີລດ໌ແມ່ນຊ່ວງໄບຕ໌ເທິງໜ້າຕ່າງການອ່ານ, ການແບ່ງຟີລດ໌ບໍ່ໄດ້ກັບຄືນນຳມາໃຫ້.
- ໜ້າຕ່າງການອ່ານເລື່ອນພຽງຕຳແໜ່ງທີ່ໄດ້ໃຊ້ໄປແລ້ວໂດຍບໍ່ຍ້າຍໄບຕ໌, ຫົວຂໍ້ຄົບຖ້ວນຖືກແບ່ງໂດຍກົງເປັນວິວ zero-copy ໃນບລັອກດຽວກັນ.
- ຕົວສະແກນຫົວຂໍ້ແບບເພີ່ມຂຶ້ນພຽງໜຶ່ງດຽວຖືຕົວສະແດງແຖວ, ການກວດ CRLF ແລະ ແຖວຫວ່າງ, ຈຳນວນຟີລດ໌ ແລະ ຂີດຈຳກັດສອງແຫ່ງ, ສ່ວນລູກຄ້າ ແລະ ເຊີເວີເສີມສະໜອງພຽງແຖວເລີ່ມຕົ້ນ, ຍຸດທະສາດທິດທາງ ແລະ ການສ້າງຂໍ້ຜິດພາດ.
- ການພັບຟີລດ໌ `Connection`, `Content-Length` ແລະ `Transfer-Encoding` ຖືກຈັດການພຽງເທື່ອດຽວໃນ crate ນີ້, ສອງຝ່າຍພາບຟຣູມໄດ້ເລືອກພຽງແຕ່ຍຸດທະສາດຄວາມຍາວທີ່ຊ້ຳ ແລະ ການແປງ coding ທີ່ບໍ່ຮູ້ຈັກ.
- ຕົວແປຜົນ chunked ອັບເກັບພຽງ state machine, ໜ້າຕ່າງການອ່ານ, ການສື່ສານ ແລະ ເວລາໝົດແມ່ນມາຈາກເຄືອຂ່າຍ.
- ປະເພດຂໍ້ຜິດພາດພຽງແປະເພດດຽວແຍກລະຫວ່າງການລັກລອບສົ່ງ, ໂປຣໂຕຄອນ, ຟີລດ໌, ເກີນຂີດ, EOF, ເວລາໝົດ ແລະ ການສື່ສານລົ້ມເຫຼວ, ສອງຝ່າຍແຕ່ລະຝ່າຍແປງໄປເປັນຂໍ້ຜິດພາດຂອງຕົນເອງ.
- ພຽງແຕ່ໝາຍເມື່ອ `hio_buf`, `hio_exec` ແລະ `hio_trait`, ບໍ່ຜູກຕິດກັບການສື່ສານ ຫຼື ວົງຈອນເຫດການຂັ້ນຕອນ.

## ການນຳໃຊ້

ແບ່ງຟີລດ໌ໃນໜຶ່ງແຖວ:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name ແລະ field.val ຍືມໃຊ້ໄບຕ໌ຈາກຂໍ້ມູນເຂົ້າ.
```

ອ່ານຫົວຂໍ້ເທິງການສື່ສານ `AsyncReadRent` ໃດໜຶ່ງ, ກໍ່ອ່ານຮ່າງ chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// ສືບຕໍ່ເຕີມໜ້າຕ່າງການອ່ານຈົນກວ່າຈະມີຫົວຂໍ້ຄົບຖ້ວນ, ກໍ່ຈຶ່ງແບ່ງຫົວຂໍ້ອອກ.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // ສົ່ງໄບຕ໌ໃຫ້ຜູ້ເອີ້ນ, ກໍ່ຈຶ່ງໃຊ້ງານ.
  body.consume(cnt);
}
```

## ໜ້າຕ່າງ

- ແກມມາ: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- ຊ່ວງ: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- ການພັບແບບແບ່ງເຟຣມ: `Framing`, `FramingErr`, `ContentLenPolicy`.
- ໜ້າຕ່າງການອ່ານ: `Recv`.
- ການສະແກນຫົວຂໍ້: `HeadScan`, `HeadLine`.
- ຮ່າງຂໍ້ຄວາມ: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- ຂໍ້ຜິດພາດ: `FrameErr`, `TXT_BARE_LF`, ລວມທັງຂໍ້ຄວາມ `text` ທີ່ລູກຄ້າ ແລະ ເຊີເວີເສີມໃຊ້ຮ່ວມກັນ.
