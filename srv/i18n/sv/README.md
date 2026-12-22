# hio_srv

hios HTTP-server, som standard levererar HTTP/1.1 och via features kan aktivera HTTP/2 och HTTP/3.

Requestheaders parsas in-plats inom läsfönstret, routing och middleware kombineras till generiska typer vid kompileringsfas, svar stöder både engångsbuffring och strömskjut. Varje anslutning förblir på den kärna som mottog den, i requestsökvägen förekommer ingen `Arc`, lås, `dyn`-objekt eller inkapslad future.

## Huvuddrag

- Nollkopiering av requestheaders: både fältnamn och värden är bytespann inom läsfönstret, kopieras inte till `String`. SIMD-skanning, RFC 9110 token-tabell och chunked-dekodning hämtas från `hio_http1` och delar samma säkerhetkärna med klienten.
- Strikt skydd mot requestsmyg: nekar samtidig förekomst av `Content-Length` och `Transfer-Encoding`, duplicerade längdvärden, obs-fold, kontrolltecken samt begränsar storlek och antal fält i requestheaders.
- Stödjer tomma request bodies samt request bodies med `Content-Length` eller `Transfer-Encoding: chunked`, alla avkodas enhetligt till `LocalBuf`.
- `H1Conn` kan antingen läsa in en request body till en `LocalBuf` eller producera den block för block. `Router`-sökvägen samlar in hela request bodyn innan distribution, så behandlingsfunktionen alltid får ett komplett innehåll.
- Svar stöder engångsbuffring och chunkad strömskjut, strömsändningshanteren är `ChunkTx`.
- Som standard är komprimering av svar aktiverad (`zstd` > `br` > `gzip`). Samma beslutslogik delas av HTTP/1.1, HTTP/2 och HTTP/3, kodare återanvänds per kärna, `Vary: Accept-Encoding` tillägs automatiskt, starka `ETag`-värden försvagas och strömmade svar skickas omedelbart.
- Som standard avkodas begärsbody med `Content-Encoding`, med en fönsterstorlek på 8 MiB och en dubbelgräns enligt `SrvCfg::max_body_len`. Fel returnerar `415`, `413` respektive `400`.
- `StreamBody::deferred` och `ChunkTx::write_head` möjliggör fördröjd utförning av responsheaders. Den synkrona `ChunkTx::release_head` avsedd för `Drop`-vakter, och de två kan tillsammans implementera en header-skreibarr i det överliggande lagret.
- Vid skrivfel på anslutningen stängs kanalen omedelbart och `ChunkTx`-sändning rapporterar då fel direkt. `ChunkTx::closed` kan spänna upp väntan på meddelande om att skrivsidan stängts, så att uppströmsuppgifter kan avbrytas i tid.
- Registrera ström-slutcallbacks via `StreamBody::on_done` och `Response::on_stream_done` för att ta emot slutstatus, antal skrivna bytes och `StreamOutcome` när strömmen slutförs normalt, avbryts av motparten eller råkar ut för ett skrivfel. Vid flera registreringar körs de i kedja i angiven ordning.
- Servern loggar anslutningsnivåhandskakning, tidsöverskridanden vid huvudanalys och protokollrelaterade fel vid ramindelning via loggmålet `hio_srv::conn`.
- Den generiska `Router` stöder `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` och `layer`.
- Valfri `tls`-feature, utför serverhandskakning baserad på `hio_tls`.
- Valfri `h2`-feature, tillhandahåller HTTP/2-server: HPACK, multiplexerade strömmar, flödeskontroll, `PRIORITY`-parsing, `PING`, `RST_STREAM` och `GOAWAY`.
- Valfri `h3`-feature, tillhandahåller HTTP/3-server baserad på `hio_quic`: RFC 9114-ramer, RFC 9204 QPACK, dubbel TCP- och UDP-stack på samma port samt `Alt-Svc`-upptäckt. När featuren inaktiveras kompileras ingen HTTP/3- eller QUIC-kod.
- TLS-anslutningar distribueras enligt ALPN. Klartextanslutningar utforskar först h2c-anslutningsprefixet, HTTP/1.1-förfrågningar kan skickas direkt till HTTP/1.1-parsern utan att vänta på prefixet.
- HTTP/2-strömsvar återanvänder `ChunkTx` och fördröjd headerbarr, med flödeskontrollbaserad backpressure. När motparten återställer en ström avbryts arbetslogiken omedelbart.
- Graceful nedstängning via Ctrl+C/SIGTERM-lås som tillhandahålls av `hio_signal::ShutdownFlag` och `watch_ctrl_c`, väntar på att pågående anslutningar avslutas inom ett tömningsfönster.

## Användning

Följande exempel motsvarar `examples/hello.rs`.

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

Denna crate tillhandahåller endast de explicita, mottagarstyrda `Server::on` och `Server::with_listener`. De implicita, körtidsbaserade `bind` och `with_ctrl_c` tillhandahålls av fasaden [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), för att undvika att protokollpaketet får ett omvänt beroende till fasaden.

