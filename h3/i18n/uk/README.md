# hio_h3

HTTP/3 і QPACK, реалізовані на транспортному рівні [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Цей crate реалізує кадри, контрольні потоки та двосторонні потоки запитів з RFC 9114, а також статичну таблицю й обмежену динамічну таблицю QPACK з RFC 9204, спільну для всіх запитів у межах одного з’єднання. Кожне з’єднання використовує лише одне з’єднання QUIC; усі потоки залишаються на відповідному ядрі, а на шляху обробки запиту немає `Arc`, блокувань, об’єктів `dyn` чи упакованих future.

## Оцінювання продуктивності

Порівняння end-to-end виконується за допомогою двостеблевого сервера [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Усі наведені в терміналі значення отримано під час запуску на локальному комп’ютері й є фактично виміряними:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Основні особливості

- Реалізовано кадри `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` і `MAX_PUSH_ID` з RFC 9114.
- Першим кадром контрольного потоку обов’язково має бути `SETTINGS`; повторювані ключові однонаправлені потоки відхиляються, а нові запити відхиляються згідно з номером потоку в `GOAWAY`.
- Клієнт ніколи не оголошує `MAX_PUSH_ID`; отримавши `PUSH_PROMISE` або потік підштовхування, він закриває з’єднання з кодом `H3_ID_ERROR`; сервер, отримавши `PUSH_PROMISE`, також відхиляє його з кодом `H3_FRAME_UNEXPECTED`.
- Невідомі типи кадрів, типи кадрів GREASE та невідомі параметри безпечно ігноруються; зарезервовані в HTTP/2 номери кадрів відхиляються з кодом `H3_FRAME_UNEXPECTED`.
- Статична таблиця QPACK, префіксні цілі, спільні через [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) Huffman-рядка, однонаправлені потоки кодувальника та декодувальника, вставлення в динамічну таблицю, копіювання, кільцеве витіснення, підтвердження сегментів, скасування потоку та інкремент лічильника вставлення. Довгі імена полів і значення, що не кодуються Huffman, безпосередньо посилаються на буфер кадру HEADERS без подальшого поелементного копіювання.
- Якщо необхідна кількість вставлень для сегментів полів ще не досягнута, виконується очікування на потік кодувальника на протилежному кінці; після надходження записів вони негайно декодуються з дотриманням уже заявленої межі заблокованих потоків.
- Кодер просуває лічильник отриманих вставок за підтвердженнями сегментів, і після вичерпання вікна записів динамічної таблиці для цього лічильника більше не вставляє записи до динамічної таблиці; значення Required Insert Count не буде сприйняте іншою стороною як значення після переповнення.
- Типи з’єднань сервера та клієнта забезпечують заголовки запиту, потокове тіло запиту, трейлери, потокову відповідь і `GOAWAY`.
- Сервер окремо розбирає заголовки для кожного потоку запиту, тому повільні заголовки не блокують прийняття наступних потоків.
- Якщо непрочитане тіло запиту чи відповіді відкидається, протилежному кінці надсилається `STOP_SENDING`, а квоти потоку та з’єднання звільняються.
- `read_timeout` обмежує лише узгодження однонаправленого потоку та одне читання в потоці запиту чи відповіді; уже встановлені контрольні потоки та потоки QPACK можуть тривалий час залишатися неактивними, тому це не таймаут бездіяльності з’єднання.
- `head_timeout` обмежує загальний час від початку читання повного заголовка (включно з очікуванням першого байта) до завершення декодування полів, зокрема очікування через блокування QPACK; повільні або заблоковані заголовки не утримують завдання обробки заголовків протягом тривалого часу; читання тіла і далі обмежується лише `read_timeout`.
- Під час очікування наступного блоку запису відповіді водночас відстежується `STOP_SENDING` від протилежного кінця; після скасування потоку виробник негайно пробуджується й завершує роботу.
- Заголовки запиту перевіряються відповідно до RFC 9114: імена заголовків мають бути нижнього регістру, значення полів не можуть починатися чи закінчуватися SP або HTAB, псевдо-заголовки мають стояти перед звичайними полями, псевдо-заголовки не можуть повторюватися, hop-by-hop поля заборонені, а також перевіряється `content-length`.

## Використання

Повний готовий до запуску приклад див. у `examples/echo.rs`: він запускає кінцеву точку QUIC із самопідписаним сертифікатом, обробляє один запит і виводить відповідь.

Сервер після завершення узгодження QUIC:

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

Клієнт:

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

Конфігурація TLS для QUIC обов’язково має містити `hio_h3::ALPN_H3` у `alpn_protocols`.

## Інтерфейси

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: параметри з кадру `SETTINGS` на протилежному кінці.
- `QpackEncoder` і `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` і `static_entry`: динамічна таблиця та статичні записи з RFC.
- `HeaderField`、`RequestHead`、`ResponseHead` та `validate_field`: типи заголовків після декодування та перевірка синтаксису полів.
- `response_from_field` та `trailer_from_field`: розбирають заголовки відповіді та сегменти trailer; кожне поле проходять граматичним скануванням лише раз, а `content-length` розбирається під час того самого сканування.
- `Error`、`Result`、`code` та `ALPN_H3`: типи помилок і константи протоколу.
