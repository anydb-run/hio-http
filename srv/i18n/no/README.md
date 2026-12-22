# hio_srv

hios HTTP-tjener, som standard tilbyr HTTP/1.1, og kan aktivere HTTP/2 og HTTP/3 via funksjoner.

Forespørselshoder analyseres på stedet innenfor lesevinduet, ruting og mellomvare kombineres til en generisk type ved kompileringstid, og svar støtter engangsbuffering og strømsending. Hver forbindelse forblir på kjernen som tok den imot. Forespørselsstien inneholder ingen `Arc`, låser, `dyn`-objekter eller innkapslede futures.

## Kjernegenskaper

- Nullkopi-analyse av forespørselshoder: Feltnavn og verdier er byteintervaller innenfor lesevinduet og kopieres ikke til `String`. SIMD-skanning, token-tabellen fra RFC 9110 og chunked-dekoding kommer fra `hio_http1` og deler samme sikkerhetsgrunnlag som klienten.
- Streng beskyttelse mot forespørselssmugling: Avviser samtilstedeværelse av `Content-Length` og `Transfer-Encoding`, dupliserte lengdeverdier, obs-fold og kontrolltegn, samt begrenser forespørselshodestørrelse og antall felt.
- Støtter tomme forespørselslegemer samt legemer med `Content-Length` og `Transfer-Encoding: chunked`, alle dekodet til `LocalBuf`.
- `H1Conn` kan lese forespørselslegemet inn i en `LocalBuf` eller levere det blokkvis. `Router`-stien samler hele forespørselslegemet før distribusjon, slik at behandlingsfunksjonen alltid mottar komplett innhold.
- Svar støtter engangsbuffering og blokkvis strømsending. Håndtaket for strømsending er `ChunkTx`.
- Som standard er responskomprimering aktivert (`zstd` > `br` > `gzip`). HTTP/1.1, HTTP/2 og HTTP/3 deler samme beslutningslogikk, gjenbruker kodere per kjerne, legger automatisk til `Vary: Accept-Encoding`, svekker sterke `ETag`-verdier og skriver ut strømmede responser umiddelbart.
- Som standard dekodes forespørselslegemer med `Content-Encoding` med dobbel begrensning: et vindu på 8 MiB og `SrvCfg::max_body_len`. Feil returnerer henholdsvis `415`, `413` eller `400`.
- `StreamBody::deferred` og `ChunkTx::write_head` støtter forsinket utskrivning av svarhoder. Den synkrone `ChunkTx::release_head` er til for `Drop`-vaktens bruk, og begge kan implementere en hodskrivesperre i det overordnede laget.
- Ved skrivefeil til forbindelsen lukkes kanalen umiddelbart, og sendingen via `ChunkTx` feiler straks. `ChunkTx::closed` kan henge og vente på melding om at skriveenden er lukket, slik at oppstrømsoppgaver kan avbrytes i tide.
- Register strømsluttkallbacker med `StreamBody::on_done` og `Response::on_stream_done` for å motta sluttilstand, antall skrevne byte og `StreamOutcome` når strømmen avsluttes normalt, avbrytes av motparten eller opplever en skrivefeil. Ved flere registreringer utføres de kjedefølgende i rekkefølge.
- Tjeneren logger forbindelsesnivåets håndtrykk, timeout ved hodeanalyse og protokollrammefeil via loggmålet `hio_srv::conn`.
- Den generiske `Router` støtter `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` og `layer`.
- Valgfri `tls`-funksjon som utfører serverhåndtrykk basert på `hio_tls`.
- Valgfri `h2`-funksjon som tilbyr HTTP/2-tjener: HPACK, flerpolling av strømmer, flytstyring, `PRIORITY`-analyse, `PING`, `RST_STREAM` og `GOAWAY`.
- Valgfri `h3`-funksjon som tilbyr HTTP/3-tjener basert på `hio_quic`: rammer fra RFC 9114, QPACK fra RFC 9204, dobbelstavslytting på samme port for TCP og UDP, samt `Alt-Svc`-oppdagelse. Når funksjonen deaktiveres kompileres ingen HTTP/3- eller QUIC-kode.
- TLS-forbindelser distribueres etter ALPN. Klartekstforbindelser søker først etter h2c-foreordning. HTTP/1.1-forespørsler kan sendes til HTTP/1.1-analysereren uten å vente på foreordningen.
- Strømsvar i HTTP/2 bruker fortsatt `ChunkTx` og forsinket hodesperre, med mottrykk fra flytstyringen. Når motparten avbryter en strøm stanses forretningslogikken umiddelbart.
- Elegant avslutning via Ctrl+C/SIGTERM-sperre levert gjennom `hio_signal::ShutdownFlag` og `watch_ctrl_c`, som venter på at pågående forbindelser avsluttes innenfor tømmingsvinduet.

