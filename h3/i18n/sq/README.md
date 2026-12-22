# hio_h3

HTTP/3 dhe QPACK të implementuara mbi shtresën e transmetimit [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Crate-i implementon kuadrot, rrjedhat e kontrollit dhe rrjedhat dypalëshe të kërkesave sipas RFC 9114, si dhe tabelën statike dhe tabelën dinamike me kufizim të përbashkët për të gjitha kërkesat brenda së njëjtës lidhje sipas RFC 9204 QPACK. Çdo lidhje zë vetëm një lidhje QUIC; të gjitha rrjedhat mbeten në bërthamën përkatëse, ndërsa rruga e kërkesës nuk përmban `Arc`, kyçje, objekte `dyn` apo future të paketuar.

## Vlerësimi i performancës

Bëhet krahasim skaj-me-skaj përmes serverit me dy grumbuj të [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Testet zhvillohen në pajisjen vendore dhe vlerat në terminal janë të gjitha rezultate të matura:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Karakteristikat kryesore

- Implementohen kuadrot `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` dhe `MAX_PUSH_ID` të RFC 9114.
- Kuadri i parë i rrjedhës së kontrollit duhet të jetë `SETTINGS`; rrjedhat e njëanshme kyçe të përsëritura refuzohen dhe kërkesat e reja refuzohen sipas numrit të rrjedhës në `GOAWAY`.
- Klienti nuk deklaron kurrë `MAX_PUSH_ID`; kur merr `PUSH_PROMISE` ose një rrjedhë shtysjeje, e mbyll lidhjen me `H3_ID_ERROR`; kur serveri merr `PUSH_PROMISE`, e refuzon me `H3_FRAME_UNEXPECTED`.
- Llojet e panjohura të kuadrove, llojet GREASE të kuadrove dhe elementet e panjohura të cilësimeve shpërfillen në mënyrë të sigurt; numrat e rezervuar të kuadrove të HTTP/2 refuzohen me `H3_FRAME_UNEXPECTED`.
- Tabela statike QPACK, numrat me paraqitje të përparuar, vargut Huffman të përbashkët përmes [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), rrjedhat njëanshme të koduesit dhe dekoduesit, futja në tabelën dinamike, kopjimi, eliminimi rrethor, konfirmimi i segmenteve, anulimi i rrjedhës dhe rritja e numrit të futjeve. Emrat dhe vlerat e fushave të gjata që nuk përdorin Huffman referohen drejtpërdrejt në tamponin e kuadrit HEADERS, pa i kopjuar më fushë për fushë.
- Kur numri i kërkuar i futjeve për segmentet e fushave nuk është arritur ende, pritet rrjedha e koduesit të palës tjetër; sapo hyrjet mbërrijnë, ato dekodohen menjëherë dhe i nënshtrohen kufirit të deklaruar të rrjedhave të bllokuara.
- Koduesi e shton numërimin e futjeve të marra me çdo konfirmim segmenti dhe, pasi shterohet dritarja e hyrjeve të tabelës dinamike sipas këtij numri, nuk fut më hyrje në tabelën dinamike; Required Insert Count nuk do të lexohet nga pala tjetër si vlerë e mbështjellë.
- Llojet e lidhjeve të serverit dhe të klientit ofrojnë kryeqeniet e kërkesës, trupin e kërkesës në rrjedhë, trailer, përgjigjen në rrjedhë dhe `GOAWAY`.
- Serveri i analizon veçmas kryeqeniet e çdo rrjedhe të kërkesës; kryeqeniet e ngadalta nuk i bllokojnë rrjedhat e pranuar më pas.
- Kur trupi i kërkesës ose i përgjigjes që nuk është lexuar plotësisht hidhet, i dërgohet palës tjetër `STOP_SENDING` dhe lirohen kuotat e kontrollit të rrjedhës si për rrjedhën, ashtu edhe për lidhjen.
- `read_timeout` kufizon vetëm dorëzimin e rrjedhave njëanshme dhe çdo lexim të vetëm të rrjedhës së kërkesës ose të përgjigjes; rrjedhat e kontrollit dhe rrjedhat QPACK të krijuara mund të mbeten të heshtura për një kohë të gjatë, prandaj ky nuk është një afat i skadimit të pushimit të lidhjes.
- `head_timeout` kufizon kohën e përgjithshme që merr një krye e plotë, nga fillimi i leximit (përfshirë pritjen e baitit të parë) deri në përfundimin e dekodimit të fushave; kjo përfshin pritjen për bllokimin QPACK. Kryeqeniet e ngadalta ose të bllokuara nuk e zënë për një kohë të gjatë detyrën e kryeqenieve; leximi i trupit mbetet i kufizuar vetëm nga `read_timeout`.
- Gjatë shkrimit të përgjigjes, ndërsa pritet blloku i radhës, monitorohet njëkohësisht `STOP_SENDING` i palës tjetër; kur rrjedha anulohet, prodhuesi zgjohet menjëherë dhe del.
- Kryeqeniet e kërkesës verifikohen sipas RFC 9114: emrat e kryeqenieve duhet të jenë me shkronja të vogla, vlerat e fushave nuk duhet të fillojnë apo të përfundojnë me SP ose HTAB, pseudokryeqeniet duhet të paraqiten përpara fushave të zakonshme, pseudokryeqeniet nuk duhet të përsëriten, fushat hop-me-hop ndalohen dhe kontrollohet `content-length`.

## Përdorimi

Një shembull i plotë dhe i ekzekutueshëm gjendet në `examples/echo.rs`: ai nis një pikë fundi QUIC me nënshkrim vetjak, përpunon një kërkesë dhe printon përgjigjen.

Pasi përfundon dorëzimi i QUIC-it, serveri:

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

Klienti:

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

Konfigurimi TLS i QUIC-it duhet të përfshijë `hio_h3::ALPN_H3` në `alpn_protocols`.

## Interfaçet

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Cilësimet nga kuadri `SETTINGS` i palës tjetër.
- `QpackEncoder` dhe `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` dhe `static_entry`: Tabela dinamike dhe hyrjet statike të RFC-së.
- `HeaderField`, `RequestHead`, `ResponseHead` dhe `validate_field`: llojet e kryeve të dekoduara dhe validimi i sintaksit të fushave.
- `response_from_field` dhe `trailer_from_field`: analizojnë segmentin e kokës së përgjigjes dhe segmentin e trailer-it; çdo fushë nënshtrohet vetëm një skanim gramatikor, ndërsa `content-length` analizohet gjatë të njëjtit skanim.
- `Error`, `Result`, `code` dhe `ALPN_H3`: llojet e gabimeve dhe konstantet e protokollit.