## Gränssnitt

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`. `serve_h3` QUIC-endpoint och QPACK-tabellparametrar, anslutningsgränser och timeouts hämtas enhetligt från `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; installeras via `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; ett komprimeringsstrategilag på routningsnivå som kan skriva över komprimeringsinställningarna för ett delträd eller montera en statisk `CodecStack` bestående av anpassade `Codec`-objekt.
- `StreamBody`, `ChunkTx` och slutförandecallbacks: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; `header`, `set_cookie` och `set_status` kan fortfarande anropas innan fördröjda huvuden skickas. Vid strömmens slut skickas `StreamDone` och `StreamOutcome` till callbacken.
- `Layer` och `Service`: middleware-avtal, omsluter den inre tjänsten per värde.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: övre gränser för begäranshuvuden och begäransbody, persistenta anslutningar, tidsgräns per läsning, total budget för hela huvudet, fönster för tömning, `with_max_stream_limit` och `with_compress`; `with_head_timeout` ställer in `head_timeout`-budgeten för hela huvudet och begränsar separat TLS-handskakning, klartextdetektering för HTTP/2, prefacen efter handskakning samt tiden från första huvudbyten till ett komplett begäranshuvud. Även ett enskilt begäranshuvud i HTTP/3 omfattas av samma budget. Keep-alive-väntan på en etablerad anslutning begränsas fortfarande endast av `read_timeout`.
## Filstruktur

- `src/server.rs`: `Server`-bindning, lyssnande, graceful nedstängning och protokollfördelning.
- `src/router.rs`, `src/layer.rs`: generisk routing, metodmatchning och middleware-lager.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: gemensamma typer för begärandekontext, begärandenbody och HTTP-versioner m.fl.
- `src/compress.rs`, `src/compress_layer.rs`: komprimeringsbeslut, kodarpooler och strategilag på routningsnivå.
- `src/response.rs`, `src/write.rs`: buffrade respons, `StreamBody`, `ChunkTx` och skrivbarriärer för huvuden.
- `src/h1/`: HTTP/1.1-anslutningar och huvudvyer; ramgrammatik, fältuppdelning och chunkad avkodning kommer från `hio_http1`, medan `scan.rs` endast behåller server-specifika specialiseringar.
- `src/h2/`: HTTP/2-anslutningar och strömtabeller; `conn/` är uppdelat i distribution, ramar, livscykel, pumpning och tillstånd.
- `src/h3/`: HTTP/3-huvudvyer och skrivkorutiner.

## Komprimering

Funktionen `compress` är som standard aktiverad. För varje svar väljs en kodning från serverns preferensordning `zstd`, `br`, `gzip` baserat på `Accept-Encoding`. Svar som är mindre än `min_len`, redan kodade, räckviddsbaserade, har ett mediatyp som redan är komprimerat eller markerats med `no_compress` skickas i klartext. Så länge svaret ingår i innehållsval (inte inaktiverat, preferenslistan är inte tom, storleken når `min_len` och status samt mediatyp kan kodas) läggs `Vary: Accept-Encoding` till, oavsett om begäran deklarerar eller matchar någon av serverns stödda kodningar. Fältet skrivs inte för svar under `min_len`, med icke-kodbara mediatyper, med `no_compress` eller när `disabled()` används. Vid faktisk komprimering försvagas starka `ETag`-värden.

`CompressLayer` ändrar endast strategin för ett delträd: `CompressCfg::disabled()` inaktiverar komprimering och skickar inte längre `Vary: Accept-Encoding`, medan `min_len`, `pref_li` och kodningsparametrar skriver över serverns konfiguration. `with_stack` monterar en anpassad `CodecStack` som sköter val av motsvarande kodning samt buffert- och strömkodning, samtidigt som starka `ETag`-värden försvagas och svaret markeras. Om skrivpipelinen upptäcker befintlig kodning hoppas komprimeringen över och ingen dubbelkomprimering sker. Om klienten inte accepterar kodningen och svaret lämnas i klartext skrivs `Vary: Accept-Encoding` ändå. Eftersom status och huvuden fortfarande kan ändras innan fördröjda huvuden släpps, skickas anpassad kodning oförändrad: ingen `Content-Encoding` skrivs, ingen `Vary` skrivs och `ETag` försvagas inte.

Hela buffrade svar komprimeras i ett block. Om den komprimerade versionen inte är mindre än originalet återgår systemet till originaldata. För strömmade svar töms kanalen, kodaren flushas och innehållet skrivs ut omedelbart för varje mottagen del; små delar behöver inte vänta på att interna buffertar fylls. För fördröjda huvudströmmar slås delarna samman till ett block när sändarsidan helt har stängts, och en exakt `Content-Length` skrivs.

Bevärsbody med `Content-Encoding` avkodas innan den når `Ctx::body()`. Flerast två kodningslager tillåts och avkodas i omvänd ordning. Fönstret får inte överstiga 8 MiB och den avkodade utdatan får inte överstiga `SrvCfg::max_body_len`. Okända eller för djupt nästlade kodningar returnerar `415`, överskriden expansion returnerar `413` och skadade ramar returnerar `400`. Vid fel i HTTP/1.1 stängs anslutningen, medan HTTP/2 och HTTP/3 endast återställer den aktuella strömmen.

## TLS

När funktionen `tls` är aktiverad skickas `hio_tls::TlsAcceptor` till `Server::with_tls`. Om den inte är aktiverad inkluderas inga TLS-beroenden.

## HTTP/2

Aktivera funktionen `h2`. Standardbyggningen innehåller fortfarande endast HTTP/1.1, och inga ytterligare beroenden läggs till om funktionen inte är aktiverad.

TLS-anslutningar distribueras enligt ALPN: om `h2` förhandlas fram används en HTTP/2-anslutning, om `http/1.1` förhandlas fram eller ingen protokollförhandling sker används HTTP/1.1, och andra protokoll stängs direkt. Servern deklarerar listan över stödda protokoll med en inbyggd konstant:

```rust
// Rustls-serverkonfigurationen listar de ALPN-protokoll som denna tjänst stöder.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Klartextanslutningar detekterar HTTP/2:ans anslutningsprefix genom att jämföra byte för byte och stoppar vid första oenigheten. Därför behöver korta HTTP/1.1-begäranden inte vänta på efterföljande bytes utan skickas direkt till HTTP/1.1-parsern. De bytes som lästs under detekteringen spelas upp oförändrade till parsern.

