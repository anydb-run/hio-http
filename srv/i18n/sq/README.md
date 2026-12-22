# hio_srv

Serveri HTTP i hio, i cili në mënyrë të parazgjedhur ofron HTTP/1.1 dhe mund të aktivizojë HTTP/2 dhe HTTP/3 përmes veçorive.

Kokat e kërkesave analizohen në vend brenda dritares së leximit, rrugëtimi dhe middleware-t bashkohen gjatë kompilimit në tipe të përgjithsuara, dhe përgjigjet mbështetin tamponimin njëherësh si dhe dërgimin rrjedhës. Çdo lidhje mbetet në bërthamën që e pranoi; në rrugën e kërkesës nuk ka `Arc`, kyçje, objekte `dyn` ose future të paketuar.

## Veçoritë kryesore

- Analizim i kokave të kërkesave pa kopjim: emrat e fushave dhe vlerat janë intervale bajtesh brenda dritares së leximit, pa u kopjuar si `String`; skanimi SIMD, tabela e token-eve RFC 9110 dhe dekodimi chunked vijnë nga `hio_http1`, duke ndarë me klientin të njëjtin bërthamë sigurie.
- Mbrojtje e rreptë kundër rrjedhjes së kërkesave: refuzohet bashkëekzistenca e `Content-Length` dhe `Transfer-Encoding`, gjatësitë e përsëritura, obs-fold, karakteret kontrolluese, si dhe vendosen kufizime për madhësinë e kokave të kërkesave dhe numrin e fushave.
- Mbështet trupa bosh të kërkesave, si edhe trupa me `Content-Length` ose `Transfer-Encoding: chunked`, të cilët dekodohen në mënyrë të unifikuar në `LocalBuf`.
- `H1Conn` mund ta lexojë trupin e kërkesës në një `LocalBuf` ose ta nxjerrë bllok pas blloku; rruga e `Router` e merr të gjithë trupin e kërkesës përpara shpërndarjes, kështu që funksioni i përpunimit merr gjithmonë përmbajtjen e plotë.
- Përgjigjet mbështetin tamponimin njëherësh si dhe dërgimin rrjedhës me blloqe; doreza për dërgimin rrjedhës është `ChunkTx`.
- Si parazgjedhje aktivizohet kompresimi i përgjigjeve (`zstd` > `br` > `gzip`); HTTP/1.1, HTTP/2 dhe HTTP/3 përdorin të njëjtin mekanizëm vendimmarrjeje, ripërdorin koduesit sipas bërthamave, plotësojnë automatikisht `Vary: Accept-Encoding`, dobësojnë `ETag`-et e forta dhe i dërgojnë menjëherë përgjigjet në rrjedhë.
- Si parazgjedhje dekodohet trupi i kërkesës me `Content-Encoding`, sipas një dritareje prej 8 MiB dhe kufirit të dyfishtë `SrvCfg::max_body_len`; në rast dështimi kthehen përkatësisht `415`, `413` ose `400`.
- `StreamBody::deferred` dhe `ChunkTx::write_head` mbështetin shtyrjen e dërgimit të kokave të përgjigjes; `ChunkTx::release_head` sinkron përdoret nga rregulluesi `Drop`, dhe të dyja mund të përdoren në nivelin e sipërm për të implementuar një barrierë shkruimi të kokave.
- Kur shkrimi në lidhje dështon, kanali mbyllet menjëherë dhe dërgimi me `ChunkTx` raporton menjëherë gabim; `ChunkTx::closed` mund të pezullohet në pritje të njoftimit për mbylljen e anës së shkrimit, për të anuluar në kohë detyrimet e rrjedhës së sipërme.
- Regjistrohen funksione kthimi për përfundimin e rrjedhës përmes `StreamBody::on_done` dhe `Response::on_stream_done`; kur rrjedha përfundon normalisht, ndërpritet nga ana tjetër ose ndodh një gabim shkrimi, pranohet gjendja përfundimtare, numri i byte-eve të shkruara dhe `StreamOutcome`; kur regjistrohen disa funksione, ato ekzekutohen zinxhirësisht sipas radhës.
- Shërbimi regjistron nëpërmjet objektivit `hio_srv::conn` në log përshëndetjet në nivel lidhjeje, skadencat e analizës së kokave dhe gabimet e fragmentimit të protokollit.
- `Router`-i i përgjithshëm mbështet `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` dhe `layer`.
- Veçoria opsionale `tls` përdor `hio_tls` për përfundimin e dorëzimit në anën e serverit.
- Veçoria opsionale `h2` ofron serverin HTTP/2: HPACK, rrjedha të multipleksuara, kontrolli i rrjedhës, analiza e `PRIORITY`, `PING`, `RST_STREAM` dhe `GOAWAY`.
- Veçoria opsionale `h3` ofron serverin HTTP/3 bazuar në `hio_quic`: kuadrot RFC 9114, QPACK RFC 9204, dëgjimi dyfishtë TCP dhe UDP në të njëjtin port, si dhe zbulimi `Alt-Svc`. Kur kjo veçori çaktivizohet, asnjë kod HTTP/3 ose QUIC nuk kompjilohet.
- Lidhjet TLS shpërndahen sipas ALPN; lidhjet me tekst të thjeshtë kontrollojnë fillimisht parafjalën e lidhjes h2c, ndërsa kërkesat HTTP/1.1 i dorëzohen analizuesit HTTP/1.1 pa pritur parafjalën.
- Përgjigjet rrjedhëse HTTP/2 vazhdojnë të përdorin `ChunkTx` dhe barrierën e shtyrë të kokave, me mbështetje për presionin e kundërt të kontrollit të rrjedhës; kur pala tjetër e rivendos rrjedhën, procesi në anën e biznesit ndërpritet menjëherë.
- Ndalimi elegant kryhet përmes bllokadës Ctrl+C/SIGTERM të ofruar nga `hio_signal::ShutdownFlag` dhe `watch_ctrl_c`, duke pritur që lidhjet në proces të përfundojnë brenda dritares së zbrazjes.

