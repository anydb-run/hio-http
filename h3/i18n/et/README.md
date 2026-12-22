# hio_h3

HTTP/3 ja QPACK, mis põhinevad [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) transpordikihi rakendusel.

Crate rakendab RFC 9114 raame, juhtimisvoogu ja kahepoolseid päringuvooge ning RFC 9204 QPACK-i staatilise tabeli ja ühe ühenduse kõigi päringute ühise piiratud dünaamilise tabeli. Iga ühendus hõivab ainult ühe QUIC-ühenduse, kõik vood jäävad oma tuuma juurde ning päringute teedel ei kasutata `Arc`-e, lukke, `dyn`-objekte ega pakitud future'id.

## Tootluse hindamine

Loomine otsast otsani võrdlust [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) kahekihiga serveri abil. Käivitatud kohapeal; kõik terminalis kuvatud väärtused on mõõdetud:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Põhijooned

- Rakendatakse RFC 9114 raame `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` ja `MAX_PUSH_ID`.
- Juhtimisvoo esimene raam peab olema `SETTINGS`; korduvaid olulisi ühesuunalisi vooge lükatakse tagasi ning uued päringud lükatakse tagasi `GOAWAY`-s sisalduva voo numbri alusel.
- Klient ei deklareeri kunagi `MAX_PUSH_ID`-d; `PUSH_PROMISE`-i või tõukevoo saamisel sulgeb ta ühenduse veaga `H3_ID_ERROR`. Server lükkab `PUSH_PROMISE`-i tagasi veaga `H3_FRAME_UNEXPECTED`.
- Tundmatud raamitüübid, GREASE-raamitüübid ja tundmatud seadistusväärtused ignoreeritakse ohutult; HTTP/2 jaoks reserveeritud raaminumbrid lükatakse tagasi veaga `H3_FRAME_UNEXPECTED`.
- QPACK-i staatiline tabel, eesliitega täisarvud, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) kaudu ühiskasutatavad Huffmani stringid, kodeerija ja dekodeerija ühesuunalised vood, dünaamilise tabeli sisestamine, kopeerimine, ringikujuline väljavahetamine, lõigu kinnitamine, voo tühistamine ja sisestamiste arvu suurendamine. Huffmani kasutamata pikad nimiväljad ja väärtused viidatakse otse HEADERS-raami puhverile, ilma et iga välja eraldi kopeeritaks.
- Kui nimivälja lõigu jaoks vajalik sisestamiste arv pole veel piisav, oodatakse vastaspoole kodeerija voogu; sisseseisude saabumisel dekodeeritakse need kohe, arvestades deklareeritud blokeeritud voogude ülempiiri.
- Kodeerija edastab vastuvõetud sisestuskoguse segmentide kinnituse järgi ning lakkab dünaamilisesse tabelisse sisestamast pärast selle koguse ja dünaamilise tabeli kirjeakna ammendumist; Required Insert Count ei saa vastaspool ümberpööratud väärtusena lugeda.
- Serveri ja kliendi ühendustüübid pakuvad päringupealkirju, voogedastatavat päringukeha, trailereid, voogedastatavat vastust ja `GOAWAY`-d.
- Server analüüsib iga päringuvoo pealkirja eraldi; aeglased pealkirjad ei blokeeri hiljem vastuvõetavaid vooge.
- Kui lugemata päringukeha või vastusekeha visatakse ära, saadetakse vastaspoolele `STOP_SENDING`, vabastades voo ja ühenduse voojuhtimise kvoodi.
- `read_timeout` piirab ainult ühesuunalise voo käivitamist ning päringu- või vastusevoo ühte lugemiskorda; juba loodud juhtimisvood ja QPACK-i vood võivad pikka aega vaikida, mistõttu see ei ole ühenduse jõuetuse ajapiirang.
- `head_timeout` piirab ühe tervikliku pealkirja lugemise algusest (sealhulgas esimese baiti ootamine) nimiväljade dekodeerimiseni kuluvat kokku aega, sealhulgas QPACK-i blokeerimise ootamist; aeglane või blokeeritud pealkiri ei hõiva pealkirjaülesannet pikka aega. Keha lugemist piirab endiselt ainult `read_timeout`.
- Vastuse kirjutamisel järgmise bloki ootamise ajal jälgitakse samaaegselt vastaspoole `STOP_SENDING`-i; voo tühistamisel äratatakse tootja kohe välja.
- Päringupealkirjad kontrollitakse RFC 9114 kohaselt: pealkirjanimed peavad olema väiketähtedega, nimiväljade väärtused ei tohi algada ega lõppeda SP või HTAB tähtedega, pseudopealkirjad peavad paiknema tavanimiväljade ees, pseudopealkirjad ei tohi korduda, hopi-põhised nimiväljad on keelatud ning kontrollitakse `content-length`-i.

## Kasutamine

Täielik käivitatav näide asub failis `examples/echo.rs`: see käivitab isesertifitseeritud QUIC-lõppepunkti, töötleb ühe päringu ja prindib vastuse.

Pärast QUIC-käsitluse lõppemist teeb server:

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

Klient:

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

QUIC-i TLS-konfiguratsioonis peab `alpn_protocols` loendis olema `hio_h3::ALPN_H3`.

## Liidesed

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: vastaspoole `SETTINGS`-raamis sisalduvad seadistused.
- `QpackEncoder` ja `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` ja `static_entry`: dünaamiline tabel ja RFC-i staatilised sisseseisud.
- `HeaderField`, `RequestHead`, `ResponseHead` ja `validate_field`: dekodeeritud päistüüpide ja väljade süntaksikontroll.
- `response_from_field` ja `trailer_from_field`: analüüsivad vastuse päise- ja trailer-segmenti, iga välja puhul tehakse ainult üks grammatiline skaneerimine ning `content-length` analüüsitakse samal skaneerimisel.
- `Error`, `Result`, `code` ja `ALPN_H3`: veatüübid ja protokolli konstandid.
