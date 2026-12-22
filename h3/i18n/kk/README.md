# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) тасымалдау қабаты негізінде жүзеге асырылған HTTP/3 және QPACK.

crate RFC 9114 стандартындағы кадрларды, басқару ағындарын және екіжақты сұрау ағындарын, сондай-ақ RFC 9204 QPACK стандартындағы статикалық кестені және бір байланыстағы барлық сұрауларға ортақ шектелген динамикалық кестені жүзеге асырады. Әр байланыс тек бір QUIC байланысын алады, барлық ағындар өз ядросында қалады, сұрау жолында `Arc`, құлып, `dyn` нысаны немесе қорапталған future жоқ.

## Өнімділікті бағалау

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) қос-стекті сервері арқылы ұштан-ұшқа салыстыру жүргізіледі. Жергілікті машинада іске қосылғанда, терминалдағы барлық сан-құндылықтар нақты өлшемдер:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Негізгі ерекшеліктер

- RFC 9114 стандартындағы `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` және `MAX_PUSH_ID` кадрларын жүзеге асырады.
- Басқару ағынының алғашқы кадры міндетті түрде `SETTINGS` болуы керек; қайталанатын маңызды біржақты ағындар қабылданбайды, `GOAWAY` кадрындағы ағын нөмірі бойынша жаңа сұраулар қабылданбайды.
- Клиент ешқашан `MAX_PUSH_ID` мәнін жарияламайды; `PUSH_PROMISE` кадрын алғанда немесе итермелеу ағыны `H3_ID_ERROR` қатесімен байланысты жапқанда, байланыс тоқтатылады; сервер `PUSH_PROMISE` кадрын алғанда да `H3_FRAME_UNEXPECTED` қатесімен қабылдамайды.
- Белгісіз кадр түрлері, GREASE кадр түрлері және белгісіз баптау элементтері қауіпсіз түрде еленбейді; HTTP/2-де қорытындырылған кадр нөмірлері `H3_FRAME_UNEXPECTED` қатесімен қабылданбайды.
- QPACK статикалық кестесі, префиксті бүтін сандар, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) арқылы ортақ пайдаланылатын Huffman жолдары, кодтаушы мен декодтаушының біржақты ағындары, динамикалық кестеге енгізу, көшіру, шеңберлік алмастыру, сегмент растау, ағынды тоқтату және енгізу санын арттыру қолдауы. Huffman емес ұзын өріс атаулары мен өріс мәндері HEADERS кадр буферіне тікелей сілтеме арқылы пайдаланылады, өрістен-өріске көшіру қажет емес.
- Өріс сегменті үшін қажетті енгізу саны әлі жетпесе, қарсы жақтағы кодтаушы ағыны күтіледі; элемент келген бойда дереу декодталады және жарияланған бөгелген ағындар санының шегімен шектеледі.
- Кодирлеуші сегменттерді растап алға жылжыту арқылы қабылданған енгізу санын ұлғайтады; бұл сан мен динамикалық кесте жазбаларының терезесі толыққаннан кейін динамикалық кестеге енгізулер тоқтатылады, Required Insert Count қарсы тарап айналып кеткен мән ретінде оқымайды.
- Серверлік және клиенттік байланыс түрлері сұрау басын, ағындық сұрау денесін, трейлерді, ағындық жауапты және `GOAWAY` қолдайды.
- Сервер әр сұрау ағынының басын жеке-жеке талдайды, баяу сұрау басы кейін қабылданатын ағындарды бөгемейді.
- Оқылмаған сұрау немесе жауап денесі тасталғанда, қарсы жаққа `STOP_SENDING` жіберіліп, ағынның және байланыстың ағын бақылау квотасы босатылады.
- `read_timeout` тек біржақты ағын қол айырысуын және сұрау немесе жауап ағынының бір реттік оқуын шектейді; қалыптасқан басқару ағындары мен QPACK ағындары ұзақ уақыт бойы белсендісіз болып қала алады, сондықтан бұл байланыстың белсенсіздік уақытының шегі емес.
- `head_timeout` толық бастың оқу басталған сәттен (алғашқы байтты күтуді қоса) өрістері декодталған сәтке дейінгі жалпы уақытын шектейді; QPACK бөгелуін күтуді де қамтиды. Баяу немесе бөгелген бас бастапқы тапсырманы ұзақ уақыт бойы алып тұрмайды; body оқуы бұрынғыдай тек `read_timeout` шегімен шектеледі.
- Жауап жазу кезінде келесі блок күтілген уақытта қарсы жақтың `STOP_SENDING` сигналы да бақыланады; ағын тоқтатылғанда өндіруші дереу оятылып, жұмысын аяқтайды.
- Сұрау басы RFC 9114 стандартына сай тексеріледі: бас атаулары кіші әріппен жазылуы керек, өріс мәндері SP немесе HTAB таңбасымен басталмайды да аяқталмайды, псевдобастар кәдімгі өрістерден бұрын келуі қажет, псевдобастар қайталанбайды, жолдан-жолға өрістерге тыйым салынады, `content-length` тексеріледі.

## Пайдалану

Толық іске қосылатын мысал `examples/echo.rs` файлында: ол өзін-өзі қолтаңбалайтын QUIC нүктесін іске қосып, бір сұрауды өңдеп, жауапты басып шығарады.

Сервер QUIC қол айырысуы аяқталғаннан кейін:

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

QUIC үшін TLS конфигурациясы `alpn_protocols` тізімінде `hio_h3::ALPN_H3` мәнін көрсетуі керек.

## Интерфейстер

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: қарсы жақтың `SETTINGS` кадрындағы баптаулар.
- `QpackEncoder` және `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` және `static_entry`: динамикалық кесте және RFC статикалық элементтері.
- `HeaderField`、`RequestHead`、`ResponseHead` және `validate_field`: декодталған басқосылым типтері мен өріс синтаксисін тексеру.
- `response_from_field` және `trailer_from_field`: жауап бас таңбалары мен trailer сегменттерін талдайды, әр өріс грамматикалық тұрғыдан тек бір рет сканерленеді, ал `content-length` сол бір сканерлеу барысында талданады.
- `Error`、`Result`、`code` және `ALPN_H3`: қате типтері мен протокол тұрақтылары.
