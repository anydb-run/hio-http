# hio_h3

HTTP/3 og QPACK implementeret på basis af transportlaget i [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Crate-implementeringen omfatter rammer, kontrolflow og tovejsforespørgselsflow ifølge RFC 9114 samt den statiske tabel og den begrænsede dynamiske tabel, som alle forespørgsler på samme forbindelse deler, ifølge RFC 9204 QPACK. Hver forbindelse bruger kun én QUIC-forbindelse, alle flow forbliver på den kerne, de tilhører, og forespørgselsstien indeholder hverken `Arc`, låse, `dyn`-objekter eller boxed futures.

## Ydeevneevaluering

Der foretages en ende-til-ende-sammenligning med tostack-serveren i [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Alt kører lokalt, og værdierne i terminalen er alle målt:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Kernegenskaber

- Implementerer rammerne `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` og `MAX_PUSH_ID` ifølge RFC 9114.
- Den første ramme i kontrolflowet skal være `SETTINGS`; gentagne vigtige envejsflow afvises, og nye forespørgsler afvises efter flownummeret i `GOAWAY`.
- Klienten angiver aldrig `MAX_PUSH_ID`; modtages en `PUSH_PROMISE` eller et push-flow, lukkes forbindelsen med `H3_ID_ERROR`; modtager serveren en `PUSH_PROMISE`, afvises den stadig med `H3_FRAME_UNEXPECTED`.
- Ukendte rammetyper, GREASE-rammetyper og ukendte indstillinger ignoreres sikkert; reservede rammenumre fra HTTP/2 afvises med `H3_FRAME_UNEXPECTED`.
- QPACK omfatter den statiske tabel, præfixheltal, Huffman-strenge, der deles via [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), envejsflow for kodere og afkodere, indsættelse i den dynamiske tabel, kopiering, cirkulær udslettelse, segmentbekræftelse, annullering af flow og inkrementering af indsættelsestællere. Lange feltnavne og feltværdier, der ikke er Huffman-kodet, refereres direkte til HEADERS-rammens buffer i stedet for at blive kopieret felt for felt.
- Når det nødvendige antal indsættelser for feltsegmenter endnu ikke er nået, afventes modpartens kodningsflow; så snart posterne ankommer, afkodes de straks og begrænses af den allerede angivne grænse for blokerede flow.
- Koderen fremskubber tælleren for modtagne indsatser ved segmentbekræftelse. Når vinduet for dynamiske tabelposter er udtømt med denne tæller, indsættes der ikke længere poster i den dynamiske tabel, og Required Insert Count vil ikke blive læst som en omsvingningsværdi af modparten.
- Forbindelsestyperne for server og klient understøtter forespørgselsoverskrifter, streamede forespørgselskroppe, trailere, streamede svar og `GOAWAY`.
- Serveren analyserer forespørgselsoverskrifterne separat for hvert forespørgselsflow, så langsomme overskrifter blokerer ikke efterfølgende accepterede flow.
- Når en ufuldstændigt læst forespørgsels- eller svarbody kasseres, sendes `STOP_SENDING` til modparten, og flowets samt forbindelsens kontrolflowkvoter frigives.
- `read_timeout` begrænser kun envejsflowhåndtrykket samt en enkelt læsning i et forespørgsels- eller svarflow; etablerede kontrolflow og QPACK-flow kan forblive inaktive i lang tid, så tidsgrænsen er ikke en tidsgrænse for inaktiv forbindelse.
- `head_timeout` begrænser den samlede tid fra starten af læsningen af en komplet overskrift – inklusive ventetid på den første byte – til færdig afkodning af feltene. Den omfatter også ventetid på grund af QPACK-blokering; langsomme eller blokerede overskrifter besætter ikke overskriftsopgaven i længere tid. Læsning af body begrænses fortsat kun af `read_timeout`.
- Ved skrivning af svar aflyttes modpartens `STOP_SENDING` samtidig med, at der ventes på næste blok; annulleres flowet, vækkes producenten straks og afsluttes.
- Forespørgselsoverskrifter valideres ifølge RFC 9114: overskriftsnavne skal være med små bogstaver, feltværdier må ikke begynde eller slutte med SP eller HTAB, pseudoverskrifter skal komme før almindelige felter, pseudoverskrifter må ikke gentages, hop-til-hop-felter er forbudt, og `content-length` kontrolleres.

## Brug

Et komplet, kørbart eksempel findes i `examples/echo.rs`: Det starter et selvsigneret QUIC-endepunkt, behandler én forespørgsel og udskriver svaret.

Efter at QUIC-håndtrykket er afsluttet, gør serveren følgende:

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

QUICs TLS-konfiguration skal inkludere `hio_h3::ALPN_H3` i `alpn_protocols`.

## Grænseflader

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Indstillinger fra modpartens `SETTINGS`-ramme.
- `QpackEncoder` og `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` og `static_entry`: Den dynamiske tabel samt de statiske poster fra RFC'en.
- `HeaderField`, `RequestHead`, `ResponseHead` og `validate_field`: validering af header-typer og felt-syntaks efter afkodning.
- `response_from_field` og `trailer_from_field`: Fortolker responsens headersektion og trailersektion. Hvert felt gennemgås kun én gang syntaktisk, og `content-length` fortolkes i samme gennemgang.
- `Error`, `Result`, `code` og `ALPN_H3`: fejltyper og protokollkonstanter.
