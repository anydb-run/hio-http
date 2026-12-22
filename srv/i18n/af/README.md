# hio_srv

hio se HTTP-bediener bied standaard HTTP/1.1, en kan deur kenmerke HTTP/2 en HTTP/3 inskakel.

Versoekkoppe word binne die leesvenster ter plekke ontleed; roetes en middelware word tydens kompilering tot generiese tipes gekombineer. Antwoorde ondersteun eenmalige buffering en stromende stuur. Elke verbinding bly op die kern wat dit aanvaar het; die versoekpad bevat geen `Arc`, slotte, `dyn`-objekte of ingepakte futures nie.

## Kernkenmerke

- Nul-kopie-versoekkopontleding: Veldname en waardes is albei byte-spanne binne die leesvenster en word nie na `String` gekopieer nie; SIMD-skandering, die RFC 9110-token-tabel en chunked-dekodering kom uit `hio_http1` en deel dieselfde veiligheidskern met die kliënt.
- Streng beskerming teen versoeksmokkery: `Content-Length` en `Transfer-Encoding` gelyktydig, herhaalde lengtes, obs-fold en beheerkarakters word verwerp, en die grootte en aantal versoekkoppe word beperk.
- Ondersteun leë versoekliggame, `Content-Length`- en `Transfer-Encoding: chunked`-versoekliggame, en dekoder hulle almal eenvormig na `LocalBuf`.
- `H1Conn` kan die versoekliggaam in 'n `LocalBuf` lees of dit blok vir blok lewer; die `Router`-pad versamel die volledige versoekliggaam voor verspreiding, sodat die verwerkingsfunksie altyd die volledige inhoud ontvang.
- Antwoorde ondersteun eenmalige buffering en geblokkeerde stromende stuur; die stromende stuurhandhawer is `ChunkTx`.
- Antwoordkompressie is standaard ingeskakel (`zstd` > `br` > `gzip`); HTTP/1.1, HTTP/2 en HTTP/3 deel dieselfde besluitnemingsstel, hergebruik kodeerders per kern, voeg outomaties `Vary: Accept-Encoding` by, verswak sterk `ETag` en stroom antwoorde onmiddellik uit.
- Die liggaam van versoeke met `Content-Encoding` word standaard ontkompresseer, met dubbele beperkings van 'n 8 MiB-venster en `SrvCfg::max_body_len`; mislukkings lewer onderskeidelik `415`, `413` of `400` terug.
- `StreamBody::deferred` en `ChunkTx::write_head` ondersteun uitgestelde uitspoeling van antwoordkoppe; die sinchroniese `ChunkTx::release_head` is vir `Drop`-wagters bedoel, en albei kan op 'n hoër vlak 'n skryfkopsperringspunt implementeer.
- Wanneer skryfwerk aan die verbinding misluk, word die kanaal onmiddellik gesluit; `ChunkTx` se versendings lewer dan 'n fout, en `ChunkTx::closed` kan op die sluitingskennisgewing van die skryfkant wag om opstroomtake betyds te kanselleer.
- Registreer terugroeie vir die einde van 'n stroom met `StreamBody::on_done` en `Response::on_stream_done`; wanneer die stroom normaal voltooi word, deur die teenkant gestaak word of 'n skryffout voorkom, ontvang jy die finale status, die aantal reeds geskrewe grepe en `StreamOutcome`. By meervoudige registrasies word die terugroeie in volgorde gekoppel en uitgevoer.
- Die bediener gebruik die `hio_srv::conn`-logdoelwit om verbindingvlak-handskakeling, oortyds by kop-ontleding en protokolfoute by raamdeling aan te teken.
- Die generiese `Router` ondersteun `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` en `layer`.
- Die opsionele `tls`-kenmerk voltooi die bedienerhanddruk met `hio_tls`.
- Die opsionele `h2`-kenmerk bied 'n HTTP/2-bediener: HPACK, veelvuldige hergebruikte strome, vloebestuuring, `PRIORITY`-ontleding, `PING`, `RST_STREAM` en `GOAWAY`.
- Die opsionele `h3`-kenmerk bied 'n HTTP/3-bediener op grond van `hio_quic`: RFC 9114-rame, RFC 9204 QPACK, dubbelstapel-luistering op dieselfde poort vir TCP en UDP, asook `Alt-Svc`-opsporing. Wanneer hierdie kenmerk uitgeskakel word, word geen HTTP/3- of QUIC-kode gekompileer nie.
- TLS-verbindings word volgens ALPN versprei; klaarteksverbindings soek eers na die h2c-verbindingstrek, en HTTP/1.1-versoeke kan sonder om op die trek te wag direk aan die HTTP/1.1-ontleder oorhandig word.
- HTTP/2-stromende antwoorde gebruik steeds `ChunkTx` en die uitgestelde kopsperringspunt, met vloebestuuring-terugdruk; wanneer die teenkant 'n stroom herstel, word die sakekant onmiddellik gestaak.
- Gebruik die Ctrl+C/SIGTERM-skuifslot wat deur `hio_signal::ShutdownFlag` en `watch_ctrl_c` verskaf word vir 'n netjiese afsluiting, terwyl wagende verbindings toegelaat word om binne die leegmaakvenster af te rond.

