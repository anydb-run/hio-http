# hio_h3

HTTP/3 og QPACK implementert over transportlaget til [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Crate-implementasjonen omfatter rammene, kontrollflyten og de toveis forespørselsflytene i RFC 9114, i tillegg til den statiske tabellen og den begrensede dynamiske tabellen som deles av alle forespørsler på samme forbindelse i RFC 9204 QPACK. Hver forbindelse bruker bare én QUIC-tilkobling, alle strømmer forblir på den kjernen de tilhører, og forespørselsstien inneholder verken `Arc`, låser, `dyn`-objekter eller innkapslede futures.

## Ytelsesmålinger

End-to-end-sammenligningen utføres med tostackserveren i [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Alt kjøres lokalt, og verdiene i terminalen er målt:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Hovedegenskaper

- Implementerer rammene `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` og `MAX_PUSH_ID` fra RFC 9114.
- Den første rammen i kontrollflyten må være `SETTINGS`. Duplicerte nøkkelstrømmer i én retning avslås, og nye forespørsler avslås i samsvar med strøm-ID-en i `GOAWAY`.
- Klienten deklarerer aldri `MAX_PUSH_ID`. Dersom den mottar en `PUSH_PROMISE` eller en push-strøm, avslutter den forbindelsen med `H3_ID_ERROR`; serveren avslår `PUSH_PROMISE` med `H3_FRAME_UNEXPECTED`.
- Ukjente rammetyper, GREASE-rammetyper og ukjente innstillinger ignoreres på en sikker måte. Ramme-ID-er reservert for HTTP/2 avslås med `H3_FRAME_UNEXPECTED`.
- QPACK omfatter den statiske tabellen, prefiks-heltall, Huffman-strenger som deles via [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), enveiskommunikasjon for kodere og avkodere, innsetting i den dynamiske tabellen, kopiering, ringbasert utskifting, segmentbekreftelse, avbryting av strømmer og økning av innsettingsantallet. Lange feltnavn og feltverdier som ikke er Huffman-kodet refereres direkte til bufferten i `HEADERS`-rammen, uten at hvert felt kopieres separat.
- Når antallet nødvendige innsettinger for feltsegmentet ennå ikke er nådd, ventes det på avkoderstrømmen til motparten. Så snart postene ankommer, avkodes de umiddelbart, innenfor grensene for det deklarerte antallet blokkerte strømmer.
- Koderen avanserer antallet mottatte innsettinger i tråd med segmentbekreftelser, og når summen av dette antallet og vinduet for poster i den dynamiske tabellen er brukt opp, slutter koderen å sette inn i den dynamiske tabellen. Required Insert Count vil ikke bli lest av motparten som en omloopverdi.
- Tilkoblingstypene for server og klient støtter forespørselshoder, strømmede forespørselslegemer, trailere, strømmede svar og `GOAWAY`.
- Serveren analyserer forespørselshodene separat for hver forespørselsstrøm, slik at langsomme hoder ikke blokkerer senere mottatte strømmer.
- Dersom et uferdig forespørsels- eller svarlegme kasseres, sendes `STOP_SENDING` til motparten, og kapasitetskvotene for strømmen og forbindelsen frigjøres.
- `read_timeout` begrenser bare håndteringen av enveiskommunikasjon og enkeltavlesninger i forespørsels- eller svarstrømmer. Etablerte kontrollstrømmer og QPACK-strømmer kan forbli inaktive over lengre tid, og tidsavbruddet er derfor ikke et tidsavbrudd for inaktiv forbindelse.
- `head_timeout` begrenser den samlede tiden det tar å lese et komplett hode – inkludert ventetiden på første byte – og å avkode feltene. Dette omfatter også ventetid på grunn av QPACK-blokkering. Langsomme eller blokkerte hoder holder derfor ikke hodeoppnaven opptatt over lengre tid; avlesning av legemet begrenses fortsatt bare av `read_timeout`.
- Når et svar skrives og venter på neste blokk, overvåkes det samtidig etter `STOP_SENDING` fra motparten. Dersom strømmen avbrytes, vekkes produsenten umiddelbart og avslutter.
- Forespørselshoder valideres i samsvar med RFC 9114: Hudenavn må være med små bokstaver, feltverdier må ikke begynne eller slutte med SP eller HTAB, pseudohoder må komme før vanlige felt, pseudohoder må ikke gjentas, hop-for-hop-felt er forbudt, og `content-length` kontrolleres.

## Bruk

Et komplett, kjørbart eksempel finnes i `examples/echo.rs`: Det starter et QUIC-endepunkt med selvsignert sertifikat, behandler én forespørsel og skriver ut svaret.

Serveren gjør følgende etter at QUIC-håndteringen er fullført:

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
- `H3Setting`: Innstillingene i `SETTINGS`-rammen fra motparten.
- `QpackEncoder` og `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` og `static_entry`: Den dynamiske tabellen og de statiske postene i RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` og `validate_field`: Hodetyper og syntaksvalidering av felter etter dekoding.
- `response_from_field` og `trailer_from_field`: Parser respons-hodeseksjonen og trailer-seksjonen, hvert felt gjennomgår kun én syntaktisk skanning, og `content-length` analyseres i samme skanning.
- `Error`, `Result`, `code` og `ALPN_H3`: Feiltyper og protokollkonstanter.