När en hanteringsfunktion i en HTTP/2-begäran läser `Version::Http2` fortsätter den att använda samma uppsättning `Ctx`, `Router`, `Response`, `StreamBody` och `ChunkTx`. En buffrad respons kodas som en `HEADERS`-ram och `DATA`-ramar som begränsas av flödeskontroll. En strömmad respons följer dröjsättsbarriären för huvuden innan huvuden skickas och därefter delas varje datablock upp enligt mottagarens ramstorlek samt sändningsfönstren på både kopplings- och strömnivå. När mottagaren skickar `RST_STREAM` avbryts strömmen omedelbart och nästa anrop till `ChunkTx::send` på affärs sidan returnerar `StreamClosed`. `SrvCfg::with_max_stream_limit` anger den publicerade övre gränsen för parallella strömmar.

Vid avstängning skickar anslutningen en `GOAWAY` med det första avvisade strömningsnumret, avvisar nya strömmar och väntar till accepterade strömmar är slutförda; anslutningen stängs när strömtabellen är tömd eller när tömningsfönstret har löpt ut.

## HTTP/3

Aktivering av `h3`-egenskapen gör det möjligt att ansluta QUIC-överföring och HTTP/3-protokollstack; när den inte är aktiverad innehåller bygget ingen HTTP/3- eller QUIC-kod.

`Server::serve_h3` binder en UDP-sockel på samma adress som TCP-lyssnaren och driver båda överföringslagarna samtidigt. HTTP/1.1- och HTTP/2-anslutningar går via TCP, QUIC-anslutningar via UDP och konverteras till HTTP/3-begärringsströmmar. Båda överföringslagen delar samma `Router`, samma avstängningsomkopplare samt samma uppsättning `Ctx`, `Response`, `StreamBody` och `ChunkTx`: hanteringsfunktionen läser `Version::Http3` och övrigt beteende är helt identiskt med HTTP/1.1 och HTTP/2. Dröjsatta respunshuvuden och strömmade responskroppar följer samma skrivebarriär för huvuden och semsantik för avbrytning.

När någon av slingorna slutar stoppar `serve_h3` de övriga överföringarna och returnerar felet som orsakade avslutningen. Normal avstängning och slutförd QUIC-tömning returnerar `Ok`.

TLS-konfigurationen för QUIC måste ange `hio_h3::ALPN_H3`. När klienten får kännedom om ändpunkten via `Alt-Svc` ansluter den via UDP till samma port.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` och `Response::with_alt_svc` lägger till `Alt-Svc: h3=":PORT"; ma=86400` till HTTP/1.1-, HTTP/2- och HTTP/3-responser. Om responsen redan innehåller ett `alt-svc`-fält behålls det ursprungliga värdet, och om porten är 0 ignoreras det. Om en reverse proxy terminerar QUIC, räcker det att ange proxyns egen port.

När klienten skickar `STOP_SENDING` till en responsström vaknas HTTP/3-skrivercoroutinen omedelbart. Skrivercoroutinen kastas mottagarsidan av responskroppen, nästa anrop till `ChunkTx::send` på affärs sidan returnerar omedelbart `StreamClosed`, och strömmade RPC-generatorer behöver inte vänta på en begäran som aldrig kommer att slutföras.

Vid varm omstart bär QUIC-ändpunkten generation och kärnnummer i den serverutdelade DCID:en. eBPF-programmet för `SK_REUSEPORT` skickar korta huvudpaket från äldre generationer tillbaka till den sockel som håller deras nyckel, medan nya Initial-paket följer den aktuella generationen. När avstängningsomkopplaren utlöses skickar den gamla ändpunkten en `GOAWAY` med det första avvisade strömningsnumret, avvisar nya begäranden, fortsätter att servera alla accepterade strömmar och slutar när ändpunkten är tömd.
