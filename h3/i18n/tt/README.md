# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) күчерү катламы нигезендә гамәлгә ашырылган HTTP/3 һәм QPACK.

crate RFC 9114 кысаларындагы кадрларны, идарә агымнарын һәм ике яклы сорав агымнарын, шулай ук RFC 9204 QPACKның статик таблицасын һәм бер үк тоташу эчендәге барлык соравлар өчен уртак булган чикләнгән динамик таблицаны гамәлгә ашыра. Һәр тоташу бер генә QUIC тоташуы били, барлык агымнар үзләре каралган төшләрдә кала, сорав юлында `Arc`, бикләүләр, `dyn` объектлары яки уратылган futureлар юк.

## Җитештерүчәнлекне бәяләү

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) ике стеклы серверы ярдәмендә очтан-очка чагыштыру үткәрелә. Тестлар җирле машинада башкарыла, терминалда күрсәтелгән бөтен саннар чын үлчәү нәтиҗәләре:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Төп үзенчәлекләр

- RFC 9114 кысаларындагы `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` һәм `MAX_PUSH_ID` кадрларын гамәлгә ашыра.
- Идарә агымының беренче кадры мотлак `SETTINGS` булырга тиеш; кабатланган мөһим берьяклы агымнар кире кагыла, ә `GOAWAY` эчендәге агым номерлары буенча яңа соравлар кире кагыла.
- Клиент беркайчан да `MAX_PUSH_ID` белдерми; `PUSH_PROMISE` кабул иткәч яки этәрелгән агым `H3_ID_ERROR` белән тоташуны яба; сервер исә `PUSH_PROMISE` кабул иткәч, аны `H3_FRAME_UNEXPECTED` белән кире кага.
- Билгесез кадр төрләре, GREASE кадр төрләре һәм билгесез көйләүләр имин рәвештә игнорлана; HTTP/2 өчен сакланган кадр номерлары `H3_FRAME_UNEXPECTED` белән кире кагыла.
- QPACKның статик таблицасы, префикс бөтен саннары, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) аша уртак кулланыла торган Huffman юллары, кодлаучы һәм декодлаучының берьяклы агымнары, динамик таблицага кертеү, күчереп алу, әйләнмә рәвештә алыштыру, сегментларны раслау, агымны юкка чыгару һәм кертелгән элементлар санын арттыру гамәлгә ашырылган. Huffman кулланмаган озын кыр исемнәре һәм кыр кыйммәтләре турыдан-туры HEADERS кадры буферына сылтамалана, алар инде кыр саен күчереп алынмый.
- Кыр сегменты өчен кирәкле кертелгән элементлар саны әле җитмәгәндә, каршы якның кодлаучы агымы көтелә; элемент килгәннән соң ул шунда ук декодлана һәм алдан игълан ителгән тоткарланган агымнар саны чикләвенә буйсына.
- Кодлаучы сегментлар расланган саен кабул ителгән инсерцияләр санын алга таба алып бара һәм бу сан динамик таблицаның элементлар тәрәзәсен тулысын тутырса, динамик таблицаның инсерцияләрен тукрата; Required Insert Count алыштырма як тарафыннан әйләнеп кайткан кыйммәт итеп укылмаячак.
- Сервер һәм клиент тоташу төрләре сорав башкаларын, агымлы сорав тәнен, трейлерларны, агымлы җавапны һәм `GOAWAY`ны тәэмин итә.
- Сервер һәр сорав агымы өчен сорав башкаларын аерым анализлый, шуңа күрә әкрен сорав башкары киләсе кабул ителгән агымнарны тоткарламый.
- Тулы укылмаган сорав тәне яки җавап тәне ташланганда, каршы якка `STOP_SENDING` җибәрелә, ә агымның һәм тоташу агымының контроль квотасы иреккә чыгарыла.
- `read_timeout` берьяклы агымның кул селтәшүенә һәм сорав яки җавап агымының бер тапкыр укуына гына чикләү куя; булдырылган идарә агымнары һәм QPACK агымнары озак вакыт тын калырга мөмкин, шуңа күрә ул тоташуның буш торып калу вакыты түгел.
- `head_timeout` тулы башканы уку башланган мизгелдән (беренче байтны көтүне дә кертеп) алып кырлар декодланганчы узган гомуми вакытка чикләү куя; моңа QPACK тоткарлануын көтү дә керә. Әкрен яки тоткарланган башкалар озак вакыт башкалар бурычында калмый; body укуы исә һаман да `read_timeout` белән генә чикләнә.
- Җавап язу вакытында киләсе блок көтелгән арада каршы якның `STOP_SENDING` сигналы да күзәтелә; агым юкка чыгарылганда, җитештерүче шунда ук уянып, эшен тәмамлый.
- Сорав башкары RFC 9114 буенча тикшерелә: башка исемнәре кечкенә хәрефләр белән булырга тиеш, кыр кыйммәтләре SP яки HTAB белән башланырга яки тәмамланырга тиеш түгел, псевдобашкалар гадәти кырлардан алда килергә тиеш, псевдобашкалар кабатланмаска тиеш, юл саен эшкәрелә торган кырлар тыела, шулай ук `content-length` тикшерелә.

## Куллану

Тулы эшләүче мисалны `examples/echo.rs` файлында күрергә мөмкин: ул үзен имзалаучы QUIC очын башлата, бер соравны эшкәртә һәм җавапны чыгара.

Сервер QUIC кул селтәшүен тәмамлагач:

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

Клиент:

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

QUICның TLS көйләнмәләре `alpn_protocols` исемлегендә `hio_h3::ALPN_H3`не үз эченә алырга тиеш.

## Интерфейслар

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: каршы якның `SETTINGS` кадрындагы көйләүләр.
- `QpackEncoder` һәм `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` һәм `static_entry`: динамик таблица һәм RFC статик элементлары.
- `HeaderField`、`RequestHead`、`ResponseHead` һәм `validate_field`: декодланган башлык төрләре һәм кыр синтаксисын тикшерү.
- `response_from_field` һәм `trailer_from_field`: җавап башкалары сегментын һәм trailer сегментларын анализлау; һәр өлкә өчен грамматик сканерлау бер тапкыр гына башкарыла, ә `content-length` шул ук сканерлау вакытында анализлана.
- `Error`、`Result`、`code` һәм `ALPN_H3`: хата төрләре һәм протокол константалары.
