# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) дамжуулалтын давхарга дээр хэрэгжүүлсэн HTTP/3 болон QPACK.

crate нь RFC 9114-ийн фреймүүд, удирдлагын урсгал болон хоёр талт хүсэлтийн урсгалуудыг, мөн RFC 9204 QPACK-ийн статик хүснэгт болон нэг холбоос доторх бүх хүсэлт хамтран ашигладаг хязгаарлагдмал динамик хүснэгтийг хэрэгжүүлнэ. Холбоос бүр зөвхөн нэг QUIC холбоос эзэлж, бүх урсгал өөрийн цөмд үлдэнэ; хүсэлтийн замаар `Arc`, түгжээ, `dyn` объект эсвэл багцалсан

## Гүйцэтгэлийн үнэлгээ

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) ын двойной стек серверээр энд-ту-энд харьцуулалт хийнэ. Өөрийн төхөөрөмж дээр ажиллуулсан бөгөөд терминалд үзүүлсэн бүх тоо нь бодитоор хэмжсэн:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Гол онцлогууд

- RFC 9114-ийн `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` болон `MAX_PUSH_ID` фреймүүдийг хэрэгжүүлнэ.
- Хяналтын урсгалын эхний фрейм заавал `SETTINGS` байх ёстой. Давхардсан гол нэг чиглэлтэй урсгалыг татан буулгаж, `GOAWAY`-д заасан урсгалын дугаарын дагуу шинэ хүсэлтийг татан буулгана.
- Үйлчлүүлэгч `MAX_PUSH_ID`-ийг хэзээ ч зарлахгүй. `PUSH_PROMISE` хүлээн авсан эсвэл түлхэлтийн урсгал ирсэн тохиолдолд холболтыг `H3_ID_ERROR`-оор хаана; сервер `PUSH_PROMISE` хүлээн авсан ч `H3_FRAME_UNEXPECTED`-оор татан буулгана.
- Мэдэгдэхгүй фреймийн төрөл, GREASE фреймийн төрөл болон мэдэгдэхгүй тохиргоог аюулгүйгээр үл тоомсорлоно; HTTP/2-т хадгалагдсан фреймийн дугаарыг `H3_FRAME_UNEXPECTED`-оор татан буулгана.
- QPACK статик хүснэгт, урьдчилсан бүхэл тоо, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)-аар хамтран ашигладаг Huffman мөр, кодлогч болон код тайлагчийн нэг чиглэлтэй урсгал, динамик хүснэгтэд оруулах, хуулах, цагирагаар солих, сегментийн баталгаажуулалт, урсгалыг цуцлах болон оруулалтын тоог нэмэгдүүлэх үйлдлүүд. Huffman ашигладаггүй урт талбарын нэр болон утгыг HEADERS фреймийн буферт шууд лавлаж, талбар тус бүрээр хуулахгүй.
- Талбарын сегментэд шаардлагатай оруулалтын тоо хараахан хүрээгүй бол холбогчийн кодлогчийн урсгалыг хүлээнэ. Элемент ирэхээр даруй тайлан, урьдчилан зарлагдсан хаалттай урсгалын дээд хязгаарын дагуу хязгаарлана.
- Энкодер нь сегмент бүрийн баталгаажуулалтаар хүлээн авсан оруулгын тоог ахиулж, уг тоо динамик хүснэгтийн зүйлсийн цонхыг дүүргэсний дараа динамик хүснэгтэд цаашид оруулахгүй болгоно; Required Insert Count-ыг холбогч тал дахин эргэлтийн утга гэж уншихгүй.
- Сервер болон үйлчлүүлэгчийн холболтын төрлүүд хүсэлтийн толгой, урсгалын хүсэлтийн биет, трейлер, урсгалын хариу болон `GOAWAY`-г дэмжинэ.
- Сервер хүсэлт бүрийн урсгалын толгойг тус тусад нь задлан шинжилдэг тул удаан толгой нь дараа нь хүлээн авсан урсгалыг хааж чадахгүй。
- Бүрэн уншиж дуусаагүй хүсэлтийн биет эсвэл хариуны биет хаягдах үед холбогч талд `STOP_SENDING` илгээж, урсгал болон холболтын урсгалын хяналтын хэмжээг суллана.
- `read_timeout` нь зөвхөн нэг чиглэлтэй урсгалын гарын үсэг зурах болон хүсэлт эсвэл хариуны урсгалын нэг удаагийн уншилтыг хязгаарлана; аль хэдийн байгуулагдсан хяналтын урсгал болон QPACK урсгал удаан хугацаагаар идэвхгүй байж болох тул энэ нь холболтын идэвхгүй байх хугацааны дуусгал биш.
- `head_timeout` нь нэг бүрэн толгойг уншиж эхлэхээс (эхний битийг хүлээх хугацааг оруулан) талбаруудыг тайлан дуусталх нийт хугацааг хязгаарлана; QPACK-ийн хаалттай хүлээлтийг багтана. Удаан эсвэл хаалттай болсон толгой толгойн даалгаврыг удаан эзлэхгүй; body уншилт зөвхөн `read_timeout`-оор хязгаарлагдана.
- Хариу бичих үед дараагийн хэсгийг хүлээх явцад холбогчийн `STOP_SENDING`-ийг мөн ажиглана; урсгалыг цуцалсан тохиолдолд үйлдвэрлэгчийг даруй сэргээж гарч ирэхийг шаардана.
- Хүсэлтийн толгойг RFC 9114-ийн дагуу шалгана: толгойн нэр жижиг үсгээр байх, талбарын утга SP эсвэл HTAB-аар эхлэх эсвэл дуусах болохгүй, псевдо-толгойнууд ердийн талбаруудаас өмнө байх, псевдо-толгой давтагдах болохгүй, hop-by-hop талбарыг хориглох, мөн `content-length`-ийг шалгана.

## Ашиглалт

Бүрэн ажиллах жишээг `examples/echo.rs`-д харна: энэ нь өөрийн гарын үсэгтэй QUIC төгсгөлийг ажиллуулж, нэг хүсэлтийг боловсруулан хариуг хэвлэнэ.

Сервер QUIC-ийн гарын үсэг зургийг дуусгасны дараа:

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

Үйлчлүүлэгч:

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

QUIC-ийн TLS тохиргоонд `alpn_protocols`-д `hio_h3::ALPN_H3`-ийг заавал оруулна.

## Интерфейс

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: холбогчийн `SETTINGS` фрейм дэх тохиргоо.
- `QpackEncoder` болон `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` болон `static_entry`: динамик хүснэгт болон RFC-ийн статик элементүүд.
- `HeaderField`, `RequestHead`, `ResponseHead` болон `validate_field`: Декодлогдсон толгойн төрөл болон талын синтаксийн шалгалт.
- `response_from_field` болон `trailer_from_field`: Хариуны толгойн сегмент болон trailer сегментийг задлан шинжилж, талбар бүрийг зөвхөн нэг удаа грамматик шинжилгээнд оруулна; `content-length`-ыг мөн ижил нэг шинжилгээний явцад задлан шинжилнэ.
- `Error`, `Result`, `code` болон `ALPN_H3`: Алдааны төрөл болон протоколын тогтмол.
