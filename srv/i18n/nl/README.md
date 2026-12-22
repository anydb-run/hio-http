# hio_srv

hio HTTP-server, biedt standaard HTTP/1.1 en kan HTTP/2 en HTTP/3 inschakelen via features.

Requestheaders worden ter plekke geparseerd binnen het leesvenster; routing en middleware worden op compile-tijd samengevoegd tot generieke types. Responses ondersteunen zowel buffering in één keer als gestreamde push. Elke verbinding blijft op de core die deze heeft aanvaard; in het requestpad komen geen `Arc`, locks, `dyn`-objecten of ingepakte futures voor.

## Kernkenmerken

- Zero-copy parsing van requestheaders: zowel veldnamen als -waarden zijn byte-ranges binnen het leesvenster en worden niet naar `String` gekopieerd. SIMD-scanning, de RFC 9110-token-tabel en chunked-decodering komen uit `hio_http1` en delen dezelfde beveiligingskernel als de client.
- Strikte bescherming tegen request smuggling: het combineren van `Content-Length` en `Transfer-Encoding`, dubbele lengtes, obs-fold en besturingskarakters worden geweigerd. De grootte van de headers en het aantal velden worden beperkt.
- Ondersteunt lege request bodies, `Content-Length`-bodies en `Transfer-Encoding: chunked`-bodies, die allemaal worden gedecodeerd tot een `LocalBuf`.
- `H1Conn` kan de request body in een `LocalBuf` lezen of blok voor blok produceren. Het pad van de `Router` verzamelt de volledige request body voordat deze wordt gedistribueerd; de verwerkingsfunctie ontvangt altijd de complete inhoud.
- Responses ondersteunen zowel éénmalige buffering als gestroomde aflevering in chunks; de stroomsendhandler is `ChunkTx`.
- Standaard is responscompressie ingeschakeld (`zstd` > `br` > `gzip`). HTTP/1.1, HTTP/2 en HTTP/3 delen dezelfde beslissingslogica, er wordt per core een encoder hergebruikt, `Vary: Accept-Encoding` wordt automatisch toegevoegd, sterke `ETag`-headers worden verzwakt en streamingresponsen onmiddellijk doorgespoeld.
- Standaard worden request bodies met `Content-Encoding` gedecodeerd, binnen een dubbele limiet van een venster van 8 MiB en `SrvCfg::max_body_len`. Mislukkingen leveren respectievelijk `415`, `413` of `400` op.
- `StreamBody::deferred` en `ChunkTx::write_head` ondersteunen het uitstellen van het uitsturen van response-headers; de synchrone `ChunkTx::release_head` is bedoeld voor de `Drop`-guard. Samen kunnen ze op een hoger niveau een schrijfheaderbarrière implementeren.
- Bij een mislukte schrijfactie op de verbinding wordt het kanaal onmiddellijk gesloten; het verzenden via `ChunkTx` geeft dan direct een foutmelding. `ChunkTx::closed` kan worden opgeslagen tot de melding dat de schrijfzijde is gesloten, zodat upstream-taken tijdig kunnen worden geannuleerd.
- Callbacks voor het einde van een stream worden geregistreerd via `StreamBody::on_done` en `Response::on_stream_done`. Bij een normale afronding, annulering door de tegenpartij of een schrijffout ontvangt men de uiteindelijke status, het aantal geschreven bytes en de `StreamOutcome`. Bij meerdere registraties worden de callbacks in volgorde ketensgewijs uitgevoerd.
- De server registreert via het logdoel `hio_srv::conn` handshakes op verbindingsniveau, time-outs bij het parsen van headers en fouten bij het opdelen van protocolframes.
- De generieke `Router` ondersteunt `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` en `layer`.
- Optionele `tls`-feature die de server-side TLS-handshak voltooit via `hio_tls`.
- Optionele `h2`-feature die een HTTP/2-server biedt: HPACK, gemultiplexte stromen, stromingsbeheer, `PRIORITY`-ontlezing, `PING`, `RST_STREAM` en `GOAWAY`.
- Optionele `h3`-feature die via `hio_quic` een HTTP/3-server biedt: RFC 9114-fraames, RFC 9204 QPACK, dubbelstack-luisteren op TCP en UDP op hetzelfde poortnummer, en `Alt-Svc`-detectie. Wanneer deze feature is uitgeschakeld, wordt geen enkele HTTP/3- of QUIC-code gecompileerd.
- TLS-verbindingen worden via ALPN gerouteerd; plaintext-verbindingen controleren eerst de h2c-connectiepreface. HTTP/1.1-verzoeken worden zonder op de preface te wachten direct aan de HTTP/1.1-parser doorgegeven.
- HTTP/2-gestreamde responses gebruiken `ChunkTx` en de uitgestelde headerbarrière, met backpressure via stromingsbeheer; wanneer de tegenpartij de stroom reset, wordt de zakelijke zijde onmiddellijk gestopt.
- Een gegleide shutdown via het Ctrl+C/SIGTERM-sluitvel dat door `hio_signal::ShutdownFlag` en `watch_ctrl_c` wordt aangeboden, met afwachten dat lopende verbindingen binnen het afloopvenster zijn afgerond.