## Përdorimi

Shembulli i mëposhtëm përkon me `examples/hello.rs`.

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

Ky crate ofron vetëm `Server::on` dhe `Server::with_listener` të drejtuara nga pritja eksplite. Funksionet `bind` dhe `with_ctrl_c` që marrin në mënyrë implikite rrethin aktual të ekzekutimit ofrohen nga ndërfaqja [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), për të shmangur varësinë e kundërt të paketës së protokollit ndaj ndërfaqes.

## Interfaçat

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; parametrat e pikës përfundimtare QUIC dhe të tabelës QPACK për `serve_h3`, kufiri maksimal i lidhjeve dhe kohëzgjatjet e skadimit merren të gjitha nga `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; instalohet përmes `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; shtresë e strategjisë së kompresimit në nivel rute, që mund të mbivendosë konfigurimin e kompresimit për një nën-pemër ose të lidhet me një `CodecStack` statik të përbërë nga `Codec`-e të përshtatura.
- `StreamBody`, `ChunkTx` dhe funksionet e kthimit për përfundimin: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; para se të dërgohet koka e shtyrë, ende mund të thirren `header`, `set_cookie` dhe `set_status`; në përfundim të rrjedhës, funksionit të kthimit i përcillen `StreamDone` dhe `StreamOutcome`.
- `Layer` dhe `Service`: kontrata e middleware-t, e cila mbështjell shërbimin e brendshëm sipas vlerës.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: kufijtë e kokës dhe trupit të kërkesës, lidhjet e qëndrueshme, skadenca e leximit të vetëm, buxheti i përgjithshëm i kokës, dritarja e zbrazjes, `with_max_stream_limit` dhe `with_compress`; `with_head_timeout` cakton buxhetin e përgjithshëm `head_timeout`, duke kufizuar përkatërisht përshëndetjen TLS, zbulimin e HTTP/2 në tekst të thjeshtë, prefacen pas përshëndetjes dhe kohën nga biti i parë i kokës deri në kokën e plotë të kërkesës; edhe një kokë e vetme HTTP/3 i nënshtrohet të njëjtit buxhet; pritja e pushimit keep-alive në lidhjet e krijuara vazhdon të kufizohet vetëm nga `read_timeout`.
## Organizimi i skedarëve