## Gebruik

Die volgende voorbeeld stem ooreen met `examples/hello.rs`.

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

Hierdie crate verskaf slegs die uitdruklike ontvangsgedrewe `Server::on` en `Server::with_listener`. Die implisiete huidige-tydlui `bind` en `with_ctrl_c` word deur die fasade [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md) verskaf, om omgekeerde afhanklikheid van protokolpakke op die fasade te voorkom.

## Interfeës

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; die QUIC-eindepunt en QPACK-tabelparameters van `serve_h3`, verbindingsskoppunt en uittye word unifiek van `SrvCfg` geneem.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; word deur `SrvCfg::with_compress` geïnstalleer.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; 'n kompressiestrategievlak op roetenvlak wat die kompressiekonfigurasie van 'n bepaalde subboom kan oorskry, of 'n statiese `CodecStack` wat uit pasgemaakte `Codec`-eenhede bestaan, daaraan kan koppel.
- `StreamBody`, `ChunkTx` en voltooiingsterugroeie: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; voordat die kop vertraag gestuur word, kan `header`, `set_cookie` en `set_status` steeds aangeroep word; wanneer die stroom eindig, word `StreamDone` en `StreamOutcome` aan die terugroeie oorgedra.
- `Layer` en `Service`: middleware-kontrak, per-waarde omwikkeling van die binnerste diens.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: boonste limiete vir versoekkoppe en -liggame, langdurige verbindings, oortyd vir 'n enkele leesoperasie, totale begroting vir koppe, leegmaakvenster, `with_max_stream_limit` en `with_compress`; `with_head_timeout` stel die totale begroting `head_timeout` in en beperk onderskeidelik TLS-handskakeling, klaringstekst-HTTP/2-opsporing, die preface ná handskakeling, asook die tyd vanaf die eerste kopgreep tot die volledige versoekkop; onder HTTP/3 word selfs 'n enkele versoekkop deur dieselfde begroting beperk. Keep-alive-wagtyd op reeds gevestigde verbindings word steeds slegs deur `read_timeout` beperk.
## Leginligs

- `src/server.rs`: `Server`-binding, luistering, elegante afsluiting en protokolbedeling.
- `src/router.rs`, `src/layer.rs`: generiese roetering, metode-ooreenkoms en middleware-laes.
- `src/ctx.rs`, `src/body.rs` en `src/http.rs`: algemene tipes soos versoekkonteks, versoekliggaam en HTTP-weergawes.
- `src/compress.rs`, `src/compress_layer.rs`: kompressiebesluitneming, kodeerderpoel en roetenvlak-strategievlak.
- `src/response.rs` en `src/write.rs`: gebufferde antwoorde, `StreamBody`, `ChunkTx` en die skryfhoofde-barrière.
- `src/h1/`: HTTP/1.1-verbindinge en kopbeskouings; die raamgrammatika, veldopsplitsing en chunked-ontleding kom van `hio_http1`, terwyl `scan.rs` slegs die bedienerspesialisering behou.
- `src/h2/`: HTTP/2-verbindinge en stroomtabelle; `conn/` word volgens toewysing, rame, lewensiklus, pomp en status opgesplits.
- `src/h3/`: HTTP/3-kopbeskouings en skryfkoroutines.

## Kompressie

