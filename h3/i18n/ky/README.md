# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) транспорттук катмарынын негизинде ишке ашырылган HTTP/3 жана QPACK.

crate RFC 9114 стандартындагы кадрларды, башкаруу агымдарын жана эки тараптуу сурам агымдарын, ошондой эле RFC 9204 QPACK стандартындагы туруктуу таблицаны жана бир эле байланыштагы бардык сурамдар үчүн жалпыланган чектелген динамикалык таблицаны ишке ашырат. Ар бир байланыш бир гана QUIC байланышын ээлейт, бардык агымдар өзүнө таандык өзөктө калат, ал эми сурамдын жолунда `Arc`, кулпу, `dyn` объекти же кутуга салынган future болбойт.

## Өндүрүмдүүлүктү баалоо

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) эки стектүү сервери аркылуу учтан-учка салыштыруу жүргүзүлдү. Сыноо жергиликтүү машинада жүргүзүлдү, терминалда көрсөтүлгөн маанилердин баары иш жүзүндө өлчөнгөн:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Негизги өзгөчөлүктөр

- RFC 9114 стандартындагы `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` жана `MAX_PUSH_ID` кадрларын ишке ашырат.
- Башкаруу агымынын биринчи кадри сөзсүз `SETTINGS` болушу керек; кайталанган маанилүү бир багыттуу агымдар четке кагылат жана `GOAWAY` кадарындагы агым номери боюнча жаңы сурамдар четке кагылат.
- Клиент эч качан `MAX_PUSH_ID` жарыялабайт; `PUSH_PROMISE` кадарын алганда же пуш-агым келгенде байланышты `H3_ID_ERROR` менен жаптырат; сервер `PUSH_PROMISE` кадарын алганда аны `H3_FRAME_UNEXPECTED` менен четке кагат.
- Белгисиз кадр түрлөрү, GREASE кадр түрлөрү жана белгисиз жөндөөлөр коопсуз түрдө эске алынбайт; HTTP/2 үчүн корголгон кадр номерлери `H3_FRAME_UNEXPECTED` менен четке кагылат.
- QPACK туруктуу таблицасы, префикс бүтүн сандары, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) аркылуу жалпыланган Huffman саптары, коддогуч жана чечүүчүнүн бир багыттуу агымдары, динамикалык таблицага киргизүү, көчүрүү, айлампадан четтетүү, сегменттерди ырастоо, агымды жок кылуу жана киргизүү санын көбөйтүү ишке ашырылган. Huffman эмес узун талаа аттары жана маанилери HEADERS кадарынын буферине түздөн-түз шилтеме кылынат, талаа сайын көчүрүү талап кылынбайт.
- Талаа сегменти үчүн талап кылынган киргизүү саны али жетишсиз болсо, каршы тараптагы коддогуч агым күтүлөт; элемент келери менен дароо чечилет жана жарыяланган тосулган агымдардын жогорку чегине ылайык чектелет.
- Коддогуч бөлүм ырасталган сайын кабыл алынган киргизүүлөрдүн санын алдыга жылдырып барат жана бул сан менен динамикалык таблицанын жазуулар терезеси түгөнгөндөн кийин динамикалык таблицага мындан ары киргизүү жасабайт, Required Insert Count карама-каршы тарап тарабынан айланып кеткен маани катары окулбайт.
- Сервердик жана клиенттик байланыш түрлөрү сурам баштыгын, агымдуу сурам денесин, трейлерди, агымдуу жоопту жана `GOAWAY`ди камсыздайт.
- Сервер ар бир сурам агымы үчүн сурам баштыгын өзүнчө талдайт, ошондуктан жай келген баштык кийин кабыл алынган агымдарды тосуп калбайт.
- Окулуп бүтө элек сурам же жооп денеси ыргытылганда, каршы тарапка `STOP_SENDING` жөнөтүлүп, агымдын жана байланыштын агымдык башкаруу квотасы бошотулат.
- `read_timeout` бир гана багыттуу агымдын кол алышуусун жана сурам же жооп агымынын бир жолку окулушун чектейт; түзүлгөн башкаруу агымдары жана QPACK агымдары узак убакыт бою тынч турса болот, ошондуктан бул байланыштын бош турган убактысынын чектери эмес.
- `head_timeout` толук баштыкты окуу башталган учурдан (биринчи байтты күтүүнү кошкондо) алып, талаалар толук чечилген учурга чейинки жалпы убакытты чектейт; ага QPACK тосулуусун күтүү да кирет. Жай же тосулган баштык баштык тапшырмасын узак убакыт ээлеп турбайт; денени окуу болсо дагы эле `read_timeout` менен гана чектелет.
- Жооп жазылып жатканда, кийинки блок күтүлүп жаткан маалда каршы тараптын `STOP_SENDING` кадары да угулат; агым жок кылынса, өндүрүүчү дароо ойготулуп, чыгып кетет.
- Сурам баштыгы RFC 9114 боюнча текшерилет: баштык аттары майда тамгалар менен жазылышы, талаа маанилери SP же HTAB менен башталып же аяктабашы, псевдобаштыктар кадимки талаалардан мурун келиши, псевдобаштыктар кайталанбашы, hop-by-hop талаалары тыюу салынышы жана `content-length` текшерилиши керек.

## Колдонуу

Толук иштеген мисалды `examples/echo.rs` файлынан көрүүгө болот: ал өзүн-өзү кол тамгалы QUIC чекитин иштетип, бир сурамды иштетип, жоопту чыгарат.

Сервер QUIC кол алышуусу аяктагандан кийин:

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

QUIC үчүн TLS конфигурациясы `alpn_protocols` ичинде `hio_h3::ALPN_H3`ти камтышы керек.

## Интерфейстер

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: каршы тараптын `SETTINGS` кадарындагы жөндөөлөр.
- `QpackEncoder` жана `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` жана `static_entry`: динамикалык таблица жана RFC туруктуу элементтери.
- `HeaderField`, `RequestHead`, `ResponseHead` жана `validate_field`: декоддолгон баш бөлүктөрдүн типтери жана талаалардын синтаксисин текшерүү.
- `response_from_field` жана `trailer_from_field`: жооптун тақырып бөлүгү менен trailer бөлүгүн талдоо, ар бир талаа грамматикалык жактан бир гана жолу сканерленет, `content-length` ошол эле сканерлөөдө талданат.
- `Error`, `Result`, `code` жана `ALPN_H3`: ката типтери жана протокол константалары.
