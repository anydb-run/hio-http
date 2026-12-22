# hio_h3

HTTP/3 і QPACK, рэалізаваныя на аснове транспартнага ўзроўню [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Крэйт рэалізуе кадры, патокі кіравання і двухбаковыя патокі запытаў паводле RFC 9114, а таксама статычную табліцу і абмежаваную дынамічную табліцу QPACK паводле RFC 9204, агульную для ўсіх запытаў у межах аднаго злучэння. Кожнае злучэнне займае толькі адно злучэнне QUIC, усе патокі застаюцца на сваім ядры, а на шляху запыту няма `Arc`, блакіровак, `dyn`-аб'ектаў або запакаваных future.

## Ацэнка прадукцыйнасці

Для канцавога параўнання выкарыстоўваецца двухстэкавы сервер [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Праграма выконваецца на гэтым жа камп'ютары, усе значэнні ў тэрмінале атрыманы выніковымі вымяральнымі:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Асноўныя асаблівасці

- Рэалізаваны кадры `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` і `MAX_PUSH_ID` паводле RFC 9114.
- Першы кадр патокі кіравання абавязкова павінен быць `SETTINGS`; паўторныя ключавыя аднабаковыя патокі адхіляюцца, а новыя запыты адхіляюцца паводле нумара патокі ў `GOAWAY`.
- Кліент ніколі не абвяшчае `MAX_PUSH_ID`; пры атрыманні `PUSH_PROMISE` або пуш-патокі злучэнне закрываецца з `H3_ID_ERROR`; сервер пры атрыманні `PUSH_PROMISE` адхіляе яго з `H3_FRAME_UNEXPECTED`.
- Невядомыя тыпы кадраў, тыпы кадраў GREASE і невядомыя параметры налад бяспечна ігнаруюцца; зарэзерваваныя ў HTTP/2 нумары кадраў адхіляюцца з `H3_FRAME_UNEXPECTED`.
- Статычная табліца QPACK, цэлыя лікі з прадфіксам, агульныя праз [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) Huffman-радкі, аднабаковыя патокі кодзіроўшчыка і дэкодзіроўшчыка, устаўкі ў дынамічную табліцу, капіраванне, кальцавое выцясненне, пацвярджэнне сегментаў, адмена патоку і павелічэнне лічыльніка ўставак. Доўгія назвы і значэнні паляў без Huffman накіроўваюцца непасрэдна ў буфер кадра `HEADERS` без паполевага капіравання.
- Калі неабходная для сегмента паляў колькасць уставак яшчэ не дасягнута, чакаецца паток кодзіроўшчыка на другім баку; пасля паступлення запісу дэкадаванне выконваецца адразу, з улікам абмежавання на колькасць абвешчаных блакіраваных патокаў.
- Кодавальнік пасля пацвярджэння кожнага сегмента павялічвае лічыльнік атрыманых устаўленняў, і калі гэты лічыльнік дасягае памеру акна элементаў дынамічнай табліцы, перастае ўстаўляць у дынамічную табліцу; Required Insert Count не будзе ўспрынята другім бокам як значэнне пераўзроўнення.
- Тыпы злучэнняў сервера і кліента прадугледжваюць загалоўкі запыту, патокавае цела запыту, трейлеры, патокавы адказ і `GOAWAY`.
- Сервер асобна разбірае загалоўкі для кожнага патокі запыту, таму павольныя загалоўкі не блакуюць наступныя прынятыя патокі.
- Калі нечытанае цела запыту або адказу адкідваецца, на другі бок адпраўляецца `STOP_SENDING`, а квоты кіравання патокамі патоку і злучэння вызваляюцца.
- `read_timeout` абмяжоўвае толькі ўзаемадзеянне аднабаковага патоку і асобнае чытанне ў патоку запыту або адказу; ужо ўсталяваныя патокі кіравання і QPACK могуць доўга заставацца бяздзейнымі, таму гэта не таймаўт бяздзейнасці злучэння.
- `head_timeout` абмяжоўвае агульны час ад пачатку чытання цэлага загалоўка (уключаючы чаканне першага байта) да завяршэння дэкадавання паляў, уключаючы чаканне пры блакіраванні QPACK; павольныя або блакіраваныя загалоўкі не займаюць задачу апрацоўкі загалоўкаў працягам; чытанне body па-ранейшаму абмяжоўваецца толькі `read_timeout`.
- Пры запісе адказу, чакаючы наступны блок, адначасова адсочваецца `STOP_SENDING` з другога боку; пры адмене патоку вытворца неадкладна будзе абуджаны і выйдзе.
- Загалоўкі запыту правераюцца паводле RFC 9114: назвы загалоўкаў павінны быць у ніжнім рэгістры, значэнні паляў не павінны пачынацца або заканчвацца SP ці HTAB, псеўдазагалоўкі павінны ісці перад звычайнымі палямі, псеўдазагалоўкі не павінны паўтарацца, хоп-па-хоп паляў забаронены, а таксама праверваецца `content-length`.

## Выкарыстанне

Поўны працуючы прыклад знаходзіцца ў `examples/echo.rs`: ён запускае QUIC-канец з самападпісаным сертыфікатам, апрацоўвае адзін запыт і выводзіць адказ.

Пасля завяршэння ўзаемадзеяння QUIC сервер робіць наступнае:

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

Кліент:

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

Канфігурацыя TLS для QUIC павінна ўключаць `hio_h3::ALPN_H3` у спісе `alpn_protocols`.

## Інтарфейсы

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: параметры налад з кадра `SETTINGS` на другім баку.
- `QpackEncoder` і `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` і `static_entry`: дынамічная табліца і статычныя запісы паводле RFC.
- `HeaderField`、`RequestHead`、`ResponseHead` і `validate_field`: тыпы дэкадзіраваных загалоўкаў і сінтаксічная праверка палёў.
- `response_from_field` і `trailer_from_field`: разбіраюць сегмент загаловака адказу і сегмент trailer; кожнае поле паддаецца граматычнаму сканаванню толькі адзін раз, а `content-length` разбіраецца ў працягу таго ж сканавання.
- `Error`、`Result`、`code` і `ALPN_H3`: тыпы памылак і канстанты пратакола.
