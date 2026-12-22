# hio_h3

HTTP/3 и QPACK реализирани врз транспортниот слој [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Crate-та ги реализира рамките, контролните текови и двонасочните текови на барања од RFC 9114, како и статичката табела и ограничената динамичка табела што ја делат сите барања во рамките на истата врска според RFC 9204 QPACK. Секоја врска користи само една QUIC-врска, сите текови остануваат на своето јадро, а патеката на барањето не содржи `Arc`, брави, `dyn`-објекти ниту спакувани future-и.

## Оцена на перформансите

Крај-до-крај споредба преку двостековниот сервер [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Исполнето на локална машина; сите вредности во терминалот се реално измерени:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Клучни карактеристики

- Реализација на рамките `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` и `MAX_PUSH_ID` од RFC 9114.
- Првата рамка на контролниот тек мора да биде `SETTINGS`; се отфрлаат повторени клучни еднострански текови, а новите барања се отфрлаат според бројот на текот наведен во `GOAWAY`.
- Клиентот никогаш не го објавува `MAX_PUSH_ID`; при примена на `PUSH_PROMISE` или потиснат тек, ја затвора врската со `H3_ID_ERROR`; серверот, пак, при `PUSH_PROMISE` отфрла со `H3_FRAME_UNEXPECTED`.
- Непознатите типови на рамки, GREASE-типовите и непознатите поставки се безбедно занемаруваат; зачуваните рамковни броеви од HTTP/2 се отфрлаат со `H3_FRAME_UNEXPECTED`.
- QPACK-статичката табела, префиксните цели броеви, Huffman-стринговите што се делат преку [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), едностранските текови на енкодерот и декодерот, вметнувањето во динамичката табела, копирањето, ринг-исклучувањето, потврдувањето на сегментите, откажувањето на текови и зголемувањето на бројачот на вметнувања. Долгите имиња и вредности на полиња што не се Huffman-кодирани директно се повикуваат од баферот на рамката `HEADERS`, без поединечно копирање на секое поле.
- Кога потребниот број на вметнувања за сегментот на полиња сè уште не е достигнат, се чека енкодерскиот тек на спротивната страна; штом ставката пристигне, веднаш се декодира, при што се почитува веќе објавената горна граница на блокираните текови.
- Енкодерот напредува со бројачот на примени внесувања според потврдувањето на сегментите, и откако прозорецот за ставки во динамичката табела надвор од тој бројач ќе се потроши, повеќе не внесува ставки во динамичката табела; Required Insert Count нема да биде прочитан од спротивната страна како вредност на преоптертнување.
- Типовите врски за серверот и клиентот обезбедуваат заглавја на барањето, стримско тело на барањето, trailer, стримски одговор и `GOAWAY`.
- Серверот ги анализира заглавјата на барањето поединечно за секој тек на барање, па бавните заглавја не ги блокираат тековите прифатени подоцна.
- Кога нечитаното тело на барањето или одговорот се отфрла, на спротивната страна се испраќа `STOP_SENDING`, со што се ослободуваат квотите за контрола на текот на тековите и врската.
- `read_timeout` го ограничува само ракувањето на еднострански текови и поединечното читање на тек на барање или одговор; воспоставените контролни текови и QPACK-текови можат долго да останат неактивни, па тоа не претставува истек на неактивноста на врската.
- `head_timeout` ја ограничува вкупната должина од почетокот на читањето на целосно заглавје (вклучувајќи го и чекањето на првиот бајт) до целосното декодирање на полињата, вклучувајќи го и чекањето поради QPACK-блокирање; бавните или блокираните заглавја не ги задржуваат задачите за заглавја подолго време; читањето на body сè уште е ограничено само со `read_timeout`.
- При пишувањето на одговорот, додека се чека следниот блок, истовремено се надгледува `STOP_SENDING` од спротивната страна; кога тековот ќе биде откажан, производителот веднаш се буди и излегува.
- Заглавјата на барањето се проверуваат според RFC 9114: имињата на заглавјата мора да бидат со мали букви, вредностите на полињата не смеат да почнуваат или завршуваат со SP или HTAB, псевдо-заглавјата мора да следуваат пред обичните полиња, псевдо-заглавјата не смеат да се повторуваат, полињата „hop-by-hop" се забранети и се проверува `content-length`.

## Употреба

Целосен работен пример е даден во `examples/echo.rs`: тој покрва QUIC-крајна точка со самопотпишан сертификат, обработува едно барање и го исписува одговорот.

Серверот, по завршувањето на QUIC-ракувањето:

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

Клиентот:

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

TLS-конфигурацијата за QUIC мора да го наведе `hio_h3::ALPN_H3` во `alpn_protocols`.

## Интерфејси

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: поставките од рамката `SETTINGS` на спротивната страна.
- `QpackEncoder` и `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` и `static_entry`: динамичката табела и статичките ставки од RFC.
- `HeaderField`、`RequestHead`、`ResponseHead` и `validate_field`: типовите на декодирани заглавја и синтаксичка проверка на полињата.
- `response_from_field` и `trailer_from_field`: ги парсираат заглавјата на одговорот и trailer-сегментите; секое поле се скенира граматички само еднаш, а `content-length` се парсира во иста таа скенирање.
- `Error`、`Result`、`code` и `ALPN_H3`: типови на грешки и константи на протоколот.