## Bruk

Følgende eksempel tilsvarer `examples/hello.rs`.

```rust
use hio::{Runtime, rt::current_net_core, signal::ShutdownFlag};
use hio_srv::{Response, Router, Server};

fn main() -> hio::IoResult<()> {
  let rt = Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { Response::ok("hello") })
      .get("/health", || async { Response::ok("ok") });
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .with_shutdown_flag(ShutdownFlag::new())
      .serve(app)
      .await
  })
}
```

Dette crate-et tilbyr kun de eksplisitte, mottaksdrivne metodene `Server::on` og `Server::with_listener`. De implisitte metodene `bind` og `with_ctrl_c`, som henter den aktuelle kjøretiden, tilbys av fasaden [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), for å unngå at protokollpakken har omvendt avhengighet til fasaden.

## Grensesnitt

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`. QUIC-endepunkt og QPACK-tabellparametrer for `serve_h3`. Forbindelsesgrense og tidsavbrudd hentes samlet fra `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; installeres med `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; et komprimeringsstrategilag på rutenivå som kan overskrive komprimeringskonfigurasjonen for et gitt deltre eller kobles til en statisk `CodecStack` bestående av tilpassede `Codec`-implementasjoner.
- `StreamBody`, `ChunkTx` og sluttkallbacker: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; før hoder sendes med forsinkelse kan `header`, `set_cookie` og `set_status` fortsatt kalles. Ved strømslutt overføres `StreamDone` og `StreamOutcome` til kallbacken.
- `Layer` og `Service`: mellomvarekontrakter som pakker inn den indre tjenesten som verdi.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: øvre grenser for forespørselshoder og -legemer, langvarige forbindelser, timeout for enkeltlesing, samlet budsjett for hele hodet, uttømmingsvindue, `with_max_stream_limit` og `with_compress`; `with_head_timeout` setter `head_timeout`, det samlede budsjettet for hele hodet, og begrenser henholdsvis TLS-håndtrykk, klarspråklig HTTP/2-sondering, prefikset etter håndtrykket, samt tiden fra første hodebyte til et komplett forespørselshode. Ett forespørselshode i HTTP/3 omfattes også av samme budsjett. Keep-alive-idleventer på etablerte forbindelser begrenses fortsatt bare av `read_timeout`.
## Filstruktur

- `src/server.rs`: `Server`-binding, lytting, elegant avslutning og protokollfordeling.
- `src/router.rs`, `src/layer.rs`: generisk ruting, metodekobling og mellomvarelag.
- `src/ctx.rs`, `src/body.rs` og `src/http.rs`: felles typer for forespørselskontekst, forespørselsinnhold, HTTP-versjon osv.
- `src/compress.rs`, `src/compress_layer.rs`: komprimeringsbeslutninger, koderpulje og strategilag på rutenivå.
- `src/response.rs` og `src/write.rs`: buffering av svar, `StreamBody`, `ChunkTx` og sperre for skriving av overskrifter.
- `src/h1/`: HTTP/1.1-tilkoblinger og overskriftsvisninger; syntaks for rammer, feltinndeling og chunked-dekoding kommer fra `hio_http1`, mens `scan.rs` bare beholder serverespesifikke tilpasninger.
- `src/h2/`: HTTP/2-tilkoblinger og strømtabeller; `conn/` er delt inn i dispatching, rammer, livssyklus, pumpe og tilstand.
- `src/h3/`: HTTP/3-overskriftsvisninger og skriverutiner.

## Komprimering

Funksjonen `compress` er aktivert som standard. For hver respons forhandles det frem ett av komprimeringsformatene `zstd`, `br` eller `gzip` basert på `Accept-Encoding` og tjenerens preferanser. Responser kortere enn `min_len`, allerede komprimerte responser, omfangsresponser, mediatyper som allerede er i komprimert format, og responser merket med `no_compress` sendes som klarspråk. Så lenge responsen inngår i innholdsforhandlingen (ikke deaktivert, preferanselisten er ikke tom, lengden når `min_len`, og både status og mediatype kan komprimeres), legges `Vary: Accept-Encoding` til uavhengig av om forespørselen angir eller treffer en komprimering tjeneren støtter. Responser kortere enn `min_len`, ukomprimerbare mediatyper, `no_compress` og `disabled()` får ikke dette feltet. Ved faktisk komprimering svekkes sterke `ETag`-verdier.

`CompressLayer` endrer bare strategien for et gitt deltre: `CompressCfg::disabled()` deaktiverer komprimering og sender ikke lenger `Vary: Accept-Encoding`, mens `min_len`, `pref_li` og komprimeringsparametre overskriver tjenerkonfigurasjonen. `with_stack` kobler til en tilpasset `CodecStack` som forhandler tilsvarende komprimering og koder både buffer- og strømmede responser selv. Samtidig svekkes sterke `ETag`-verdier og responsen merkes. Hvis skrivepipelinen oppdager at responsen allerede er komprimert, hoppes den over og komprimeres ikke på nytt. Hvis klienten ikke godtar komprimeringsformatet og responsen sendes som klarspråk, legges likevel `Vary: Accept-Encoding` til. Forsinkede hoder kan fortsatt endre status og hoder før de frigis, og tilpasset komprimering sendes derfor uendret: ingen `Content-Encoding` skrives, ingen `Vary` skrives, og ingen `ETag` svekkes.

Bufferede responser komprimeres som én hel blokk. Hvis den komprimerte versjonen ikke er mindre, tilbakestilles til originalen. For strømmede responser tømmes kanalen, koderen skrives ut og dataene skrives umiddelbart for hver mottatt blokk, slik at små delblokker ikke trenger å vente på at den interne bufferen fylles. For strømmer med forsinkede hoder slås blokkene sammen til én hel blokk når senderenden er fullstendig lukket, og en nøyaktig `Content-Length` skrives.

Forespørselslegemer med `Content-Encoding` dekodes før de når `Ctx::body()`. Høyst to lag godtas og dekodes i omvendt rekkefølge. Det deklarerte vinduet kan maksimalt være 8 MiB, og dekodet utdata kan ikke overstige `SrvCfg::max_body_len`. Ukjente eller for dypt nestede komprimeringsformater returnerer `415`, utpakking som overskrider grensen returnerer `413`, og skadede rammer returnerer `400`. Ved feil i HTTP/1.1 lukkes forbindelsen, mens HTTP/2 og HTTP/3 bare tilbakestiller den aktuelle strømmen.

## TLS

Når funksjonen `tls` er aktivert, sendes `hio_tls::TlsAcceptor` til `Server::with_tls`. Hvis den ikke er aktivert, inkluderes ingen TLS-avhengigheter.

## HTTP/2

Aktiverer funksjonen `h2`. Standardbyggelsen inneholder fortsatt bare HTTP/1.1, og ingen ytterligere avhengigheter legges til når funksjonen ikke er aktivert.

TLS-tilkoblinger distribueres basert på ALPN: dersom `h2` avtales, opprettes en HTTP/2-tilkobling; dersom `http/1.1` avtales, eller ingen protokoll avtales, opprettes en HTTP/1.1-tilkobling; andre protokoller lukkes umiddelbart. Serveren bruker innebygde konstanter til å deklarere listen over støttede protokoller:

```rust
// Rustls-serverkonfigurasjonen oppgir hvilke ALPN-protokoller denne tjenesten støtter.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Klarteksttilkoblinger oppdager HTTP/2-tilkoblingsforløpet ved å sammenligne byte for byte og stopper ved første avvik. Derfor trenger korte HTTP/1.1-forespørsler ikke å vente på etterfølgende byte før de overleveres til HTTP/1.1-parseren; byte som leses under oppdagelsen videresendes uendret til parseren.

