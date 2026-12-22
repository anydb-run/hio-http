[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Англи](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Хялбарчилсан Хятад](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio клиент болон серверийн хамтардаг HTTP/1.1 байтын түвшний фреймчлэл.

Хоёр чиглэлд ижил шугамын формат задлагадэг тул аюулгүй байдлын хувьд эмзэг задлагагч цөм зөвхөн нэг хадгалагдана: талбарын мөр хуваах, урьдчилан унших цонх, chunked дамжуулалт тайлбарлах, холболт/фреймчлалын талбаруудыг нэгтгэх. RFC 9110-ийн token хүснэгт болон удирдлагын байт скан [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)-ээс авсан бөгөөд HTTP/2, HTTP/3-тай хамтардаг. Протоколын түвшин бүр зөвхөн өөрийн эхлэлийн мөр, чиглэлийн бодлого болон алдааны тохируулгыг хадгална.

## Үндсэн онцлогууд

- Хамтардаг удирдлагын байт скан машин үгээр нэгдэн найман байтыг шалгана; token хүснэгт компиляцийн үед үүснэ.
- Талбарын нэр болон утга хоёулаа унших цонх дээрх байтын муж бөгөөд талбар хуваах үед агуулгыг хуулбарлахгүй.
- Унших цонх зөвхөн хэрэглэсэн байрлалыг урагшлуулж байтыг шилжүүлэхгүй; бүтэн толгойг нэг блок дээрх тэг хуулалттай үзүүлэлт болгон шууд хуваана.
- Нэг өсгөлттэй толгойн сканер мөрийн курсор, CRLF болон хоосон мөр тодорхойлолт, талбарын тоолуур болон хоёр дээд хязгаарыг хадгална; клиент ба сервер зөвхөн эхлэлийн мөр, чиглэлийн бодлого болон алдаа бүтээлийг өгнө.
- `Connection`, `Content-Length` болон `Transfer-Encoding` талбаруудын нэгтгэлтийг энэ crate-д нэг удаа хэрэгжүүлсэн; хоёр тал зөвхөн давж буй урт болон мэдэгдэхгүй coding-ийн бодлогыг сонгоно.
- chunked тайлагч зөвхөн төлөвийн машиныг хадгална; унших цонх, дамжуулалт болон хугацааг холболт хангана.
- Нэг төрлийн алдаагаар контрабанда, протокол, талбар, хязгаар хэтрэлт, EOF, хугацаа дуусалт, дамжуулалтын бүтэлгүйтлийг ялгана; хоёр тал өөрсдийн алдаанд тохируулна.
- Зөвхөн `hio_buf`, `hio_exec`, `hio_trait`-д найдна; тодорхой дамжуулалт эсвэл үйл явдлын тойрогтой холбогдохгүй.

## Ашиглах

Нэг мөрийн талбарыг хуваах:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name ба field.val нь оролтын байтуудыг зээлдэн ашиглана.
```

Аливаа `AsyncReadRent` дамжуулалтаар толгойг уншиж, дараа нь chunked биеийг унших:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Бүтэн толгойг агуулах хүртэл унших цонхыг тасралтгүй дүүргэж, дараа нь толгойг хуваан авна.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Байтуудыг дуудлагч талд өгч, дараа нь хэрэглэнэ.
  body.consume(cnt);
}
```

## Интерфейс

- Грамматик: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Муж: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Фреймчлалын нэгтгэл: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Унших цонх: `Recv`.
- Толгойн скан: `HeadScan`, `HeadLine`.
- Бие: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Алдаа: `FrameErr`, `TXT_BARE_LF`, мөн клиент ба серверийн хамтардаг `text` тайлбарууд.