Die `compress`-kenmerk is standaard ingeskakel. Vir elke antwoord word een kodeerdersoort uit die bediener se voorkeure `zstd`, `br` en `gzip` onderhandel volgens `Accept-Encoding`; antwoorde kleiner as `min_len`, reeds gekodeerde antwoorde, bereikantwoorde, mediatipes wat reeds gekompresseerde formate is, en antwoorde met die merker `no_compress` bly ongekompresseer. Solank 'n antwoord aan inhoudsonderhandeling deelneem (nie afgeskakel nie, die voorkeurlys nie leeg is nie, `min_len` bereik is, en die status en mediatype kodeerbaar is), word `Vary: Accept-Encoding` bygevoeg, ongeag of die versoek 'n ondersteunde kodeerder aangekondig of getref het. Antwoorde kleiner as `min_len`, onkodeerbare mediatipes, `no_compress` en `disabled()` voeg hierdie veld nie by nie. Tydens werklike kompressie word sterk `ETag`-waardes verswak.

`CompressLayer` verander slegs die strategie van 'n bepaalde subboom: `CompressCfg::disabled()` skakel kompressie af en stuur nie meer `Vary: Accept-Encoding` nie, terwyl `min_len`, `pref_li` en kodeerparameters die bedienerkonfigurasie oorskry. `with_stack` koppel 'n pasgemaakte `CodecStack` daaraan; dié laag onderhandel die ooreenstemmende kodeerdersoort en kodeer self die gebufferde en gestroomde antwoorde, terwyl sterk `ETag`-waardes verswak en die antwoord gemerk word. Wanneer die skryfpypleiding reeds 'n kodeerdersoort bespeur, word die proses oorgeslaan en word nie 'n tweede kompressie uitgevoer nie. As die kliënt die kodeerdersoort nie aanvaar nie en die antwoord ongekompresseer bly, word `Vary: Accept-Encoding` steeds geskryf. Voordat vertraagde koppe vrygestel word, kan die status en koppe steeds gewysig word; pasgemaakte kodeerders dra hulle dus ongewysig deur: `Content-Encoding` word nie geskryf nie, `Vary` word nie geskryf nie, en `ETag` word nie verswak nie.

Die hele antwoord word in 'n buffer gekompresseer; indien die gekompresseerde weergawe nie kleiner is nie, word die oorspronklike data teruggeplaas. By gestroomde antwoorde word die kanaal ná elke ontvangste blok uitgeleeg, die kodeerder uitgevoer en die data onmiddellik geskryf; klein blokkies hoef nie te wag totdat die interne blokbuffer vol is nie. Wanneer die stroom met vertraagde koppe aan die senderkant volledig gesluit is, word die data saamgevoeg tot 'n enkele blok en die presiese `Content-Length` geskryf.

Versoekliggame met `Content-Encoding` word ontkompresseer voordat hulle `Ctx::body()` bereik. Hoogstens twee vlakke word aanvaar en in omgekeerde volgorde ontkompresseer; die aangekondigde venster mag nie 8 MiB oorskry nie, en die ontkompresseerde uitvoer mag nie `SrvCfg::max_body_len` oorskry nie. Onbekende of oormatig geneste kodeerders lewer `415` terug; oorskryding van die limiet lewer `413` terug, en beskadigde rame lewer `400` terug. By HTTP/1.1 word die verbinding ná 'n fout gesluit, terwyl HTTP/2 en HTTP/3 slegs die huidige stroom herstel.

## TLS

Wanneer die `tls`-kenmerk geaktiveer word, word `hio_tls::TlsAcceptor` aan `Server::with_tls` deurgegee. Wanneer dit nie geaktiveer word nie, word geen TLS-afhanklikhede ingevoeg nie.

## HTTP/2

Aktiveer die `h2`-kenmerk. Die verstekbou sluit steeds slegs HTTP/1.1 in; wanneer dit nie geaktiveer word nie, word geen bykomende afhanklikhede ingevoeg nie.

TLS-verbindinge word volgens ALPN verdeel: as `h2` ooreengekom word, begin 'n HTTP/2-verbinding; as `http/1.1` ooreengekom word of geen protokol ooreengekom word nie, begin 'n HTTP/1.1-verbinding; ander protokolle word direk gesluit. Die bediener verklaar die lys van ondersteunde protokolle met ingeboude konstantes:

```rust
// Rustls-bedienerskonfigurasie lys die ALPN-protokolle wat hierdie diens ondersteun.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Onversleutelde verbindings sal die HTTP/2-verbindingsaanhef ondersoek, byte vir byte vergelyk en by die eerste ooreenstemmingsfout stop, daarom hoef kort HTTP/1.1-versoeke nie op volgende bytes te wag voordat hulle aan die HTTP/1.1-ontleder oorgedra word nie; bytes wat tydens die ondersoek gelees word, word letterlik aan daardie ontleder terugbesorg.

Wanneer die verwerkingsfunksie in 'n HTTP/2-versoek `Version::Http2` lees, word dieselfde stel `Ctx`, `Router`, `Response`, `StreamBody` en `ChunkTx` voortgebruik. Gebufferde antwoorde word gekodeer as een `HEADERS`-raam en `DATA`-rame wat deur stroombeheer beperk word; gestroomde antwoorde voldoen voor die hoofde verstuur word aan die vertraagde-hoofde-barrière, waarna elke datablok volgens die ontvangkant se raamgrootte en die verbindings- én stroomvlak se sendvensters opgesplits word. Wanneer die ontvangkant `RST_STREAM` stuur, word die stroom onmiddellik gestaak, en die volgende `ChunkTx::send` aan die toepassingskant gee `StreamClosed` terug. `SrvCfg::with_max_stream_limit` stel die maksimum aantal gelyktydige strome wat na buite aangekondig word.

Tydens afsluiting stuur die verbinding 'n `GOAWAY` met die eerste geweierde stroomnommer, weier nuwe strome en wag totdat reeds aanvaarde strome voltooi is; nadat die stroomtabel gewis of die leë-venster tydperk verstryk het, word die verbinding gesluit.

## HTTP/3

Aktiveer die `h3`-kenmerk om QUIC-oordrag en die HTTP/3-protokolstapel aan te sluit; wanneer dit nie geaktiveer word nie, sluit die bou geen HTTP/3- of QUIC-kode in nie.

`Server::serve_h3` bind 'n UDP-sokkel aan dieselfde adres as die TCP-luisteraar en dryf albei oordragte tegelyk. HTTP/1.1- en HTTP/2-verbindinge gebruik TCP, terwyl QUIC-verbindinge UDP gebruik en na HTTP/3-versoekstrome omskakel. Albei oordragte deel dieselfde `Router`, dieselfde afsluitingskakelaar en dieselfde stel `Ctx`, `Response`, `StreamBody` en `ChunkTx`: wanneer die verwerkingsfunksie `Version::Http3` lees, is die oorblywende gedrag presies dieselfde as dié van HTTP/1.1 en HTTP/2. Die vertraagde-antwoordhoofde en gestroomde-antwoordliggame gebruik steeds dieselfde skryfhoofde-barrière en kansellaseringsemantiek.

Wanneer enige lus eindig, stop `serve_h3` die oorblywende oordragte en gee die fout terug wat die einde veroorsaak het. Normale afsluiting en voltooiing van QUIC-ontleding gee `Ok` terug.

Die TLS-konfigurasie vir QUIC moet `hio_h3::ALPN_H3` lys. Nadat die kliënt die eindpunt deur `Alt-Svc` te wete gekom het, verbind dit met dieselfde poort oor UDP.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` en `Response::with_alt_svc` voeg `Alt-Svc: h3=":PORT"; ma=86400` by antwoorde vir HTTP/1.1, HTTP/2 en HTTP/3. As die antwoord reeds 'n `alt-svc`-veld het, word die oorspronklike waarde behou; wanneer die poort 0 is, word dit geïgnoreer. Indien 'n omgekeerde proxy QUIC beëindig, kan die poort van die proxy self deurgegee word.

Wanneer die kliënt `STOP_SENDING` vir 'n antwoordstroom stuur, word die HTTP/3-skryfkoroutine onmiddellik gewek. Die skryfkoroutine gooi die ontvangkant van die antwoordliggaam weg, en die volgende `ChunkTx::send` aan die toepassingskant gee onmiddellik `StreamClosed` terug, sodat die gestroomde RPC-aanvuller nie hoef te wag vir 'n versoek wat nooit sal voltooi nie.

Tydens 'n warmherbegin dra die QUIC-eindpunt die generasie- en kernnommer in die DCID wat deur die bediener uitgereik word. Die eBPF-`SK_REUSEPORT`-program stuur kortkop-pakkette van die ou generasie terug na die sokkel wat die toepaslike sleutel besit, terwyl nuwe Initial-pakkette die huidige generasie volg. Nadat die afsluitingskakelaar geaktiveer is, stuur die ou eindpunt 'n `GOAWAY` met die eerste geweierde stroomnommer, weier nuwe versoeke, bedien alle reeds aanvaarde strome voort en sluit af nadat die eindpunt leeg is.