- `src/server.rs`: lidhja e `Server`, dëgjimi, ndalimi elegant dhe shpërndarja e protokolleve.
- `src/router.rs`, `src/layer.rs`: rrugëtimi i përgjithshëm, përputhja e metodave dhe shtresat e middleware-t.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: konteksti i kërkesës, trupi i kërkesës dhe llojet e përbashkëta, siç është versioni HTTP.
- `src/compress.rs`, `src/compress_layer.rs`: vendimmarrja e kompresimit, grupi i koduesve dhe shtresa e strategjisë në nivel rute.
- `src/response.rs`, `src/write.rs`: përgjigjet e tamponuara, `StreamBody`, `ChunkTx` dhe pengesa e shkrimit të kryeve.
- `src/h1/`: lidhjet HTTP/1.1 dhe pamjet e kryeve; gramatika e kuadrove, ndarja e fushave dhe dekodimi i chunked vijnë nga `hio_http1`, ndërsa `scan.rs` ruan vetëm specializimin për serverin.
- `src/h2/`: lidhjet HTTP/2 dhe tabelat e rrjedhave; `conn/` ndahet sipas shpërndarjes, kuadrove, ciklit jetësor, pompës dhe gjendjes.
- `src/h3/`: pamjet e kryeve HTTP/3 dhe korutinat e shkrimit.

## Kompresimi

Tipari `compress` aktivizohet si parazgjedhje. Për çdo përgjigje, sipas `Accept-Encoding`, në shërbim negocohet një kodim nga preferencat `zstd`, `br`, `gzip`; përgjigjet më të vogla se `min_len`, ato tashmë të koduara, përgjigjet me diapazon, llojet e medias që janë tashmë në format të kompresuar dhe përgjigjet me shenjën `no_compress` mbeten në tekst të thjeshtë. Për sa kohë që përgjigja hyn në negociatën e përmbajtjes (nuk është çaktivizuar, tabela e preferencave nuk është e zbrazët, arrin `min_len` dhe statusi e lloji i medias mund të kodohen), ajo merr `Vary: Accept-Encoding`, pavarësisht nëse kërkesa e deklaron apo përputhet me ndonjë kodim të mbështetur nga shërbimi; përgjigjet më të vogla se `min_len`, llojet e medias të pakoduara, `no_compress` dhe `disabled()` nuk e shkruajnë këtë fushë. Gjatë kompresimit real, `ETag`-et e forta dobësohen.

`CompressLayer` ndryshon vetëm strategjinë e një nën-pemëre: `CompressCfg::disabled()` çaktivizon kompresimin dhe nuk dërgon më `Vary: Accept-Encoding`, ndërsa `min_len`, `pref_li` dhe parametrat e kodimit mbivendosen mbi konfigurimin e shërbimit. `with_stack` lidh një `CodecStack` të përshtatur, i cili negocion kodimin përkatës dhe e kodon vetë përgjigjet e tamponuara dhe në rrjedhë; njëkohësisht dobëson `ETag`-et e forta dhe i shenjon përgjigjet. Kur linja e shkrimit has tashmë një kodim, e anashkalon dhe nuk bën kompresim të dytë; nëse klienti nuk e pranon atë kodim dhe përgjigja mbetet në tekst të thjeshtë, prapë shkruhet `Vary: Accept-Encoding`. Kokat e shtyra mund të modifikojnë ende statusin dhe kokat përpara çlirimit, prandaj kodimi i përshtatur i transmeton ato pa ndryshim: nuk shkruhet `Content-Encoding`, nuk shkruhet `Vary` dhe `ETag`-et nuk dobësohen.

