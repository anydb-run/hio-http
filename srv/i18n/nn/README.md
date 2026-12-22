# hio_srv

HTTP-tjenarsida i hio, som standard HTTP/1.1, og kan aktivere HTTP/2 og HTTP/3 via funksjonar.

Førespurnadshovudet blir analysert på staden innanfor lesevindauget, medan ruting og mellomvare blir kombinerte til ein generisk type under kompilering. Svar støttar både buffring i eitt steg og strøyming. Kvar tilkopling blir verande på kjernen som tok imot henne, og førespurnadsstien inneheld verken `Arc`, lås, `dyn`-objekt eller innpakka futures.

## Hovudtrekk

- Kopieringsfri analyse av førespurnadshovud: Både feltname og verdiar er byteintervall innanfor lesevindauget og blir ikkje kopierte til `String`. SIMD-skanning, token-tabellen frå RFC 9110 og chunka dekoding kjem frå `hio_http1` og deler same tryggleiksmodul med klienten.
- Strengt vern mot førespurnadssmuggling: Avviser samverknad mellom `Content-Length` og `Transfer-Encoding`, dupliserte lengder, obs-fold og kontrollteikn, og avgrensar storleiken på førespurnadshovudet og talet på felt.
- Støttar tomme førespurnadsbodyar, bodyar med `Content-Length` og bodyar med `Transfer-Encoding: chunked`, som alle blir dekoda til `LocalBuf`.
- `H1Conn` kan anten lese heile førespurnadsbodyen inn i ein `LocalBuf` eller levere han blokk for blokk. `Router`-stien samlar inn heile bodyen før distribusjon, slik at handteringsfunksjonen alltid får eit komplett innhald.
- Svar støttar både buffring i eitt steg og chunka strøyming. Handtaket for strøyming er `ChunkTx`.
- Som standard er responskomprimering aktivert (`zstd` > `br` > `gzip`), HTTP/1.1, HTTP/2 og HTTP/3 delar same avgjerdsregel, kodar blir delte mellom kjernar, `Vary: Accept-Encoding` blir automatisk lagt til, sterke `ETag`-ar blir svekte, og strømasvar blir flusha med ein gong.
- Som standard blir førespurnadskroppar med `Content-Encoding` dekoda, med eit vindauge på 8 MiB og den doble avgrensinga i `SrvCfg::max_body_len`; feil gir høvesvis `415`, `413` eller `400`.
- `StreamBody::deferred` og `ChunkTx::write_head` støttar forsinka sending av svarhovudet. Den synkrone `ChunkTx::release_head` er meint for bruk med `Drop`-vernarar, og dei to kan saman implementere ein sperre for sending av hovudet på eit høgare nivå.
- Når skriving til tilkoplinga mislukkast, blir kanalen straks stengd, sendinga i `ChunkTx` feilar umiddelbart, og `ChunkTx::closed` kan haldast i ventetilstand til melding om at skriveenden er stengd kjem, slik at oppgåver oppstrøms kan avbrytast i tide.
- Registrer straumslutningscallbackar med `StreamBody::on_done` og `Response::on_stream_done`; når straumen er ferdig, motparten bryt av, eller det kjem skrivefeil, mottak den endelege statusen, talet på skrive byte og `StreamOutcome`; ved fleire registreringar blir dei køyrde i rekkjefølgje.
- Tenaren loggar handskaking på tilkoplingsnivå, timeoutar ved hovudparing og feil i protokollramming via loggmålet `hio_srv::conn`.
- Den generiske `Router`-en støttar `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` og `layer`.
- Den valfrie `tls`-funksjonen utfører handskakinga på tjenarsida med `hio_tls`.
- Den valfrie `h2`-funksjonen tilbyr ein HTTP/2-tjenar med HPACK, fleirbrukarstrøymar, flytkontroll, analyse av `PRIORITY`, `PING`, `RST_STREAM` og `GOAWAY`.
- Den valfrie `h3`-funksjonen tilbyr ein HTTP/3-tjenar basert på `hio_quic`: rammar frå RFC 9114, QPACK frå RFC 9204, dobbelstavslytting på same port for TCP og UDP, og oppdaging via `Alt-Svc`. Dersom denne funksjonen er slått av, blir ingen HTTP/3- eller QUIC-kode kompilert.
- TLS-tilkoplingar blir distribuerte etter ALPN. Klarteksttilkoplingar undersøker først etter h2c-tilkoplingsprefikset, og HTTP/1.1-førespurnader kan sendast til HTTP/1.1-analyseraren utan å vente på prefikset.
- Strøymingssvar i HTTP/2 nyttar framleis `ChunkTx` og den forsinka hovudsperra, med mottrykk basert på flytkontroll. Når motparten avbryt ein strøym, blir handteringa på forretningsida stansa med ein gong.
- Den grasiøse nedstenginga blir handsama via sperra for Ctrl+C/SIGTERM som blir levert gjennom `hio_signal::ShutdownFlag` og `watch_ctrl_c`, medan pågåande tilkoplingar får avslutte innanfor tømmevindauget.