Når en behandlingsfunksjon leser `Version::Http2` i en HTTP/2-forespørsel, fortsetter den å bruke samme sett med `Ctx`, `Router`, `Response`, `StreamBody` og `ChunkTx`. Bufferede svar kodes som én `HEADERS`-ramme og `DATA`-rammer begrenset av strømstyring; ved strømmede svar overholdes forsinket overskriftssperre før overskriftene sendes, og hvert datablokk deles deretter opp i henhold til mottakerens rammestørrelse og sendevinduer på både tilkoblings- og strømnivå. Dersom mottakeren sender `RST_STREAM`, avbrytes strømmen umiddelbart, og neste `ChunkTx::send` fra forretningslogikken returnerer `StreamClosed`. `SrvCfg::with_max_stream_limit` angir det maksimale antallet samtidige strømmer som annonseres eksternt.

Ved nedstengning sender tilkoblingen en `GOAWAY` som inneholder strømmenummeret til den første avslåtte strømmen, avslår nye strømmer og venter på at allerede aksepterte strømmer fullføres. Tilkoblingen lukkes når strømtabellen er tømt eller tømmingsvinduet har utløpt.

## HTTP/3

Aktiverer funksjonen `h3` for å koble til QUIC-overføring og HTTP/3-protokollstabelen; hvis den ikke er aktivert, inneholder byggelsen ingen HTTP/3- eller QUIC-kode.