Përgjigjet e tamponuara kompresohen si bllok i plotë; nëse pas kompresimit nuk bëhen më të vogla, kthehet versioni origjinal. Përgjigjet në rrjedhë, me çdo bllok të marrë, zbrazin kanalin, nxjerrin koduesin dhe e shkruajnë menjëherë; fragmentet e vogla nuk duhet të presin plotësimin e tamponit të brendshëm; rrjedha me koka të shtyra kur ana e dërgimit e ka mbyllur plotësisht bashkohet në një bllok të vetëm dhe shkruhet `Content-Length` i saktë.

Trupi i kërkesës me `Content-Encoding` dekodohet përpara se të hyjë në `Ctx::body()`. Pranohen deri në dy shtresa dhe dekodohen në rend të përmbysur; dritarja e deklaruar nuk duhet të tejkalojë 8 MiB, ndërsa dalja e dekodimit nuk duhet të tejkalojë `SrvCfg::max_body_len`. Kodimet e panjohura ose me mbështjellje të tepërt kthejnë `415`, zgjerimi mbi kufirin kthen `413` dhe framat e dëmtuara kthejnë `400`; pas një gabimi në HTTP/1.1 lidhja mbyllet, ndërsa në HTTP/2 dhe HTTP/3 vetëm rrjedha aktuale resetting-ohet.

## TLS

Pas aktivizimit të veçorisë `tls`, `hio_tls::TlsAcceptor` i përcillet `Server::with_tls`. Kur nuk është aktivizuar, nuk futet asnjë varësi TLS.

## HTTP/2

Aktivizohet veçoria `h2`. Ndërtimi parazgjedhor përfshin ende vetëm HTTP/1.1; kur nuk aktivizohet, nuk shtohet asnjë varësi.

Lidhjet TLS shpërndahen sipas ALPN: nëse negociohet `h2`, hyhet në lidhjen HTTP/2; nëse negociohet `http/1.1` ose nuk negociohet asnjë protokoll, hyhet në HTTP/1.1; protokollet e tjera mbyllen menjëherë. Serveri përdor konstante të integruara për të deklaruar listën e protokolleve të mbështetura:

```rust
// Konfigurimi i serverit rustls rendit protokollet ALPN që mbështet ky shërbim.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Lidhjet në tekst të thjeshtë zbulojnë parafjalën e lidhjes HTTP/2 duke krahasuar bait pas bait dhe ndaluar te mospërputhja e parë, kështu që kërkesat e shkurtra HTTP/1.1 i kalohen parserit HTTP/1.1 pa pritur bait-et e mëvonshme; bait-et e lexuara gjatë zbulimit i rikthehen parserit të pandryshuar.

Funksionet e përpunimit lexojnë `Version::Http2` në kërkesat HTTP/2 dhe vazhdojnë të përdorin të njëjtat `Ctx`, `Router`, `Response`, `StreamBody` dhe `ChunkTx`. Përgjigjet e tamponuara kodifikohen si një kuadër `HEADERS` dhe kuadra `DATA` të kufizuara nga kontrolli i rrjedhës; përgjigjet rrjedhuese respektojnë pengesën e vonuar të kryeve përpara se të dërgohen, pastaj çdo bllok të dhënash ndahet sipas madhësisë së kuadrit të palës tjetër dhe dy niveleve të dritareve të dërgimit (lidhje dhe rrjedhë); kur pala tjetër dërgon `RST_STREAM`, rrjedha ndërpritet menjëherë dhe thirrja e radhës e `ChunkTx::send` nga ana e biznesit kthen `StreamClosed`. `SrvCfg::with_max_stream_limit` vendos kufirin e shpallur për numrin maksimal të rrjedhave njëkohësisht.

Gjatë ndalimit, lidhja dërgon një `GOAWAY` që përmban numrin e parë të rrjedhës së refuzuar, refuzon rrjedhat e reja dhe pret përfundimin e rrjedhave të pranuara; lidhja mbyllet pasi tabela e rrjedhave zbrazet ose skadon afati i zbrazjes.

## HTTP/3

Aktivizimi i veçorisë `h3` lejon lidhjen me transportin QUIC dhe grumbullin e protokollit HTTP/3; kur nuk aktivizohet, ndërtimi nuk përmban asnjë kod HTTP/3 ose QUIC.

`Server::serve_h3` lidh një soket UDP në të njëjtën adresë si dëgjuesi TCP dhe drejton njëkohësisht të dyja transportet. Lidhjet HTTP/1.1 dhe HTTP/2 shkojnë mbi TCP, ndërsa lidhjet QUIC shkojnë mbi UDP dhe shndërrohen në rrjedha kërkesash HTTP/3. Të dyja transportet ndajnë të njëjtin `Router`, të njëjtin komandë ndalimi dhe të njëjtat `Ctx`, `Response`, `StreamBody` dhe `ChunkTx`: funksioni i përpunimit lexon `Version::Http3` dhe sjellja tjetër është plotësisht e njëjtë me HTTP/1.1 dhe HTTP/2. Kryet e vonuara të përgjigjes dhe trupat rrjedhës të përgjigjeve ndjekin të njëjtat pengesa të shkrimit të kryeve dhe semantikën e anulimit.

Kur përfundon çdo cikël, `serve_h3` ndalon transportet e mbetura dhe kthen gabimin që shkaktoi përfundimin. Ndalimi normal dhe përfundimi i zbrazjes QUIC kthejnë `Ok`.

Konfigurimi TLS i QUIC duhet të përfshijë `hio_h3::ALPN_H3`. Pasi klienti mëson përfundim-pikën përmes `Alt-Svc`, lidhet me të njëjtën portë mbi UDP.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` dhe `Response::with_alt_svc` i shtojnë përgjigjeve HTTP/1.1, HTTP/2 dhe HTTP/3 `Alt-Svc: h3=":PORT"; ma=86400`. Nëse përgjigjja ka tashmë fushën `alt-svc`, ruhet vlera origjinale; kur porta është 0, shpërfillet. Nëse një proxy i përmbysur përfundon QUIC, mjafton të përcillet porta e vetë proxy-t.

Kur klienti dërgon `STOP_SENDING` për një rrjedhë përgjigjeje, korutina e shkrimit HTTP/3 zgjohet menjëherë. Korutina e shkrimit heq dorë nga ana marrëse e trupit të përgjigjes, ndërsa thirrja e radhës e `ChunkTx::send` nga ana e biznesit kthen menjëherë `StreamClosed`, kështu që gjeneratorët e RPC-ve rrjedhëse nuk duhet të presin një kërkesë që nuk do të përfundojë kurrë.

Gjatë rilansimit të nxehtë, pika e fundit QUIC përmban numrin e brezit dhe numrin e bërthamës në DCID-in që dërgon serveri. Programi eBPF `SK_REUSEPORT` i dërgon paketat me krye të shkurtra të brezit të vjetër përsëri te soketi që i zotëron çelësat e tyre, ndërsa paketat e reja Initial ndjekin brezin aktual. Pas aktivizimit të komandës së ndalimit, pika e fundit e vjetër dërgon `GOAWAY` me numrin e parë të rrjedhës së refuzuar, refuzon kërkesat e reja, vazhdon t'iu shërbejë të gjitha rrjedhave të pranuara dhe del pasi pika e fundit zbrazet.
