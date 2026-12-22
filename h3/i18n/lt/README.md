# hio_h3

HTTP/3 ir QPACK, įgyvendinti remiantis [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) transporto sluoksniu.

Crate įgyvendina RFC 9114 kadrus, valdymo srautus ir abipusius užklausų srautus, taip pat RFC 9204 QPACK statinį lentelę ir visoms užklausoms tame pačiame ryšyje bendrinamą ribotą dinaminę lentelę. Kiekvienas ryšys užima tik vieną QUIC ryšį, visi srautai lieka savo branduolyje, o užklausų kelyje nėra `Arc`, spynų, `dyn` objektų ar supakuotų future.

## Našumo vertinimas

Galas į galą palyginimas atliekamas naudojant [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) dviejų krūvų serverį. Testai vykdomi vietoje, o terminale pateikiami skaičiai yra faktiniai matavimai:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Pagrindinės savybės

- Įgyvendinami RFC 9114 `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` ir `MAX_PUSH_ID` kadrai.
- Pirmasis valdymo srauto kadras privalo būti `SETTINGS`; atmetamos pakartotinės svarbios viengrįžės srauto užklausos, o naujos užklausos atmetamos pagal `GOAWAY` nurodytą srauto numerį.
- Klientas niekada nenurodo `MAX_PUSH_ID`; gavęs `PUSH_PROMISE` arba stumiamąjį srautą, ryšis uždaromas su `H3_ID_ERROR`; serveris, gavęs `PUSH_PROMISE`, jį atmeta su `H3_FRAME_UNEXPECTED`.
- Nežinomos kadrų rūšys, GREASE kadrų rūšys ir nežinomi nustatymai saugiai ignoruojami; išsaugoti HTTP/2 kadrų numeriai atmetami su `H3_FRAME_UNEXPECTED`.
- QPACK statinė lentelė, prefiksų sveikieji skaičiai, per [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) bendrinamos Huffmanio eilutės, koduoklio ir dekoduoklio viengrįžiai srautai, dinaminės lentelės įterpimas, kopijavimas, žiedinis išstūmimas, segmentų patvirtinimas, srautų atšaukimas ir įterpimų skaičiaus didinimas. Ilgos ne Huffmanio lauko pavadinimų ir laukų reikšmių eilutės tiesiogiai nurodo HEADERS kadro buferį, todėl kiekvieno lauko kopijavimo nebereikia.
- Kol dar nepasiekiamas reikiamas laukų segmentų įterpimų skaičius, laukiama kito pusės koduoklio srauto; įrašams atėjus, jie nedelsiant dekoduojami, laikantis jau deklaruoto blokuotų srautų limito.
- Koduotojas, patvirtindamas kiekvieną segmentą, didina priimtų įterpimų skaičių, o kai pagal šį skaičių dinaminės lentelės įrašų langas yra išnaudotas, dinaminės lentelės įrašai nebeįterpiami; Required Insert Count kitoje pusėje nėra interpretuojamas kaip perėjimo per ribą reikšmė.
- Serverio ir kliento ryšio tipai teikia užklausos antraštes, srautinį užklausos kūną, priedus, srautinį atsakymą ir `GOAWAY`.
- Serveris kiekvienam užklausos srautui atskirai analizuoja užklausos antraštes, todėl lėtos antraštės neužblokuoja vėliau priimamų srautų.
- Ne iki galo perskaitytam užklausos arba atsakymo kūnui atmetus, kitai pusei nusiunčiamas `STOP_SENDING`, atleidžiant srauto ir ryšio srauto kontrolės limitą.
- `read_timeout` riboja tik viengrįžio srauto derinimą ir vieną užklausos arba atsakymo srauto skaitymo operaciją; jau užmegzti valdymo srautai ir QPACK srautai gali ilgai išlikti neaktyvūs, todėl tai nėra ryšio neaktyvumo laiko limitas.
- `head_timeout` riboja bendrą visos antraštės skaitymo trukmę – nuo skaitymo pradžios (įskaitant pirmojo baito laukimą) iki laukų dekodavimo pabaigos, įskaitant QPACK blokavimo laukimą, todėl lėtos arba blokuotos antraštės ilgai neužima antraščių užduoties; kūno skaitymą vis dar riboja tik `read_timeout`.
- Rašant atsakymą, laukiant kitos dalies, vienu metu stebimas kito pusės `STOP_SENDING`; srautui atšaukus, gamintojas nedelsiamai pažadinamas ir baigiamas.
- Užklausos antraštės tikrinamos pagal RFC 9114: antraščių pavadinimai turi būti mažosiomis raidėmis, laukų reikšmės negali prasidėti ar baigtis SP arba HTAB, pseudoantraštės turi eiti prieš įprastus laukus, pseudoantraštės negali kartotis, tarpiniai laukai draudžiami, taip pat tikrinamas `content-length`.

## Naudojimas

Visą veikiančią pavyzdžio programą žr. `examples/echo.rs`: ji paleidžia savipasirašantį QUIC galą, apdoroja vieną užklausą ir išspausdina atsakymą.

Serveriui baigus QUIC derinimą:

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

Klientas:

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

QUIC TLS konfigūracijoje `alpn_protocols` privalo būti nurodytas `hio_h3::ALPN_H3`.

## Sąsajos

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: kito pusės `SETTINGS` kadro nustatymai.
- `QpackEncoder` ir `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` ir `static_entry`: dinaminė lentelė ir RFC statiniai įrašai.
- `HeaderField`, `RequestHead`, `ResponseHead` ir `validate_field`: dekoduotų antraščių tipų ir laukų sintaksės patikra.
- `response_from_field` ir `trailer_from_field`: suprantami atsakymo antraštės segmentai ir trailer segmentai; kiekvienas laukas gramatiškai skenuojamas tik vieną kartą, o `content-length` suprantamas per tą patį skenavimą.
- `Error`, `Result`, `code` ir `ALPN_H3`: klaidų tipai ir protokolo konstantos.