## Gebruik

Het onderstaande voorbeeld komt overeen met `examples/hello.rs`.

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

Deze crate biedt alleen de expliciet ontvangersgedreven `Server::on` en `Server::with_listener`. De impliciete `bind` en `with_ctrl_c` die de huidige runtime opvragen, worden aangeboden door de voorgevel [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), zodat het protocolpakket geen omgekeerde afhankelijkheid van de voorgevel krijgt.

## Interface

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; QUIC-eindpunt- en QPACK-tabelparameters voor `serve_h3`; verbindingsslimiet en time-out worden uniform uit `SrvCfg` gehaald.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; wordt geïnstalleerd via `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; een compressiestratielaag op routeniveau die de compressieconfiguratie van een subtak kan overschrijven of een statische `CodecStack` met aangepaste `Codec`-implementaties kan koppelen.
- `StreamBody`, `ChunkTx` en completion-callbacks: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; vóór het uitstellen van de header kunnen `header`, `set_cookie` en `set_status` nog worden aangeroepen. Aan het einde van de stream worden `StreamDone` en `StreamOutcome` aan de callback doorgegeven.
- `Layer` en `Service`: het middleware-contract; verpakt de binnendienst per waarde.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: limieten voor requestheaders en requestbody, persistent connections, time-out per leesactie, totaalbudget voor headers, afvoervenster, `with_max_stream_limit` en `with_compress`; `with_head_timeout` stelt `head_timeout` in, het totale budget voor headers, dat respectievelijk de TLS-handshake, de cleartext HTTP/2-probe, de preface na de handshake en de periode vanaf het eerste headerbyte tot de volledige request header beperkt; ook een enkele request header in HTTP/3 valt onder hetzelfde budget. De inactiviteitswachtijd voor keep-alive op een reeds gevestigde verbinding wordt nog steeds alleen beperkt door `read_timeout`.
## Bestandsindeling

- `src/server.rs`: binding, luisteren, gegleide shutdown en protocolfanout voor `Server`.
- `src/router.rs` en `src/layer.rs`: generieke routing, methodematching en middleware-lagen.
- `src/ctx.rs`, `src/body.rs` en `src/http.rs`: algemene typen zoals requestcontext, requestbody en HTTP-versie.
- `src/compress.rs`, `src/compress_layer.rs`: compressiebeslissingen, encoderpool en de compressiestratielaag op routeniveau.
- `src/response.rs` en `src/write.rs`: gebufferde responses, `StreamBody`, `ChunkTx` en de header-schrijfbarrière.
- `src/h1/`: HTTP/1.1-verbindingen en headerweergaven; de frame-indelingsgrammatica, veldsegmentatie en chunked-decodering komen uit `hio_http1`, `scan.rs` behoudt alleen de serverspecifieke onderdelen.
- `src/h2/`: HTTP/2-verbindingen en stroomtabellen; `conn/` is opgedeeld in dispatching, frames, levenscyclus, pomp en status.
- `src/h3/`: HTTP/3-headerweergaven en schrijfcoroutines.

## Compressie

De `compress`-feature is standaard ingeschakeld. Voor elke respons wordt op basis van `Accept-Encoding` en de serverpreferenties een codering onderhandeld uit `zstd`, `br` en `gzip`. Responsen kleiner dan `min_len`, al gecomprimeerde responsen, range-responsen, mediatypes die op zich al een gecomprimeerd formaat zijn en responsen met de marker `no_compress` blijven in platte tekst. Zolang een respons in aanmerking komt voor content negotiation (niet uitgeschakeld, preferentielijst niet leeg, `min_len` bereikt, status en mediatype zijn codeerbaar), wordt `Vary: Accept-Encoding` opgenomen, ongeacht of de request een codering heeft aangegeven of of die tot de door de server ondersteunde coderingen behoort. Voor responsen kleiner dan `min_len`, niet-codeerbare mediatypes, `no_compress` en `disabled()` wordt dit veld niet geschreven. Bij daadwerkelijke compressie wordt een sterke `ETag` verzwakt.

`CompressLayer` wijzigt alleen de strategie van een subtak: `CompressCfg::disabled()` schakelt compressie uit en zorgt dat `Vary: Accept-Encoding` niet langer wordt verzonden; `min_len`, `pref_li` en de coderingsparameters overschrijven de serverconfiguratie. `with_stack` koppelt een aangepaste `CodecStack`; deze laag onderhandelt de bijbehorende codering en codeert zowel gebufferde als gestreamde responsen zelf, zwakkt tegelijkertijd een sterke `ETag` en markeert de respons. Als de schrijfpipeline detecteert dat er al een codering aanwezig is, slaat ze over en comprimeert ze niet een tweede keer; wanneer de client de codering niet accepteert en de respons in platte tekst blijft, wordt `Vary: Accept-Encoding` desalniettemin geschreven. Vóór het vrijgeven van een uitgestelde header kunnen de status en de headers nog worden gewijzigd; daarom worden aangepaste coderingen hierdoor ongewijzigd doorgegeven: geen `Content-Encoding`, geen `Vary` en geen verzwakking van `ETag`.

Een gebufferde respons wordt als geheel gecomprimeerd; comprimeert het resultaat niet kleiner, dan wordt de oorspronkelijke tekst teruggeplaatst. Een streamingrespons spoelt na ontvangst van elk blok het kanaal leeg, spoelt de encoder en schrijft direct; kleine blokken hoeven niet te wachten tot de interne blokbuffer vol is. Een stream met uitgestelde headers wordt samengevoegd tot één blok wanneer de verzendzijde volledig is gesloten, waarna de exacte `Content-Length` wordt geschreven.

Een request body met `Content-Encoding` wordt gedecodeerd vóór deze `Ctx::body()` bereikt. Maximaal twee coderingslagen worden geaccepteerd en in omgekeerde volgorde gedecodeerd. Het gedefinieerde venster mag niet groter zijn dan 8 MiB en de gedecodeerde output mag `SrvCfg::max_body_len` niet overschrijden. Onbekende of te geneste coderingen leveren `415` op, overschrijding van de limiet levert `413` op en beschadigde frames leveren `400` op. Bij een fout in HTTP/1.1 wordt de verbinding gesloten; bij HTTP/2 en HTTP/3 wordt alleen de huidige stream gereset.

## TLS

Schakel de `tls`-feature in en geef `hio_tls::TlsAcceptor` door aan `Server::with_tls`. Als de feature niet is ingeschakeld, worden geen TLS-afhankelijkheden geïntroduceerd.

## HTTP/2

Schakel de `h2`-feature in. De standaardbuild bevat nog steeds alleen HTTP/1.1; als de feature niet is ingeschakeld, worden er geen extra afhankelijkheden toegevoegd.

TLS-verbindingen worden op basis van ALPN gerouteerd: bij onderhandeling van `h2` wordt een HTTP/2-verbinding geopend, bij `http/1.1` of zonder protocolonderhandeling wordt HTTP/1.1 gebruikt, en andere protocollen worden direct gesloten. De server verklaart de lijst met ondersteunde protocollen via ingebouwde constanten:

```rust
// De rustls-serverconfiguratie vermeldt de ALPN-protocollen die door deze service worden ondersteund.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Onversleutelde verbindingen detecteren de HTTP/2-verbindingpreambule door byte voor byte te vergelijken en te stoppen bij de eerste mismatch. Hierdoor kunnen korte HTTP/1.1-verzoeken direct aan de HTTP/1.1-parser worden doorgegeven zonder te wachten op volgende bytes; de tijdens de detectie gelezen bytes worden ongewijzigd aan die parser teruggegeven.

