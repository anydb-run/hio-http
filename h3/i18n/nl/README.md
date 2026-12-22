# hio_h3

HTTP/3 en QPACK, geïmplementeerd op de transportlaag van [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

De crate implementeert de frames, besturingsstromen en bidirectionele verzoekstromen uit RFC 9114, alsook de statische tabel en de door alle verzoeken in dezelfde verbinding gedeelde begrensde dynamische tabel van RFC 9204 QPACK. Elke verbinding gebruikt slechts één QUIC-verbinding; alle stromen blijven op hun toegewezen core en het verzoekpad bevat geen `Arc`, locks, `dyn`-objecten of geboxte futures.

## Prestatietests

Een end-to-endvergelijking via de dual-stackserver van [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Lokaal uitgevoerd; de waarden in de terminal zijn allemaal gemeten:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Kernfuncties

- Implementeert de frames `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` en `MAX_PUSH_ID` uit RFC 9114.
- Het eerste frame in de besturingsstroom moet `SETTINGS` zijn; herhalingen van essentiële unidirectionele stromen worden geweigerd en nieuwe verzoeken worden afgekeurd op basis van de stroom-ID in `GOAWAY`.
- De client deklareert nooit `MAX_PUSH_ID`; bij ontvangst van een `PUSH_PROMISE` of een pushstroom wordt de verbinding gesloten met `H3_ID_ERROR`. De server weigert een ontvangen `PUSH_PROMISE` met `H3_FRAME_UNEXPECTED`.
- Onbekende frametypen, GREASE-frametypen en onbekende instellingen worden veilig genegeerd; frame-ID's die voorbehouden zijn voor HTTP/2 worden geweigerd met `H3_FRAME_UNEXPECTED`.
- QPACK-statische tabel, gehele getallen met prefix, via [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) gedeelde Huffman-strings, unidirectionele stromen voor encoder en decoder, dynamische-tabelinvoeging, kopiëren, ringvormige uitstoting, segmentbevestiging, stroomannulering en toename van het invoegingsaantal. Lange veldnamen en veldwaarden die niet Huffman-gecodeerd zijn, verwijzen rechtstreeks naar de buffer van het HEADERS-frame in plaats van per veld te worden gekopieerd.
- Als het aantal invoegingen dat voor een veldsegment vereist is nog niet is bereikt, wordt gewacht op de encoderstroom van de tegenpartij; zodra de vermeldingen binnenkomen, worden ze onmiddellijk gedecodeerd, binnen de grenzen van het reeds gedeclareerde maximum voor geblokkeerde stromen.
- De encoder verhoogt de ontvangen invoeg telling naarmate segmenten bevestigd worden en stopt met het invoegen in de dynamische tabel zodra het venster (deze telling plus dynamische tabelvermeldingen) is uitgeput. De Required Insert Count wordt door de tegenpartij niet als een omgeslagen waarde gelezen.
- De server- en clientverbindingstypen bieden verzoekheaders, gestreamde verzoeklichamen, trailers, gestreamde antwoorden en `GOAWAY`.
- De server decodeert de verzoekheaders per verzoekstroom afzonderlijk, zodat trage headers de daarna geaccepteerde stromen niet blokkeren.
- Wanneer een onvolledig gelezen verzoek- of antwoordlichaam wordt verbroken, wordt `STOP_SENDING` naar de tegenpartij verzonden, waardoor de stroom en het flow-controlquotum van de verbinding worden vrijgegeven.
- `read_timeout` beperkt alleen de handshake van unidirectionele stromen en een afzonderlijke leesoperatie van een verzoek- of antwoordstroom; gevestigde besturingsstromen en QPACK-stromen mogen langdurig inactief blijven, dus dit is geen inactiviteitstimer voor de verbinding.
- `head_timeout` beperkt de totale tijd voor het volledig lezen van een header (inclusief het wachten op het eerste byte) tot het voltooide decoderen van de velden, met inbegrip van QPACK-blokkadewachttijd; trage of geblokkeerde headers bezetten de headertaak niet langdurig. Het lezen van het lichaam blijft uitsluitend onderworpen aan `read_timeout`.
- Bij het schrijven van een antwoord wordt tijdens het wachten op het volgende blok tegelijkertijd geluisterd naar `STOP_SENDING` van de tegenpartij; zodra de stroom wordt geannuleerd, wordt de producer onmiddellijk gewekt om af te sluiten.
- Verzoekheaders worden gevalideerd volgens RFC 9114: headernamen moeten in kleine letters zijn, veldwaarden mogen niet beginnen of eindigen met SP of HTAB, pseudo-headers moeten vóór reguliere velden staan, pseudo-headers mogen niet worden herhaald, hop-by-hop-headers zijn verboden en `content-length` wordt gecontroleerd.

## Gebruik

Een volledig uitvoerbaar voorbeeld staat in `examples/echo.rs`: het start een zelfondertekend QUIC-eindpunt, verwerkt één verzoek en geeft het antwoord weer.

Na voltooiing van de QUIC-handshake doet de server het volgende:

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

Client:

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

De TLS-configuratie van QUIC moet `hio_h3::ALPN_H3` vermelden in `alpn_protocols`.

## Interfaces

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: de instellingen uit de `SETTINGS`-frames van de tegenpartij.
- `QpackEncoder` en `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` en `static_entry`: de dynamische tabel en de statische RFC-vermeldingen.
- `HeaderField`, `RequestHead`, `ResponseHead` en `validate_field`: syntaxisvalidatie van gedecodeerde headertypen en velden.
- `response_from_field` en `trailer_from_field`: parseert het response-headergedeelte en het trailer-gedeelte; elk veld wordt slechts één keer grammaticaal gescand, waarbij `content-length` binnen dezelfde scan wordt verwerkt.
- `Error`, `Result`, `code` en `ALPN_H3`: fouttypen en protocolconstanten.
