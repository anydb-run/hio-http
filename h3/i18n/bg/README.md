# hio_h3

HTTP/3 и QPACK, реализирани върху транспортния слой [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Модулът реализира кадрите, контролните потоци и двупосочните потоци на заявки от RFC 9114, както и статичната таблица и ограничената динамична таблица от RFC 9204 QPACK, споделена от всички заявки в една и съща връзка. Всяка връзка използва само една QUIC връзка, всички потоци остават на съответното ядро, а по пътя на заявката няма `Arc`, блокировки, `dyn` обекти или опаковани future.

## Оценка на производителността

Крайното до крайното сравнение се извършва чрез двустековия сървър [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Извършено локално; всички стойности в терминала са измерени експериментално:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Основни характеристики

- Реализирани са кадрите `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` и `MAX_PUSH_ID` от RFC 9114.
- Първият кадър на контролния поток трябва да бъде `SETTINGS`; повтарящите се ключови едностранни потоци се отхвърлят, а новите заявки се отхвърлят според номера на потока в `GOAWAY`.
- Клиентът никога не декларира `MAX_PUSH_ID`; при получаване на `PUSH_PROMISE` или поток за изтласкване връзката се затваря с `H3_ID_ERROR`; сървърът отхвърля `PUSH_PROMISE` с `H3_FRAME_UNEXPECTED`.
- Неизвестните типове кадри, типове кадри GREASE и неизвестните настройки се игнорират безопасно; запазените за HTTP/2 номера на кадри се отхвърлят с `H3_FRAME_UNEXPECTED`.
- Статична таблица на QPACK, префиксни цели числа, споделени чрез [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) Huffman-стрингове, едностранни потоци за кодиратор и декодирател, вмъкване в динамичната таблица, копиране, кръгово изтласкване, потвърждаване на сегменти, отмяна на потоци и увеличаване на броя на вмъкванията. Дългите имена и стойности на полета, които не са в Huffman, се препращат директно към буфера на кадъра HEADERS, без поотделно копиране.
- Когато броят на необходимите вмъквания за сегмента на полето още не е достигнат, се чака потокът на кодиратора от отсрещната страна; при получаване на записа той се декодира незабавно, като се подчинява на заявения лимит за блокирани потоци.
- Кодиращият модул придвижва броя на получените вмъквания при потвърждение на всеки сегмент и, след като сумата от този брой и прозореца за записи в динамичната таблица се изчерпа, повече не вмъква записи в динамичната таблица; Required Insert Count няма да бъде интерпретиран от събеседника като стойност след превръщане.
- Типовете връзки за сървър и клиент предоставят заглавки на заявки, потокови тела на заявки, трейлъри, потокови отговори и `GOAWAY`.
- Сървърът разпарсира заглавките на всяка заявка поотделно, така че бавните заглавки не блокират следващите приети потоци.
- При изхвърляне на непрочетено тяло на заявка или отговор се изпраща `STOP_SENDING` към отсрещната страна, за да се освободи потокът и лимитът за контрол на потока на връзката.
- `read_timeout` ограничава само ръкостискането на едностранните потоци и отделното четене на поток на заявка или отговор; установените контролни и QPACK потоци могат да остават бездействие продължително време, поради което това не е таймаут за бездействие на връзката.
- `head_timeout` ограничава общото време от началото на четенето на цяла заглавка (включително чакането на първия байт) до завършването на декодирането на полетата, включително чакането при блокиране на QPACK; бавните или блокирани заглавки не задържат продължително задачата за заглавки; четенето на тялото продължава да се ограничава само от `read_timeout`.
- При писане на отговор, докато се чака следващият блок, едновременно се следи `STOP_SENDING` от отсрещната страна; при отмяна на потока производителят незабавно се събужда и излиза.
- Заглавките на заявките се валидират съгласно RFC 9114: имената на заглавките трябва да са с малки букви, стойностите на полетата не трябва да започват или завършват със SP или HTAB, псевдозаглавките трябва да предхождат обичайните полета, псевдозаглавките не трябва да се повтарят, полетата „hop-by-hop" са забранени и се проверява `content-length`.

## Използване

Пълен работещ пример е наличен в `examples/echo.rs`: той стартира QUIC крайна точка със самоподписан сертификат, обработва една заявка и отпечатва отговора.

След завършване на QUIC ръкостискането сървърът:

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

Клиентът:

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

TLS конфигурацията на QUIC трябва да включва `hio_h3::ALPN_H3` в `alpn_protocols`.

## Интерфейси

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Настройките от кадъра `SETTINGS` на отсрещната страна.
- `QpackEncoder` и `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` и `static_entry`: Динамичната таблица и статичните записи от RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` и `validate_field`: типове за декодираните заглавия и проверка на синтаксиса на полетата.
- `response_from_field` и `trailer_from_field`: разчитат сегмента с заглавки на отговора и сегмента с trailer; всяко поле се сканира граматически само веднъж, а `content-length` се разчита при едно и също сканиране.
- `Error`, `Result`, `code` и `ALPN_H3`: типове грешки и константи на протокола.
