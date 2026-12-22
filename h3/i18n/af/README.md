# hio_h3

HTTP/3 en QPACK, geïmplementeer op grond van die [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md)-oordraglaag.

Die crate implementeer die rame, beheervloeie en tweerigting-versoekvloeie van RFC 9114, asook die statiese tabel en die begrensde dinamiese tabel wat deur alle versoeke binne dieselfde verbinding gedeel word, soos bepaal deur RFC 9204 se QPACK. Elke verbinding beslaan slegs een QUIC-verbinding; alle vloeie bly op hul toewysingskern, en die versoekroute bevat geen `Arc`, slotte, `dyn`-objekte of ingepakte futures nie.

## Prestasie-evaluering

’n Eind-tot-eind-vergelyking word met behulp van die dubbelstapelbediener in [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) uitgevoer. Dit word plaaslik uitgevoer, en alle waardes in die terminaal is werklik gemeet:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Kernkenmerke

- Implementeer die `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` en `MAX_PUSH_ID`-rame van RFC 9114.
- Die eerste raam van ’n beheervloei moet `SETTINGS` wees; herhalende belangrike eensydige vloeie word geweier, en nuwe versoeke word volgens die vloei-ID in `GOAWAY` geweier.
- Die kliënt verklaar nooit `MAX_PUSH_ID` nie; wanneer dit `PUSH_PROMISE` ontvang, of wanneer ’n stuurvloei die verbinding met `H3_ID_ERROR` sluit, word die verbinding gesluit. Wanneer die bediener `PUSH_PROMISE` ontvang, word dit steeds met `H3_FRAME_UNEXPECTED` geweier.
- Onbekende raamtipes, GREASE-raamtipes en onbekende instellings word veilig geïgnoreer; raamnommers wat deur HTTP/2 gereserveer is, word met `H3_FRAME_UNEXPECTED` geweier.
- QPACK se statiese tabel, voorvoeg-heelgetalle, Huffman-strings wat via [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) gedeel word, eensydige vloeie vir die kodeerder en decoder, dinamiese-tabelinskrywings, kopieëring, ringvormige verdringing, segmentbevestiging, vloeiannulering en toename in inskrywingsaantalle word ondersteun. Lang veldname en veldwaardes wat nie Huffman-gekodeer is nie, verwys direk na die HEADERS-raambuffer en word nie meer veld vir veld gekopieer nie.
- Wanneer die vereiste aantal inskrywings vir veldsegmente nog nie bereik is nie, word daar op die teenkant se kodeerdervloei gewag. Sodra die inskrywings aankom, word dit onmiddellik ontsleutel, binne die beperkings van die reeds verklaarde maksimum aantal geblokkeerde vloeie.
- Die enkoder bevorder die ontvangde invoegingstelling saam met segmentbevestigings en hou op met invoeging in die dinamiese tabel nadat die venster vir dié telling plus dinamiese tabelleinskrywings uitgeput is; Required Insert Count sal nie deur die teenkant as 'n oorstroomwaarde gelees word nie.
- Die bediener- en kliëntverbindingsondersteun versoekopskrifte, gestroomde versoekliggame, trailer, gestroomde antwoorde en `GOAWAY`.
- Die bediener ontleed die versoekopskrifte afsonderlik vir elke versoevloei; stadige versoekopskrifte blokkeer nie vloeie wat daarna aanvaar word nie.
- Wanneer ’n onvolledig geleesde versoe- of antwoordliggaam weggegooi word, word `STOP_SENDING` na die teenkant gestuur, en die vloei se en die verbinding se vloei-beheertoewysings word vrystel.
- `read_timeout` beperk slegs die eensydige vloei-handskaking en elke afsonderlike leesoperasie op ’n versoe- of antwoordvloei; reeds gevestigde beheervloeie en QPACK-vloeie mag lank stil bly, en dit is dus nie ’n tydperk van verbindinginaktiwiteit nie.
- `head_timeout` beperk die totale tyd wat ’n volledige opskrif benodig vanaf die begin van die leesproses (insluitend die wag vir die eerste greep) tot die voltooiing van veldontsleuteling. Dit sluit QPACK-blokkeringwagtyd in; stadige of geblokkeerde opskrifte beset nie die opskriftaak vir ’n lang tyd nie. Liggaamlesings word steeds slegs deur `read_timeout` beperk.
- Wanneer ’n antwoord geskryf word en daar op die volgende blok gewag word, word terselfdertyd na die teenkant se `STOP_SENDING` geluister. Wanneer die vloei geannuleer word, word die produsent onmiddellik gewek om af te sluit.
- Versoekopskrifte word volgens RFC 9114 gevalideer: opskrifname moet kleinletters wees, veldwaardes mag nie met SP of HTAB begin of eindig nie, pseudo-opskrifte moet voor gewone velde verskyn, pseudo-opskrifte mag nie herhaal word nie, hop-tot-hop-velde is verbode, en `content-length` word nagegaan.

## Gebruik

’n Volledige, uitvoerbare voorbeeld is in `examples/echo.rs`: dit start ’n selfgetekende QUIC-eindpunt, verwerk een versoek en druk die antwoord af.

Nadat die bediener se QUIC-handskaking voltooi is:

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

Kliënt:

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

Die TLS-konfigurasie vir QUIC moet `hio_h3::ALPN_H3` in `alpn_protocols` lys.

## Koppelvlakke

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Die instellings in die teenkant se `SETTINGS`-raam.
- `QpackEncoder` en `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` en `static_entry`: Die dinamiese tabel en die statiese RFC-inskrywings.
- `HeaderField`, `RequestHead`, `ResponseHead` en `validate_field`: ontkodede kop-tipes en sintaktiese validasie van velde.
- `response_from_field` en `trailer_from_field`: Ontleed die responskopsegment en die trailersegment; elke veld word slegs een keer grammatikaal geskandeer, en `content-length` word binne dieselfde skandering ontleed.
- `Error`, `Result`, `code` en `ALPN_H3`: fouttipes en protokolkonstantes.