## Bruk

Dømet nedanfor svarar til `examples/hello.rs`.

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

Dette crate-et tilbyr berre dei eksplisitte, mottaksdrivne metodane `Server::on` og `Server::with_listener`. Dei implisitte metodane `bind` og `with_ctrl_c`, som hentar den noverande køyretida, blir tilbydde av grensesnittet [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), slik at protokollpakken ikkje får ein omvendt avhengnad til grensesnittet.

## Grensesnitt

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; QUIC-endepunktet og QPACK-tabellen for `serve_h3` tek grensene for tilkoplingar og timeoutar frå `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; blir installert med `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; eit komprimeringsstrategilag på rutenivå som kan overskrive komprimeringsinnstillingane for eit deltre eller ta imot ein statisk `CodecStack` samansett av tilpassa `Codec`-ar.
- `StreamBody`, `ChunkTx` og sluttkalloper: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; før forsinka hovud blir sendt, kan ein framleis kalle `header`, `set_cookie` og `set_status`; når straumen er ferdig, blir `StreamDone` og `StreamOutcome` leverast til callbacken.
- `Layer` og `Service`: mellomvarekontrakt som pakkar inn det indre tenestet med ein verdi.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: øvre grenser for førespurnadshovud og -kropp, langvarige tilkoplingar, timeout for kvar lesing, samla budsjett for heile hovudet, tømmevindauge, `with_max_stream_limit` og `with_compress`; `with_head_timeout` set `head_timeout`, det samla budsjettet for heile hovudet, som avgrensar TLS-handskaking, klårtekstdeteksjon for HTTP/2, prefaksen etter handskakinga og perioden frå første hovudbyte til heilt førespurnadshovud; eitt førespurnadshovud i HTTP/3 er òg underlagt same budsjett; keep-alive-ventetid på oppretta tilkoplingar er framleis berre avgrensa av `read_timeout`.
## Filoppbygging

- `src/server.rs`: binding av `Server`, lytting, grasiøs nedstenging og distribusjon mellom protokollar.
- `src/router.rs` og `src/layer.rs`: generisk ruting, metodeavstemming og mellomvarelager.
- `src/ctx.rs`, `src/body.rs` og `src/http.rs`: offentlege typar for førespurnadskontekst, førespurnadsinnhald og HTTP-versjon.
- `src/compress.rs`, `src/compress_layer.rs`: komprimeringsavgjerder, kodarpool og strategilag på rutenivå.
- `src/response.rs` og `src/write.rs`: buffera svar, `StreamBody`, `ChunkTx` og sperre for skriving av hovud.
- `src/h1/`: HTTP/1.1-tilkoplingar og oversyn over hovud; rammegrammatikk, feltoppdeling og chunked-dekoding kjem frå `hio_http1`, medan `scan.rs` berre inneheld serverespesifikk logikk.
- `src/h2/`: HTTP/2-tilkoplingar og straumtabellar; `conn/` er delt inn i distribusjon, rammehandsaming, livssyklus, pumpe og tilstand.
- `src/h3/`: HTTP/3-oversyn over hovud og skrivekorutinar.

## Komprimering