Wanneer de verwerkingsfunctie in een HTTP/2-verzoek `Version::Http2` leest, blijven dezelfde `Ctx`, `Router`, `Response`, `StreamBody` en `ChunkTx` in gebruik. Gebufferde responses worden gecodeerd als één `HEADERS`-frame en door flow control beperkte `DATA`-frames; bij gestreamde responses wordt vóór het verzenden van headers de header-schrijfbarrière nageleefd. Daarna wordt elk datablok opgesplitst op basis van de framegrootte van de tegenpartij en de verzendvensters op verbindings- en stroomniveau. Als de tegenpartij `RST_STREAM` verstuurt, wordt de stroom onmiddellijk afgebroken en geeft de volgende `ChunkTx::send` aan de businesslaag `StreamClosed` terug. `SrvCfg::with_max_stream_limit` stelt de extern gepubliceerde limiet voor gelijktijdige stromen in.

Bij het afsluiten zendt de verbinding een `GOAWAY` met het eerste geweigerde stroomnummer, weigert nieuwe stromen en wacht tot de geaccepteerde stromen zijn voltooid; de verbinding wordt gesloten nadat de stroomtabel is geleegd of de uitspoeltijd is verstreken.

## HTTP/3

Door de `h3`-feature in te schakelen wordt de QUIC-transport en HTTP/3-protocolstack aangesloten; bij niet ingeschakeld bevat de build geen enkele HTTP/3- of QUIC-code.

