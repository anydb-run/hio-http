# hio_h3

HTTP/3 og QPACK implementert over transportlaget [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Crate-implementasjonen støttar rammar, kontrollstraumar og tovegs forespørselsstraumar frå RFC 9114, samt den statiske tabellen og den avgrensa dynamiske tabellen i RFC 9204 QPACK, som alle forespørsler på same tilkopling deler. Kvar tilkopling bruker berre éi QUIC-tilkopling, alle straumar held seg på kjernen dei høyrer til, og forespørselsstien inneheld verken `Arc`, lås, `dyn`-objekt eller innpakka futures.

## Ytingstesting

End-to-end-samanlikninga blir utført med toduppleks-serveren [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Testane blir køyrde lokalt, og alle verdiane i terminalen er målte:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Hovudtrekk

- Implementerer `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` og `MAX_PUSH_ID`-rammar frå RFC 9114.
- Den første ramma i ein kontrollstraum må vere `SETTINGS`. Dubbleerte nøkkelstraumar i éin retning blir avviste, og nye forespørsler blir avviste i samsvar med straumnummeret i `GOAWAY`.
- Klienten deklarerer aldri `MAX_PUSH_ID`. Dersom han mottar `PUSH_PROMISE` eller ein push-straum, stengjer han tilkoplinga med `H3_ID_ERROR`; dersom tenaren mottar `PUSH_PROMISE`, avslår han han med `H3_FRAME_UNEXPECTED`.
- Ukjende rammetypar, GREASE-rammetypar og ukjende innstillingsverdiar blir trygt ignorerte. Rammenummer som er reserverte i HTTP/2, blir avviste med `H3_FRAME_UNEXPECTED`.
- QPACK støttar statisk tabell, prefiks-heltal, Huffman-strengar som blir delte via [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), einvegsstraumar for kodar og avkodarar, innsetting i den dynamiske tabellen, kopiering, ringforma utskifting, stadfesting av segment, avbryting av straumar og auke av innsettingsteljaren. Lange feltnamn og feltverdiar som ikkje er Huffman-koda, blir refererte direkte til bufferten i `HEADERS`-rama utan at kvar enkelt verdi blir kopiert.
- Når innsettingsteljaren som feltsegmentet krev enno ikkje er nådd, ventar ein på kodarstraumen til motparten. Så snart oppføringane kjem inn, blir dei avkoda, innanfor grensene for det deklarerte talet på blokkerte straumar.
- Kodaren rykkjer fram teljaren for mottatte innsettingar etter kvart som segment blir stadfesta, og når denne teljaren pluss vindauget for postar i den dynamiske tabellen er brukt opp, vert det ikkje sett fleire postar inn i den dynamiske tabellen. Required Insert Count vert ikkje tolka av motparten som ein omrulla verdi.
- Tilkoplingstypane for tenar og klient støttar forespørselshodet, strøymd forespørselsbody, trailer, strøymd respons og `GOAWAY`.
- Tenaren analyserer forespørselshodet separat for kvar forespørselsstraum, slik at eit sakte forespørselshode ikkje blokkerer straumar som blir tekne imot seinare.
- Dersom ein uferdig forespørsels- eller responsbody blir kasta, blir `STOP_SENDING` send til motparten, og straumen og tilkoplinga frigjer straumkontrollkredittane sine.
- `read_timeout` gjeld berre for handskakinga i einvegsstraumar og for kvar enkelt lesing i ein forespørsels- eller responsstraum. Etablerte kontrollstraumar og QPACK-straumar kan vere stille over lang tid, så dette er ikkje ein timeout for inaktiv tilkopling.
- `head_timeout` avgrensar den samla tida det tek å lese eit komplett hode frå starten – inkludert venting på første byte – til felta er avkoda. Dette omfattar òg venting på grunn av QPACK-blokkering. Sakte eller blokkerte hodeopplysningar held ikkje hodeoppgåva oppteken over lang tid; lesing av body blir framleis berre avgrensa av `read_timeout`.
- Når responsen skriv data og ventar på neste del, overvakar han samstundes `STOP_SENDING` frå motparten. Dersom straumen blir avbroten, blir produsenten straks vekt og avslutta.
- Forespørselshodet blir validert i samsvar med RFC 9114: Hovudnamn må vere med små bokstavar, feltverdiar må ikkje byrje eller slutte med SP eller HTAB, pseudohovud må kome før vanlege felt, pseudohovud må ikkje forekomme fleire gonger, hop-for-hop-felt er forbodne, og `content-length` blir kontrollert.

## Bruk

Eit fullstendig køyrbart døme finst i `examples/echo.rs`. Det startar ein QUIC-endepunkt med sjølvsignert sertifikat, handsamar éi forespørsel og skriv ut responsen.

Etter at QUIC-handskakinga er fullført, gjer tenaren følgjande:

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

Klienten:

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

TLS-konfigurasjonen for QUIC må inkludere `hio_h3::ALPN_H3` i `alpn_protocols`.

## Grensesnitt

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Innstillingane i `SETTINGS`-rama frå motparten.
- `QpackEncoder` og `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` og `static_entry`: Den dynamiske tabellen og dei statiske oppføringane frå RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` og `validate_field`: typar for avkoda hovud og validering av feltsyntaks.
- `response_from_field` og `trailer_from_field`: Tolkar responshovudsegmentet og trailersegmentet. Kvart felt får berre éin grammatisk skanning, og `content-length` blir tolka i same skanning.
- `Error`, `Result`, `code` og `ALPN_H3`: feiltypar og protokollkonstantar.