Funksjonen `compress` er aktivert som standard. For kvar respons blir det valt éi kodingsmetode mellom tenarpreferansane `zstd`, `br` og `gzip` ut frå `Accept-Encoding`; svar som er kortare enn `min_len`, allereie er kodete, er områdesvar, har eit medietypeformat som alt er komprimert, eller har merkinga `no_compress`, blir sende som klårtekst. Så lenge responsen går inn i innhaldsforhandlinga (ikkje deaktivert, preferanselisten er ikkje tom, storleiken når `min_len` og både status og medietype kan kodast), blir `Vary: Accept-Encoding` sendt uavhengig av om førespurnaden oppgjev eller treff ein koding tenaren støttar. Svar som er kortare enn `min_len`, har ikkje-kodbare medietypar, har `no_compress` eller er deaktiverte med `disabled()`, får ikkje dette feltet. Ved faktisk komprimering blir sterke `ETag`-ar svekte.

`CompressLayer` endrar berre strategien for eit deltre: `CompressCfg::disabled()` deaktiverer komprimering og sender ikkje lenger `Vary: Accept-Encoding`, medan `min_len`, `pref_li` og kodingsparametrane overskriv tenarinnstillingane. `with_stack` festar ein tilpassa `CodecStack`; dette laget forhandlar om kodinga og kodar både bufrerte og strømasvar sjølv, svekkar sterke `ETag`-ar og merkar responsen. Når skrivinga i rørsla ser at kodinga allereie finst, blir ho hoppa over, slik at det ikkje blir komprimert ein gong til. Dersom klienten ikkje godtek kodinga og svaret blir halden som klårtekst, blir `Vary: Accept-Encoding` likevel sendt. Hovud som er sende med forseinking kan framleis endre status og hovud før dei blir frigjevne, og tilpassa kodingar blir difor sende gjennom uendra: ingen `Content-Encoding`, ingen `Vary`, ingen svekking av `ETag`.

Heile bufrerte svar blir komprimerte i eitt stykke; dersom den komprimerte utgåva ikkje er mindre, blir originalteksten brukt i staden. For strømasvar blir kanalen tømd, kodaren flusha og utdataa skrivne med ein gong kvar gong det kjem ein ny blokk; små delblokkar treng ikkje vente på at den interne bufferten blir full. Når sendinga av hovudet med forseinking er heilt stengd på sendarsida, blir delane slått saman til éin blokk, og ein presis `Content-Length` blir skriven.

Førespurnadskroppar med `Content-Encoding` blir dekoda før dei kjem inn i `Ctx::body()`. Det blir tillate høgst to lag, som blir dekoda i omvendt rekkjefølgje. Det oppgjevne vindauget kan vere høgst 8 MiB, og den dekoda utgåva kan ikkje overstige `SrvCfg::max_body_len`. Ukjende kodingar eller for mykje nøsting gir `415`, utpakking som overskrir grensa gir `413`, og skadde rammer gir `400`; ved feil i HTTP/1.1 blir tilkoplinga stengd, medan HTTP/2 og HTTP/3 berre nullstiller den aktuelle straumen.

## TLS

Når funksjonalitetsflagget `tls` er aktivert, sendest `hio_tls::TlsAcceptor` til `Server::with_tls`. Dersom det ikkje er aktivert, blir ikkje TLS-avhengnaden teken med.

## HTTP/2

Aktivér funksjonalitetsflagget `h2`. Standardbyggjing omfattar framleis berre HTTP/1.1, og når flagget ikkje er aktivert, blir ingen nye avhengnader lagde til.

TLS-tilkoplingar blir distribuerte etter ALPN: Dersom `h2` blir forhandla, går tilkoplinga over til HTTP/2; dersom `http/1.1` blir forhandla eller ingen protokoll blir forhandla, går ho over til HTTP/1.1. Andre protokollar blir lukka direkte. Tenaren bruker innebygde konstantar til å deklarere lista over støtta protokollar:

```rust
// Serverkonfigurasjonen for rustls listar ALPN-protokollane som denne tenaren støttar.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Klarteksttilkoplingar sonderar HTTP/2-tilkoplingsprefikset ved å samanlikne byte for byte og stansar ved det første byteet som ikkje samsvarar. Difor treng korte HTTP/1.1-førespurnader ikkje vente på seinare byte før dei blir sende til HTTP/1.1-parseren. Bytea som blir lese under sonderinga, blir spelte tilbake uendra til parseren.

Når handteringsfunksjonen les `Version::Http2` i ei HTTP/2-førespurnad, blir den same `Ctx`, `Router`, `Response`, `StreamBody` og `ChunkTx` vidarebrukte. Buffera svar blir kodet som éin `HEADERS`-ramme og `DATA`-rammer som er underlagde straumkontroll. For straumvisa svar blir sperra for forseinka hovud respektert før hovudet blir sendt; deretter blir kvar datablokk delt etter rammestorleiken til motparten og utsendingvindauge på både tilkoplings- og straumnivå. Dersom motparten sender `RST_STREAM`, blir straumen avbroten med ein gong, og neste `ChunkTx::send` frå forretningslogikken returnerer `StreamClosed`. `SrvCfg::with_max_stream_limit` fastset den maksimale samtidige straumgrensa som blir kunngjord utad.

Ved nedstenging sender tilkoplinga ein `GOAWAY` som inneheld nummeret til den første avviste straumen, nektar nye straumar og ventar på at dei allereie godtekne straumane blir ferdige. Tilkoplinga blir lukka når straumtabellen er tømd, eller når tømningsvindauge har gått ut.

## HTTP/3

Aktivér funksjonalitetsflagget `h3` for å kople til QUIC-overføring og HTTP/3-protokollstabelen. Når det ikkje er aktivert, omfattar byggjinga ikkje noko HTTP/3- eller QUIC-kode.

`Server::serve_h3` binder ein UDP-socket til same adresse som TCP-lytteren og driv begge overføringstypane samstundes. HTTP/1.1- og HTTP/2-tilkoplingar går over TCP, medan QUIC-tilkoplingar går over UDP og blir omforma til HTTP/3-førespurnadsstraumar. Dei to overføringstypane deler den same `Router`, den same nedstengingsbrytaren og den same `Ctx`, `Response`, `StreamBody` og `ChunkTx`: Når handteringsfunksjonen les `Version::Http3`, er resten av åtferda heilt identisk med HTTP/1.1 og HTTP/2. Forsinka svarhovud og straumvisa svarinnhald nyttar framleis den same sperra for skriving av hovud og den same semantikken for avbrot.

Når ein av løkkene blir avslutta, stansar `serve_h3` dei andre overføringane og returnerer feilen som førte til avslutninga. Normal nedstenging og fullført tøming av QUIC returnerer `Ok`.

TLS-konfigurasjonen for QUIC må innehalde `hio_h3::ALPN_H3`. Når klienten har fått vite om endepunktet via `Alt-Svc`, opnar han ein UDP-tilkopling til same port.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` og `Response::with_alt_svc` legg `Alt-Svc: h3=":PORT"; ma=86400` til HTTP/1.1-, HTTP/2- og HTTP/3-svar. Dersom svaret allereie har eit `alt-svc`-felt, blir den opphavlege verdien halden fast. Dersom porten er 0, blir feltet ignorert. Dersom ein omvendt proxy avsluttar QUIC, kan ein berre sende inn porten til proxyen.

Når klienten sender `STOP_SENDING` til ein svarstraum, blir HTTP/3-skrivekorutinen vekt med ein gong. Skrivekorutinen kastar mottakaren av svarinnhaldet, og neste `ChunkTx::send` frå forretningslogikken returnerer straks `StreamClosed`. Dermed treng ikkje generatoren for straumvisa RPC-ar vente på ei førespurnad som aldri blir ferdig.

Under ein varm omstart inneheld DCID-en som tenaren sender, generasjonsnummer og kjerne-ID. eBPF-programmet `SK_REUSEPORT` sender datapakkar med korte hovud frå den gamle generasjonen tilbake til den socketen som eig nøkkelen deira, medan nye Initial-pakkar følgjer den gjeldande generasjonen. Når nedstengingsbrytaren blir utløyst, sender det gamle endepunktet ein `GOAWAY` med nummeret til den første avviste straumen, nektar nye førespurnader og held fram med å betjene alle allereie godtekne straumar. Når endepunktet er tømt, avsluttar det.
