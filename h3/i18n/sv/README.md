# hio_h3

HTTP/3 och QPACK implementerade ovanpå transportlagret i [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Crate-implementeringen stöder ramar, kontrollflöden och dubbelriktade begärandeflöden enligt RFC 9114, samt den statiska tabellen och den begränsade dynamiska tabell som delas av alla begäranden inom samma anslutning enligt RFC 9204 QPACK. Varje anslutning använder en enda QUIC-anslutning, alla flöden stannar på sin tillhörande kärna, och begäranderutterna innehåller varken `Arc`, lås, `dyn`-objekt eller inkapslade futures.

## Prestandautvärdering

En änd-till-änd-jämförelse görs med dubbelstacksservern i [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Körs lokalt, och alla värden i terminalen är mätta resultat:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Huvuddrag

- Implementerar ramtyperna `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` och `MAX_PUSH_ID` enligt RFC 9114.
- Den första ramen i ett kontrollflöde måste vara `SETTINGS`. Dubbletter av viktiga enkelriktade flöden nekas, och nya begäranden nekas enligt flödesnumret i `GOAWAY`.
- Klienten deklarerar aldrig `MAX_PUSH_ID`. Om den tar emot en `PUSH_PROMISE` eller ett pushat flöde stängs anslutningen med `H3_ID_ERROR`; om servern tar emot en `PUSH_PROMISE` nekas den med `H3_FRAME_UNEXPECTED`.
- Okända ramtyper, GREASE-ramtyper och okända inställningsnycklar ignoreras säkert. Ramnummer reserverade för HTTP/2 nekas med `H3_FRAME_UNEXPECTED`.
- QPACK-statisk tabell, prefixheltal, Huffman-strängar som delas via [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), enkelriktade flöden för kodare och avkodare, insättning i dynamisk tabell, kopiering, cirkulär ersättning, segmentbekräftelse, flödesavbrott och inkrementering av insättningsräknare. Långa fältnamn och fältvärden som inte är Huffman-kodade refereras direkt till bufferten i HEADERS-ramen utan att kopiera fält för fält.
- När antalet insättningar som krävs för fältsegment ännu inte uppnåtts väntas på den andra ändens kodarflöde. Posterna avkodas omedelbart när de anländer, inom den deklarerade gränsen för blockerade flöden.
- Kodaren för fram den mottagna insättningsräkningen i takt med segmentbekräftelser och slutar infoga i den dynamiska tabellen när fönstret för dynamiska tabellposter för denna räkning är uttömt. Required Insert Count kommer inte att tolkas som ett omslaget värde av motparten.
- Anslutningstyperna för server och klient tillhandahåller begäranderubriker, strömmade begärandekroppar, trailrar, strömmade svar och `GOAWAY`.
- Servern analyserar begäranderubrikerna separat för varje begärandeflöde, så långsamma rubriker blockerar inte efterföljande accepterade flöden.
- Om en oläst begärande- eller svarskropp kasseras skickas `STOP_SENDING` till den andra änden, vilket frigör flödet och anslutningens flödeskontrollkvot.
- `read_timeout` begränsar endast enkelriktad flödeshandskakning samt enskilda läsningar i begärande- eller svarflöden. Etablerade kontrollflöden och QPACK-flöden kan förbli tysta under lång tid, så detta är inte en timeout för inaktiv anslutning.
- `head_timeout` begränsar den totala tiden för en komplett rubrik, från att läsningen påbörjas (inklusive väntan på första byten) till att fälten är avkodade. Detta inkluderar QPACK-blockeringsvänta; långsamma eller blockerade rubriker reserverar inte rubrikhanteraren under lång tid. Läsning av kroppar begränsas fortfarande endast av `read_timeout`.
- Vid skrivning av svar övervakas samtidigt den andra ändens `STOP_SENDING` medan nästa block väntas på. Om flödet avbryts väcks producenten omedelbart för att avsluta.
- Belgäranderubriker valideras enligt RFC 9114: rubriknamn måste vara med små bokstäver, fältvärden får inte börja eller sluta med SP eller HTAB, pseudorubriker måste komma före vanliga fält, pseudorubriker får inte upprepas, hopp-för-hopp-fält är förbjudna, och `content-length` kontrolleras.

## Användning

Ett komplett körbart exempel finns i `examples/echo.rs`. Det startar en QUIC-endpunkt med självsignerat certifikat, hanterar ett begärande och skriver ut svaret.

Servern, efter att QUIC-handskakningen slutförts:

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

TLS-konfigurationen för QUIC måste inkludera `hio_h3::ALPN_H3` i `alpn_protocols`.

## Gränssnitt

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Inställningarna från den andra ändens `SETTINGS`-ram.
- `QpackEncoder` och `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` och `static_entry`: dynamisk tabell och de statiska posterna enligt RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` och `validate_field`: Dekoderade huvudtyper och syntaktisk validering av fält.
- `response_from_field` och `trailer_from_field`: analyserar respöndshuvudsegment och trailersegment; varje fält genomgår endast en grammatisk skanning, och `content-length` analyseras inom samma skanning.
- `Error`, `Result`, `code` och `ALPN_H3`: Feltyper och protokollkonstanter.
