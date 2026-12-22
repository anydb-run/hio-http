# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) garraio-geruzan oinarritutako HTTP/3 eta QPACK.

crate-ak RFC 9114 dokumentuan zehaztutako markak, kontrol-fluxuak eta eskaera-fluxu biak gauzatzen ditu; halaber, RFC 9204 QPACK dokumentuko taula estatikoa eta konexio bereko eskaera guztiek partekatutako taula dinamiko mugatua. Konexio bakoitzak QUIC konexio bakarra hartzen du; fluxu guztiak dagokien nukleoan geratzen dira, eta eskaeraren bidean ez dago `Arc`, blokeo, `dyn` objektu edo ontziratutako future.

## Errendimendu-balorazioa

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) treslasterreko zerbitzariaren bidez egingo da muturretik muturrerako konparazioa. Proba lokalera eginda; terminalean agertzen diren balio guztiak benetako neurketak dira:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Ezaugarri nagusiak

- RFC 9114 dokumentuko `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` eta `MAX_PUSH_ID` markak gauzatzen ditu.
- Kontrol-fluxuaren lehen markak `SETTINGS` izan behar du; errepikatutako funtsezko fluxu unibidekoak baztertzen dira, eta `GOAWAY` markako fluxu-zenbakiaren arabera baztertzen dira eskaera berriak.
- Bezeroak ez du inoiz `MAX_PUSH_ID` adierazten; `PUSH_PROMISE` jaso edo bultzatutako fluxu bat jasotzean, konexioa `H3_ID_ERROR` kodearekin ixten du. Zerbitzariak, berriz, `PUSH_PROMISE` jaso arren, `H3_FRAME_UNEXPECTED` kodearekin baztertzen du.
- Marka mota ezezagunak, GREASE marka motak eta ezarpen ezezagunak segurtasunez baztertzen dira; HTTP/2 dokumentuan gordetako marka-zenbakiak `H3_FRAME_UNEXPECTED` kodearekin baztertzen dira.
- QPACK taula estatikoa, prefixo osoak, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) bidez partekatutako Huffman kateak, kodetzailearen eta deskodetzailearen fluxu unibidekoak, taula dinamikoan sarrerak, kopiatzeak, kanporatze ziklikoa, segmentuen baieztapenak, fluxu-kanporatzeak eta sarrera-kontagailuaren handitzea. Huffman bidez kodetutakoak ez diren izen eta balio luzeak zuzenean erreferentziatzen dira `HEADERS` markako buferretik, eta ez dira soka bakoitza banan-banan kopiatzen.
- Soka-segmentuak behar duen sarrera-kontagailuaren balioa lortu arte, beste muturreko kodetzailearen fluxua itxaroten da; sarrera iritsi bezain laster deskodetzen da, eta aldez aurretik adierazitako blokeatutako fluxuen gehieneko muga kontuan hartuta.
- Enkodatzaileak hartutako insertzio-zenbaketa segmentua onartzean aurreratzen du, eta zenbaki hori gehi taula dinamikoaren sarrera-bina agortu ondoren taula dinamikoari ez du gehiago gehitzen, Required Insert Count ez du kontrako aldeak biratze-balio gisa irakurriko.
- Zerbitzariaren eta bezeroaren konexio-motek eskaera-buruak, gorputz-eskaera fluxuak, trailer-ak, erantzun-fluxuak eta `GOAWAY` eskaintzen dituzte.
- Zerbitzariak eskaera-buruak eskaera-fluxu bakoitzerako bereizki deskodetzen ditu; beraz, buzuinak diren eskaera-buruak ez dituzte ondoren onartutako fluxuak blokeatzen.
- Irakurri gabeko eskaera- edo erantzun-gorputz bat baztertzen denean, `STOP_SENDING` bidaltzen zaio beste muturrari, eta fluxuaren baimenak nahiz konexioaren fluxu-kontrolaren kuota askatzen dira.
- `read_timeout` parametroak fluxu unibideko eskulangintza eta eskaera edo erantzun-fluxu baten irakurketa bakarra mugatzen ditu; dagoeneko ezarritako kontrol-fluxuek eta QPACK fluxuek denbora luzez isilik egon daitezke, eta, beraz, ez da konexioaren inaktibotasun-denbora.
- `head_timeout` parametroak buru oso bat irakurtzen hasten den unetik (lehen bytea itxarotea barne) haren soka guztiak deskodetu arte igarotzen den denbora osoa mugatzen du; QPACK blokeoaren itxarotea ere barne hartzen du. Horrela, buzuin edo blokeatutako buruek ez dute buruen zereginari denbora luzez eusten; gorputzaren irakurketak, berriz, `read_timeout` parametroaren mende jarraitzen du.
- Erantzuna idaztean, hurrengo blokea itxaronean dagoen bitartean, beste muturreko `STOP_SENDING` mezuaren zain egoten da; fluxua kanporatzen denean, ekoizlea berehala esnatu eta irteten da.
- Eskaera-buruak RFC 9114 dokumentuaren arabera egiaztatzen dira: buru-izenak minuskuletan egon behar dute, soka-balioek ezin dute SP edo HTAB karaktererekin hasi edo amaitu, pseudo-buruak ohiko soken aurretik agertu behar dute, pseudo-buruak ezin dira errepikatu, ezin dira mutur-muturreko soka onartu, eta `content-length` egiaztatzen da.

## Erabilera

Erabilgarri dagoen adibide osatua `examples/echo.rs` fitxategian dago: sinadura-autodun QUIC mutur bat abiarazten du, eskaera bat prozesatzen du eta erantzuna inprimatzen du.

Zerbitzariak, QUIC eskulangintza amaitu ondoren:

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

Bezeroak:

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

QUICren TLS konfigurazioak `alpn_protocols` zerrendan `hio_h3::ALPN_H3` barne hartu behar du.

## Interfazeak

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Beste muturreko `SETTINGS` markako ezarpenak.
- `QpackEncoder` eta `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` eta `static_entry`: taula dinamikoak eta RFCko sarrera estatikoak.
- `HeaderField`, `RequestHead`, `ResponseHead` eta `validate_field`: deskodetutako buru-motak eta eremu-sintaxiaren baliozkotasun-egiaztapena.
- `response_from_field` eta `trailer_from_field`: erantzun-buru-atala eta trailer-atala deskribatzen dira, eremu bakoitzak gramatika-eskaneatze bat baino ez egiten du, eta `content-length` eskaneatze berean deskribatzen da.
- `Error`, `Result`, `code` eta `ALPN_H3`: akats-motak eta protokoloaren konstanteak.
