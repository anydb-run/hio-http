# hio_h3

HTTP/3 ва QPACK, ки дар асоси қабати интиқоли [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) амалӣ шудаанд.

Crate рамкаҳо, ҷараёнҳои идоракунӣ ва ҷараёнҳои дуҷонибаи дархостро мувофиқи RFC 9114, инчунин ҷадвали статикӣ ва ҷадвали динамикии дорои ҳадди муайян, ки дар як пайвастагӣ барои ҳамаи дархостҳо муштарак аст, мувофиқи RFC 9204 QPACK амалӣ мекунад. Ҳар як пайвастагӣ танҳо як пайвастагии QUIC-ро ишғол мекунад, ҳамаи ҷараёнҳо дар ядрои мансуби худ мемонанд ва дар роҳи дархост ҳеҷ гуна `Arc`, қулф, объекти `dyn` ё future-и басташуда вуҷуд надорад.

## Баҳогузории самаранокӣ

Муқоисаи саросарӣ тавассути сервери дуқабатаи [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) анҷом дода мешавад. Санҷишҳо дар компютери маҳаллӣ гузаронида шудаанд ва ҳамаи қиматҳо дар терминал натиҷаҳои воқеии ченшуда мебошанд:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Хусусиятҳои асосӣ

- Рамкаҳои `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` ва `MAX_PUSH_ID`-и RFC 9114 амалӣ шудаанд.
- Рамкаи аввали ҷараёни идоракунӣ ҳатман бояд `SETTINGS` бошад; ҷараёнҳои якҷонибаи муҳимӣ такроршуда рад карда мешаванд ва дархостҳои нав мувофиқи рақами ҷараён дар `GOAWAY` рад карда мешаванд.
- Муштарӣ ҳеҷ гоҳ `MAX_PUSH_ID`-ро эълон намекунад; ҳангоми гирифтани `PUSH_PROMISE` ё ҷараёни пешниҳодшуда пайвастагиро бо `H3_ID_ERROR` мебандад; сервер бошад, ҳангоми гирифтани `PUSH_PROMISE` онро бо `H3_FRAME_UNEXPECTED` рад мекунад.
- Навъҳои номаълуми рамка, навъҳои GREASE ва моддаҳои номаълуми танзим бехатарона сарфи назар карда мешаванд; рақамҳои рамкаҳои захирашудаи HTTP/2 бо `H3_FRAME_UNEXPECTED` рад карда мешаванд.
- Ҷадвали статикии QPACK, ададҳои пешванддор, сатрҳои Huffman-и тавассути [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) муштарак, ҷараёнҳои якҷонибаи рамкунандаву декодер, воридкунии ҷадвали динамикӣ, нусхабардорӣ, ҷойивазкунии даврӣ, тасдиқи сегментҳо, бекоркунии ҷараён ва афзоиши шумораи воридшавӣ амалӣ шудаанд. Номҳо ва қиматҳои майдонҳои тӯлонии ғайри-Huffman мустақиман ба буфери рамкаи HEADERS ишора мекунанд ва дигар майдон ба майдон нусхабардорӣ намешаванд.
- Ҳангоме ки шумораи зарурии воридшавӣ барои сегменти майдон ҳанӯз пурнашудааст, интизори ҷараёни рамкунандаи тарафи муқобил мешавад; баъди расидани сабтҳо фавран декод карда мешаванд ва ба ҳадди болоии ҷараёнҳои боздоштаи эълоншуда тобеъ мебошанд.
- Энкодер бо тасдиқи ҳар як сегмент шумораи қабулшудаи воридшударо пеш мебарад ва пас аз он ки ин шумора бо тирезаи сабтҳои ҷадвали динамикӣ истродида шуда бошад, дигар ба ҷадвали динамикӣ сабт ворид намекунад; қимати Required Insert Count аз ҷониби тарафи муқобил ҳамчун қимати бозгаштӣ хонда намешавад.
- Навъҳои пайвастагии сервер ва муштарӣ сарлавҳаҳои дархост, бадани дархости ҷараёнӣ, trailer, ҷавоби ҷараёнӣ ва `GOAWAY`-ро таъмин мекунанд.
- Сервер сарлавҳаҳои дархостро барои ҳар як ҷараёни дархост алоҳида таҳлил мекунад ва сарлавҳаҳои суст ҷараёнҳои баъдтар қабулшударо боздошта намекунанд.
- Ҳангоми партофтани бадани дархост ё ҷавобе, ки пурра хонда нашудааст, ба тарафи муқобил `STOP_SENDING` фиристода шуда, ҳадди идоракунӣи ҷараён ва пайвастагӣ озод карда мешавад.
- `read_timeout` танҳо ба мувофиқаи ҷараёни якҷониба ва хондани якбораи ҷараёни дархост ё ҷавоб маҳдудият мегузорад; ҷараёнҳои идоракунӣ ва QPACK-и ташкилёфта метавонанд муддати тӯлонӣ бефаъол бошанд, аз ин рӯ он муҳлати холӣ мондани пайвастагӣ нест.
- `head_timeout` муддати умумиро аз оғози хондани сарлавҳаи пурра (бо шумули интизори байти аввал) то анҷоми декод кардани майдонҳо маҳдуд мекунад; ин муҳлат интизории боздоштаи QPACK-ро низ дар бар мегирад. Сарлавҳаҳои суст ё боздошта корҳои сарлавҳаро муддати тӯлонӣ ишғол намекунанд; хондани body ҳамоно танҳо ба `read_timeout` тобеъ аст.
- Ҳангоми навиштани ҷавоб ва интизори қисми нав ҳамзамон `STOP_SENDING`-и тарафи муқобил назорат карда мешавад; ҳангоми бекор шудани ҷараён истеҳсолкунанда фавран бедор карда шуда, баромад мекунад.
- Сарлавҳаҳои дархост мувофиқи RFC 9114 санҷида мешаванд: номҳои сарлавҳа бояд хурд бошанд, қиматҳои майдонҳо набояд бо SP ё HTAB оғоз ё анҷом ёбанд, сарлавҳаҳои қалбакӣ бояд пеш аз майдонҳои одӣ оянд, такроршавии онҳо манъ аст, майдонҳои якқадамӣ иҷозат дода намешаванд ва `content-length` низ санҷида мешавад.

## Истифода

Мисоли пурраи иҷрошаванда дар `examples/echo.rs` ҷойгир аст: он нуқтаи анҷоми QUIC-и худимзошударо оғоз карда, як дархостро коркард мекунад ва ҷавобро чоп менамояд.

Пас аз анҷоми мувофиқаи QUIC, сервер:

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

Муштарӣ:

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

Танзими TLS-и QUIC ҳатман бояд `hio_h3::ALPN_H3`-ро дар `alpn_protocols` дошта бошад.

## Интерфейсҳо

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Танзимоти дохили рамкаи `SETTINGS`-и тарафи муқобил.
- `QpackEncoder` ва `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` ва `static_entry`: ҷадвали динамикӣ ва сабтҳои статикии RFC.
- `HeaderField`、`RequestHead`、`ResponseHead` ва `validate_field`: навъҳои сарлавҳаи декодшуда ва санҷиши синтаксисии майдонҳо.
- `response_from_field` ва `trailer_from_field`: сегментҳои сарлавҳаи ҷавоб ва сегментҳои trailer-ро таҳлил мекунанд; ҳар як майдон танҳо як бор аз ҷиҳати грамматика скан карда мешавад ва `content-length` дар ҳамон як скан таҳлил мегардад.
- `Error`、`Result`、`code` ва `ALPN_H3`: навъҳои хато ва доимии протокол.
