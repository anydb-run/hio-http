# hio_h3

HTTP/3 kaj QPACK, bazitaj sur la transporta tavolo de [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

La crate realigas la kadrojn, kontrolfluojn kaj duoblajn petfluojn de RFC 9114, kiel ankaŭ la statikan tabelon de RFC 9204 QPACK kaj la limigitan dinamikan tabelon, komunan por ĉiuj petoj ene de la sama konekto. Ĉiu konekto okupas nur unu QUIC-konekton; ĉiuj fluoj restas sur sia aparta kerno; en la petvojo ne troviĝas `Arc`, ŝlosiloj, `dyn`-objektoj aŭ enkestigitaj future-oj.

## Rendimentaj testoj

Komparo de ekstremaĵo ĝis ekstremaĵo per la du-staka servilo de [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Sur la loka maŝino ekzekutita; ĉiuj valoroj en la terminalo estas rekte mezuritaj:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Ĉefaj trajtoj

- Realigas la kadrojn `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` kaj `MAX_PUSH_ID` de RFC 9114.
- La unua kadro de kontrolfluo devas esti `SETTINGS`; ripetedaj ŝlosilaj unudirektaj fluoj estas rifuzataj, kaj novaj petoj rifuzataj laŭ la fluonumeroj en `GOAWAY`.
- La kliento neniam anoncas `MAX_PUSH_ID`; ricevinte `PUSH_PROMISE` aŭ puŝfluon, ĝi fermas la konekton per `H3_ID_ERROR`. La servilo ankoraŭ rifuzas ricevitan `PUSH_PROMISE` per `H3_FRAME_UNEXPECTED`.
- Nekonataj kadrotipoj, GREASE-kadrotipoj kaj nekonataj agordoj estas sekure ignorataj; kadronumeroj rezervitaj de HTTP/2 estas rifuzataj per `H3_FRAME_UNEXPECTED`.
- QPACK-statika tabelo, prefiksaj entjeroj, per [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) komune uzataj Huffman-aj ĉenoj, unudirektaj fluoj de la kodilo kaj malkodilo, enigo en la dinamikan tabelon, kopio, ringa forigo, segmenta konfirmo, fluonuligo kaj pliigo de la enigonombro. Longaj ne-Huffman-aj kamponomoj kaj kampovaloroj rekte citas la buferon de la HEADERS-kadro, sen plu kopii ĉiun kampon aparte.
- Kiam la bezonata enigonombro por kamposegmento ankoraŭ ne estas atingita, oni atendas la kodilan fluon de la kontraŭa flanko; kiam la eniro alvenas, ĝi estas tuj malkodata, kaj sub la limigo de la jam anoncita maksimuma nombro de blokataj fluoj.
- La kodilo progresigas la nombron de ricevitaj enmetaĵoj laŭ la konfirmoj de sekcioj kaj ne plu enmetas en la dinamikan tabelon post kiam la fenestro de dinamikaj tabeleroj aldonita al tiu nombro estas elĉerpita; Required Insert Count ne estos legata de la kontraŭa flanko kiel ĉirkaŭvolvita valoro.
- La konektotipoj de la servilo kaj kliento provizas petkapon, fluigan petkorpon, trailer-on, fluigan respondon kaj `GOAWAY`.
- La servilo malkodas la petkapon aparte por ĉiu petfluo; malrapida petkapo ne blokas poste akceptitajn fluojn.
- Kiam nelege finita petkorpo aŭ respondkorpo estas forĵetata, oni sendas `STOP_SENDING` al la kontraŭa flanko kaj liberigas la fluon kaj la fluokontrolan kvoton de la konekto.
- `read_timeout` limigas nur la unudirektan manŝakadon kaj unuopan legadon de pet- aŭ respondfluo; jam establitaj kontrolfluoj kaj QPACK-fluoj povas longe resti silentaj, do ĝi ne estas konekta inaktiva tempolimo.
- `head_timeout` limigas la totalan daŭron de plena kapo, ekde la komenco de legado (inkluzive de atendado de la unua bajto) ĝis la fino de kampona malkodado, inkluzive de atendado pro QPACK-bloko; malrapida aŭ blokita kapo ne okupas la kap-taskon por longa tempo; legado de la korpo restas limigita nur de `read_timeout`.
- Dum skribo de respondo, atendante la sekvan blokon, oni samtempe aŭskultas `STOP_SENDING` de la kontraŭa flanko; kiam la fluo estas nuligita, la produktanto estas tuj vekita por eliri.
- La petkapo estas kontrolata laŭ RFC 9114: kaponomoj devas esti minuskloj; kampovaloroj ne rajtas komenciĝi aŭ finiĝi per SP aŭ HTAB; pseudokapoj devas antaŭi ordinarajn kampojn; pseudokapoj ne rajtas ripetiĝi; ĉen-al-ĉenaj kampoj estas malpermesitaj; kaj `content-length` estas kontrolata.

## Uzo

Plenan funkciantan ekzemplon vidu en `examples/echo.rs`: ĝi startigas memsignitan QUIC-finaĵon, traktas unu peton kaj elpresas la respondon.

La servilo, post kiam ĝi finis la QUIC-manŝakadon:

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

Kliento:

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

La TLS-agordo de QUIC devas listi `hio_h3::ALPN_H3` en `alpn_protocols`.

## Interfacoj

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: agordoj el la `SETTINGS`-kadro de la kontraŭa flanko.
- `QpackEncoder` kaj `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` kaj `static_entry`: dinamika tabelo kaj RFC-statikaj eniroj.
- `HeaderField`, `RequestHead`, `ResponseHead` kaj `validate_field`: tipoj de postdeĉifraj kapoj kaj sintaksa validigo de kampoj.
- `response_from_field` kaj `trailer_from_field`: analizas la kap-segmenton de respondo kaj la trailer-segmenton; ĉiu kampo trapasas gramatikan skanadon nur unufoje, kaj `content-length` estas analizata dum la sama skanado.
- `Error`, `Result`, `code` kaj `ALPN_H3`: eraraj tipoj kaj protokolaj konstantoj.
