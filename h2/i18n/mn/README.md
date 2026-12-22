[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Англи](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Хялбар хятад](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio-ийн хэмжээс болон серверийн хамтран ашигладаг HTTP/2 шугамын форматын примитивууд.

Энэ нь хоёр талын заавал ижил байх ёстой хэсгүүдийг нэгтгэн тусгаж авна: RFC 7541 HPACK, RFC 9113 фреймийн кодчлол ба декодчлол, мөн ганц цөм дээрх үеийн зарлалын хаалга. Буферүүдэд нэгдмэлээр `hio_buf::LocalBuf` ашигладаг; декодлогдсон талбар болон фреймийн ачаалал нь дамжуулалтын унших цонх руу заагддаг тул дахин хуулбарлахгүй. Модулиуд бие биеэсээ хамааралгүй, дуудлагч тал зөвхөн хэрэгтэй хэсгүүдийг оруулна.

## Гол онцлогууд

- HPACK-ийн статик хүснэгтийг компиляцийн үед үүсгэдэг тул түгээмэл ашигладаг талбаруудыг кодлохдоо зөвхөн нэг удаа хүснэгтээс хайж тохирох бөгөөд скан хийхгүй, зай хуваарилахгүй.
- Huffman-ийн хүснэгтийг `hio_http_base`-аас авдаг; декодлохдоо 12 битийн хурдан хүснэгтээр нэг удаад нэгээс хоёр тэмдэгт тайлдаг, урт кодуудыг стандартын дагуу битээр тус тус тайлдах арга руу буцаана; дүүргэгч бит, дотор суулгасан EOS болон тэлэлтийн дээд хязгаарыг бүгд шалгана.
- Динамик хүснэгт элементийн байтуудыг нэг `LocalBufMut`-д төвлөрүүлж, зөвхөн дескрипторын төлөө цагираг индекс хадгална; нэрийн хэш гинжин холбоо нь нарийвчлалтай тохиролцоо болон зөвхөн нэрээр тохиролцоог нэг удаах давталтаар гүйцэтгэнэ.
- Декодер нь дуудлагчийн дээд хязгаарыг давсан ч толгойн блокийг бүрэн хэрэглэснээр хамтран ашигладаг динамик хүснэгтийг эсрэг талтай синхрон байлгана; хязгаар давсан тохиолдолд зөвхөн холбогдох урсгал бүтэлгүйтнэ.
- Фрейм уншигч нэг ижил унших цонхыг дахин ашигладаг тул бүрэн фреймийг шууд цонхны үзэгдэл болгон хуваах бөгөөд жижиг фреймүүд унших тоог нэмэхгүй, тусгай зай ч хуваарилахгүй.
- Үеийн зарлалын хаалга `Cell<u64>`-ээр үеийн дугаарыг тэмдэглэнэ; хүлээгчид эхлээд үеийн дугаарыг орлуулж, дараа нь бүртгүүлнэ. Шалгах болон бүртгүүлэх хооронд гарсан төлөвийн өөрчлөлтөөр сэрээлт алдагдахгүй.
- Хүлээлт бүр тусдаа зангилаа эзэмшдэг тул нэг ижил даалгаврын сэрээгчийг хамтран ашиглаж буй олон хүлээлт бие биеэ сэрээх эсвэл цуцлахгүй.
- Зөвхөн `hio_buf`, `hio_sync` болон `hio_trait`-д найдаж, тодорхой дамжуулалт эсвэл үйл явдлын тойрогт холбогдохгүй.

## Ашиглалт

Гурван модулийг тус тусад нь оруулж болно. Нэг фрейм унших:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx бол дурын AsyncReadRent дамжуулалт.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id болон frame.payload
}
```

Хүсэлтийн толгойн блокийг декодлох:

```rust
use hio_h2::hpack::HpackDecoder;

// raw бол бүрэн толгойн блокийн LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size нь RFC 9113-ийн 6.5.2 дахь header list size.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name болон field.val нь LocalBuf үзэгдэл.
  }
}
```

Нэг талбарыг кодлох:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Хамтран ашигладаг төлөвийн өөрчлөлтийг хүлээх:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Интерфейс

- `frame`: `Frame` болон `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, мөн фреймийн төрөл, тэмдэг, алдааны код, тохиргооны таних тэмдэг болон хэмжээний тогтмолууд.
- `head`：`PendingHead`、`HeadFragErr` болон `MAX_EMPTY_FRAG`-ыг ашиглан, байтын дээд хязгаар болон хоосон фреймийн квотын нэмэгдэлд тулгуурлан `CONTINUATION` дунд түрэлцэн туулсан толгойн блокуудыг нэмэгдлээр холбон нийлүүлнэ.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` болон `ENTRY_OVERHEAD`, мөн хойд хэсгийн шалгалт `trailer_ok`; Huffman-ийн кодчлол ба декодчлолыг `hio_http_base`-аас дахин гаргана: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` болон `wait`.
- `mux`：харилцагч болон серверийн хамтран ашигладаг холбооны мультиплексийн төлөвийн автоматын машин（`conn::{Conn, Slot, Role, Fail}`）、хүлээн авах цонх болон кредитийн хэмжилт（`flow::{ConnFlow, StreamFlow}`）、урсгалын таних талбар（`id::StreamId`）、гарах фреймийн дараалал（`out::{Out, MAX_PENDING_CTRL}`）、багцлан бичих даалгавар（`pump::{Writer, write_pump}`, `Unsupported`-ыг автоматаар дарааллаар буцаан оролдохыг дэмжинэ）, мөн урсгалын удирдлагын биеийг илгээх（`send::{Env, SendSlot, SendEnd, send_body}`）。