`Server::serve_h3` bindt een UDP-socket aan hetzelfde adres als de TCP-luisteraar en stuurt beide transports tegelijk aan. HTTP/1.1- en HTTP/2-verbindingen verlopen via TCP, QUIC-verbindingen via UDP en worden omgezet in HTTP/3-verzoekstromen. Beide transports delen dezelfde `Router`, dezelfde afsluitschakelaar en dezelfde `Ctx`, `Response`, `StreamBody` en `ChunkTx`: de verwerkingsfunctie leest `Version::Http3` en het overige gedrag is volledig identiek aan HTTP/1.1 en HTTP/2. Vertraagde responsheaders en gestreamde responslichamen gebruiken dezelfde schrijfbarrière en annuleringssemantiek.

Aan het einde van elke lus stopt `serve_h3` de overige transports en geeft de fout terug die het einde heeft veroorzaakt. Een normale afsluiting en het voltooien van het uitspoven van QUIC geven `Ok` terug.

De TLS-configuratie voor QUIC moet `hio_h3::ALPN_H3` opsommen. De client vernimt het eindpunt via `Alt-Svc` en maakt daarna via UDP verbinding met dezelfde poort.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` en `Response::with_alt_svc` voegen voor HTTP/1.1-, HTTP/2- en HTTP/3-responsen `Alt-Svc: h3=":PORT"; ma=86400` toe. Als de respons al een `alt-svc`-veld bevat, blijft de oorspronkelijke waarde behouden; een poortwaarde van 0 wordt genegeerd. Als een reverse proxy QUIC beëindigt, kan men gewoon de eigen poort van de proxy doorgeven.

Als de client `STOP_SENDING` naar een responsstroom stuurt, wordt de HTTP/3-schrijfcoroutine onmiddellijk gewekt. De schrijfcoroutine verwerpt de ontvanger van het responslichaam, en de volgende `ChunkTx::send` aan de applicatielzijde geeft onmiddellijk `StreamClosed` terug, zodat de gestreamde RPC-generator niet hoeft te wachten op een verzoek dat nooit zal worden voltooid.

Tijdens een hot-restart bevat de door de server uitgegeven DCID van het QUIC-eindpunt het generatie- en kernalnummer. Het eBPF `SK_REUSEPORT`-programma stuurt pakketten met korte headers van een oudere generatie terug naar de socket die de bijbehorende sleutel bezit, terwijl nieuwe Initial-pakketten de huidige generatie volgen. Nadat de afsluitschakelaar is geactiveerd, zendt het oude eindpunt een `GOAWAY` met het eerste geweigerde stroomnummer, weigert nieuwe verzoeken en blijft alle geaccepteerde stromen bedienen totdat het eindpunt is geleegd en afsluit.