`Server::serve_h3` binder en UDP-socket til samme adresse som TCP-listeneren og driver begge overføringstypene samtidig. HTTP/1.1- og HTTP/2-tilkoblinger bruker TCP, mens QUIC-tilkoblinger bruker UDP og konverteres til HTTP/3-forespørselsstrømmer. Begge overføringstypene deler samme `Router`, samme nedstengningsbryter og samme sett med `Ctx`, `Response`, `StreamBody` og `ChunkTx`: når behandlingsfunksjonen leser `Version::Http3`, er resten av atferden identisk med HTTP/1.1 og HTTP/2. Forsinkede svaroverskrifter og strømmede svarinnhold bruker fortsatt den samme overskriftssperren og samme semantikk for avbrytelse.

Når noen som helst syklus avsluttes, stanser `serve_h3` de øvrige overføringene og returnerer feilen som førte til avslutningen. Normal nedstengning og fullført tømming av QUIC returnerer `Ok`.

TLS-konfigurasjonen for QUIC må oppføre `hio_h3::ALPN_H3`. Etter at klienten har oppdaget endepunktet via `Alt-Svc`, oppretter den en UDP-tilkobling til samme port.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` og `Response::with_alt_svc` legger til `Alt-Svc: h3=":PORT"; ma=86400` på HTTP/1.1-, HTTP/2- og HTTP/3-svar. Dersom svaret allerede inneholder et `alt-svc`-felt, beholdes den opprinnelige verdien; dersom porten er 0, ignoreres feltet. Dersom en omvendt proxy avslutter QUIC, angis proxyens egen port.

Når klienten sender `STOP_SENDING` til en svarstrøm, vekkes HTTP/3-skriverutinen umiddelbart. Skriverutinen forkaster mottakerenden for svarinnholdet, og neste `ChunkTx::send` fra forretningslogikken returnerer straks `StreamClosed`, slik at en generator for strømmede RPC-er ikke trenger å vente på en forespørsel som aldri fullføres.

Under en varm omstart bærer QUIC-endepunktet generasjonsnummer og kjernenummer i DCID-en som serveren utsteder. eBPF-programmet `SK_REUSEPORT` sender datapakker med korte overskrifter tilbake til den socketen som eier nøkkelen deres, mens nye Initial-pakker følger den aktuelle generasjonen. Når nedstengningsbryteren utløses, sender det gamle endepunktet en `GOAWAY` med strømmenummeret til den første avslåtte strømmen, avslår nye forespørsler og fortsetter å betjene alle allerede aksepterte strømmer. Når endepunktet er tømt, avsluttes det.
