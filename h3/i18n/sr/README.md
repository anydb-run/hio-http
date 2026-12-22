# hio_h3

Имплементација HTTP/3 и QPACK заснована на транспортном слоју [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Crate реализује фрејмове, контролу тока и двосмерне захтевне токове из RFC 9114, као и статичку таблу и ограничену динамичку табљу QPACK из RFC 9204 коју деле сви захтеви у оквиру исте везе. Свака веза користи само једну QUIC везу, сви токови остају на свом језгру, а у путањи захтева нема `Arc`, закључавања, `dyn` објеката нити пакованих фјутура.

## Бенчмаркови

Енд-ту-енд поређење кроз двоструки сервер [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Извршено на локалном машини; све вредности у терминалу су мерење:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Кључне карактеристике

- Реализује `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` и `MAX_PUSH_ID` фрејмове из RFC 9114.
- Први фрејм контролног тока мора бити `SETTINGS`; дупликати кључних једносмерних токова одбијају се, а нови захтеви одбијају се према броју тока из `GOAWAY`.
- Клијент никада не проглашава `MAX_PUSH_ID`; при примању `PUSH_PROMISE` или гурнатог тока веза се затвара са `H3_ID_ERROR`; сервер који прима `PUSH_PROMISE` одбија га са `H3_FRAME_UNEXPECTED`.
- Непознати типови фрејмова, GREASE типови фрејмова и непознате поставке безбедно се игноришу; бројеви фрејмова резервисани за HTTP/2 одбијају се са `H3_FRAME_UNEXPECTED`.
- Статичка табла QPACK, префиксни цели бројеви, Хименове ниске заједно коришћене преко [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), једносмерни токови енкодера и декодера, уметање у динамичку таблу, дуплирање, циркуларно исцелување, потврда сегмента, отказивање тока и инкремент бројача уметања. Дугачка имена поља и вредности поља без Хименког кодирања директно се реферирају на буфер `HEADERS` фрејма, без копирања по пољу.
- Ако бројач уметања потребан за сегмент поља још није стигао, чека се ток енкодера друге стране; чим унос стигне, одмах се декодује, уз ограничење проглашеном горњом граном блокираних токова.
- Енкодер напредуја број примљених уметања уз потврду сегмента, а када се том броју дода прозор уноса динамичке табеле и потроши, више не умета у динамичку табелу; Required Insert Count се на другој страни неће прочитати као вредност прескачења.
- Врсте везе за сервер и клијент обезбеђују заглавља захтева, стриминг тела захтева, `trailer`, стриминг одговора и `GOAWAY`.
- Сервер парсира заглавља сваког захтевног тока засебно; споро заглавље не блокира касније прихваћене токове.
- Када се непрочитано тело захтева или одговара баци, пошаље се `STOP_SENDING` другој страни, ослобађајући ток и квоту контроле тока везе.
- `read_timeout` ограничава само рукопокретање једносмерних токова и једно читање тока захтева или одговора; успостављени контролни и QPACK токови могу дуго бити тиши, па то није тајмаут неактивности везе.
- `head_timeout` ограничава укупно трајање читања комплетног заглавља (укључујући чекање првог бајта) до завршетка декодовања поља, укључујући QPACK блокирање; спора или блокирана заглавља не заузимају задатак заглавља дуго; читање тела и даље је ограничено само `read_timeout`.
- Писање одговора у исто вријеме прати `STOP_SENDING` друге стране док чека наредни блок; када се ток отказе, продуцент се одмах пробуди и изађе.
- Заглавља захтева се валидирају према RFC 9114: имена поља морају бити малим словима, вредности поља не смеју почети ни завршавати са SP или HTAB, псевдо поља морају бити пре обичних поља, псевдо поља не смеју бити дуплирана, пролазна поља су забрањена, и проверава се `content-length`.

## Коришћење

Комплетан пример који се покреће види у `examples/echo.rs`: пушта самоподписани QUIC endpoint, обрађује један захтев и исписује одговор.

Сервер након завршетка QUIC рукопокретања:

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

Клијент:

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

TLS конфигурација QUIC мора наводити `hio_h3::ALPN_H3` у `alpn_protocols`.

## Интерфејс

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: поставке из `SETTINGS` фрејма друге стране.
- `QpackEncoder` и `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` и `static_entry`: динамичка табла и RFC статички уноси.
- `HeaderField`, `RequestHead`, `ResponseHead` и `validate_field`: типови заглавља након декодирања и провера синтаксе поља.
- `response_from_field` и `trailer_from_field`: парсирају сегмент заглавља одговора и сегмент `trailer`; свако поље се синтаксички скенира само једном, а `content-length` се парсира у истом пролазу скенирања.
- `Error`, `Result`, `code` и `ALPN_H3`: типови грешака и константе протокола.
