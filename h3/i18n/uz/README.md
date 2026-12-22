# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) transport qatlamiga asoslangan HTTP/3 va QPACK.

crate RFC 9114 doirasidagi kadr, boshqaruv oqimi va ikki tomonlama so'rov oqimlarini, shuningdek RFC 9204 QPACK doirasidagi statik jadvalni hamda bitta ulanish ichidagi barcha so'rovlar tomonidan umumiylashtirilgan chegaralangan dinamik jadvalni amalga oshiradi. Har bir ulanish faqat bitta QUIC ulanishini egallaydi, barcha oqimlar tegishli yadroda qoladi, so'rov yo'li esa `Arc`, qulf, `dyn` obyekt yoki qadoqlangan future o'z ichiga olmaydi.

## Ishlash samaradorligi bahosi

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) ikki stekli serveri orqali uchdan uchgacha taqqoslash o'tkaziladi. Mahalliy kompyuterda ishga tushirilgan, terminaldagi barcha qiymatlar amalda o'lchangan:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Asosiy xususiyatlar

- RFC 9114 doirasidagi `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` va `MAX_PUSH_ID` kadrni amalga oshiradi.
- Boshqaruv oqimining dastlabki kadri albatta `SETTINGS` bo'lishi kerak; takroriy muhim bir tomonlama oqimlar rad etiladi va `GOAWAY` dagi oqim raqamlari asosida yangi so'rovlar rad etiladi.
- Mijoz hech qachon `MAX_PUSH_ID`ni e'lon qilmaydi; `PUSH_PROMISE` yoki itarilgan oqim qabul qilinsa, ulanish `H3_ID_ERROR` bilan yopiladi; xizmat ko'rsatuvchi esa `PUSH_PROMISE`ni olgan taqdirda ham `H3_FRAME_UNEXPECTED` bilan rad etadi.
- Noma'lum kadr turlari, GREASE kadr turlari va noma'lum sozlamalar xavfsiz ravishda e'tiborsiz qoldiriladi; HTTP/2 uchun ajratilgan kadr raqamlari `H3_FRAME_UNEXPECTED` bilan rad etiladi.
- QPACK statik jadvali, prefiks butun sonlar, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) orqali umumiy foydalaniladigan Huffman satrlari, kodlovchi va dekodlovchi bir tomonlama oqimlari, dinamik jadvalga kiritish, nusxalash, halqasimon almashtirish, bo'laklarni tasdiqlash, oqimni bekor qilish va kiritishlar sonini oshirish. Huffman bo'lmagan uzun maydon nomlari va qiymatlari bevosita HEADERS kadr buferiga havola qilinadi, maydonma-maydon nusxalanmaydi.
- Maydon bo'lagi uchun zarur kiritishlar soni hali yetarli bo'lmaganda, qarshi tomondagi kodlovchi oqimi kutiladi; element yetib kelishi bilan darhol dekodlanadi va avval e'lon qilingan to'sib qo'yilgan oqimlar chegarasi bilan cheklanadi.
- Kodirovchi segment tasdiqlari asosida qabul qilingan kiritishlar hisobini oshirib boradi va ushbu hisob dinamika jadval elementlari oynasi to'lib ketsa, dinamika jadvalga kiritishni to'xtatadi; Required Insert Count qarshi tomon tomonidan qayta aylantirilgan qiymat sifatida o'qilmaydi.
- Xizmat ko'rsatuvchi va mijoz ulanish turlari so'rov boshqalari, oqimli so'rov tanasi, trailer, oqimli javob va `GOAWAY`ni ta'minlaydi.
- Xizmat ko'rsatuvchi har bir so'rov oqimi uchun so'rov boshqalarini alohida tahlil qiladi, sekin keladigan boshqalar keyin qabul qilinadigan oqimlarni to'sib qo'ymaydi.
- To'liq o'qilmagan so'rov yoki javob tanasi tashlab yuborilganda, qarshi tomanga `STOP_SENDING` yuboriladi hamda oqim va ulanish oqim nazorati kvotasi bo'shatiladi.
- `read_timeout` faqat bir tomonlama oqim qo'l silkitishini hamda so'rov yoki javob oqimining bir martalik o'qilishini cheklaydi; shakllangan boshqaruv oqimlari va QPACK oqimlari uzoq vaqt tinch turishi mumkin, shu sababli bu ulanish befaollik vaqt cheklovi emas.
- `head_timeout` to'liq boshqa o'qila boshlangan paytdan (dastlabki bayt kutilishini ham qo'shib) maydonlar dekodlanguniga qadar o'tadigan umumiy vaqtini cheklaydi; bunga QPACK to'sib qo'yilishini kutish ham kiradi. Sekin yoki to'sib qo'yilgan boshqalar boshqa vazifasini uzoq vaqt egallab qolmaydi; body o'qish esa hamon faqat `read_timeout` bilan cheklanadi.
- Javob yozilayotganda keyingi blok kutilayotgan paytda qarshi tomonning `STOP_SENDING` xabari ham kuzatiladi; oqim bekor qilinganida ishlab chiqaruvchi darhol uyg'otiladi va ishdan chiqariladi.
- So'rov boshqalari RFC 9114 ga muvofiq tekshiriladi: boshqa nomlari kichik harflarda bo'lishi, maydon qiymatlari SP yoki HTAB bilan boshlanmasligi yoki tugamasligi, soxta boshqalar oddiy maydonlardan oldin kelishi, soxta boshqalar takrorlanmasligi, o'tishma maydonlar taqiqlanishi hamda `content-length` tekshirilishi kerak.

## Ishlatish

To'liq ishlaydigan misol `examples/echo.rs` faylida berilgan: u o'z-o'zini imzolovchi QUIC nuqtasini ishga tushiradi, bitta so'rovni qayta ishlaydi va javobni chop etadi.

Xizmat ko'rsatuvchi QUIC qo'l silkitishini tugatgandan keyin:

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

Mijoz:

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

QUICning TLS sozlamasi `alpn_protocols` ichida `hio_h3::ALPN_H3`ni o'z ichiga olishi kerak.

## Interfeyslar

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: qarshi tomonning `SETTINGS` kadridagi sozlamalar.
- `QpackEncoder` va `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` va `static_entry`: dinamik jadval va RFC statik elementlari.
- `HeaderField`, `RequestHead`, `ResponseHead` va `validate_field`: dekodlangan sarlavha turlari va maydon sintaksisini tekshirish.
- `response_from_field` va `trailer_from_field`: javob sarlavhasi segmenti va trailer segmentini tahlil qiladi, har bir maydon grammatik jihatdan faqat bir marta skanerlanadi, `content-length` ham shu bir skanerlash davomida tahlil qilinadi.
- `Error`, `Result`, `code` va `ALPN_H3`: xato turlari va protokol doimiylari.
