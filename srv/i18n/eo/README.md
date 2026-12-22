# hio_srv

HTTP-servo de hio, kiu defaŭlte provizas HTTP/1.1 kaj kiu per trajtoj ebligas HTTP/2 kaj HTTP/3.

Petkapoj estas parsataj surloke ene de la legadfenestro; rutado kaj mezprogramoj estas en kompiltampo kunmetitaj al ĝenerala tipo; respondoj subtenas unufojan buferadon kaj fluigan sendadon. Ĉiu konekto restas sur la kerno, kiu ĝin akceptis; en la petvojo ne troviĝas `Arc`, ŝlosiloj, `dyn`-objektoj nek enmetitaj future-oj.

## Ĉefaj trajtoj

- Nulkopieca petkapa parsado: kampnomoj kaj valoroj estas bajtaj intervaloj ene de la legadfenestro, ne kopiataj al `String`; SIMD-skanado, RFC 9110 token-tabelo kaj chunked-malkodigo venas de `hio_http1` kaj estas komunalaj al la kliento per la sama sekureca kerno.
- Strega malpermeso de petkontrabando: oni rifuzas samtempan aperon de `Content-Length` kaj `Transfer-Encoding`, duoblan longon, obs-fold kaj kontrolsignojn, kaj limigas la grandecon kaj kamponombron de la petkapo.
- Subteno de malplena petkorpao, petkorpo per `Content-Length` kaj petkorpo per `Transfer-Encoding: chunked`; ĉiuj estas unuece malkoditaj al `LocalBuf`.
- `H1Conn` povas legi la petkorpaeon en unu `LocalBuf` aŭ produkti ĝin bloko post bloko; la `Router`-vojo kolektas la tutan petkorpaeon antaŭ distribuo, do la traktadafunkcio ĉiam ricevas kompletan enhavon.
- Respondoj subtenas unufojan buferadon kaj fragmentan fluigan sendadon; la fluiga senda poigo estas `ChunkTx`.
- Defaŭlte ŝaltita responda kunpremado (`zstd` > `br` > `gzip`); HTTP/1.1, HTTP/2 kaj HTTP/3 dividas la saman decidan ensemblon, kodiloj estas reuzataj laŭ kerno, aŭtomate aldonita `Vary: Accept-Encoding`, malfortigita forta `ETag`, fluaj respondoj tuj elŝutitaj.
- Defaŭlte malkodas petkorpojn kun `Content-Encoding`, kun duobla limo de 8 MiB-vindozo kaj `SrvCfg::max_body_len`; fiaskoj redonas respektive `415`, `413` aŭ `400`.
- `StreamBody::deferred` kaj `ChunkTx::write_head` subtenas prokrastitan sendadon de respondkapoj; la sinkrona `ChunkTx::release_head` estas uzata de `Drop`-gardisto; ambaŭ permesas realigi skrib-baron por kapoj en la supera tavolo.
- Kiam skribo al konekto malsukcesas, la kanalo estas tuj fermita; sendado per `ChunkTx` tuj raportas eraron; `ChunkTx::closed` povas suspendi atendon je la sciigo de fermo de la skribanto por ĝustatempe nuligi suprajn taskojn.
- Per `StreamBody::on_done` kaj `Response::on_stream_done` oni registras revenokriojn je fino de fluo; kiam la fluo normale finiĝas, la kontroparto ĝin interrompas, aŭ okazas skriba eraro, oni ricevas la finan staton, la nombron de skribitaj bajtoj kaj `StreamOutcome`; ĉe plurfoja registado ili estas plenumataj sinsekve en ĉeno.
- La servilo per la logcelo `hio_srv::conn` registras konektajn interkonsentojn, kap-analiziajn trotempojn kaj protokolejn kadro-erarojn.
- La ĝenerala `Router` subtenas `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` kaj `layer`.
- Opcia trajto `tls`, kiu per `hio_tls` plenumas la servan manŝakadon.
- Opcia trajto `h2`, kiu provizas HTTP/2-serveron: HPACK, multŝarĝaj fluoj, trafikkontrolo, `PRIORITY`-parsado, `PING`, `RST_STREAM` kaj `GOAWAY`.
- Opcia trajto `h3`, kiu per `hio_quic` provizas HTTP/3-serveron: RFC 9114 kadraroj, RFC 9204 QPACK, duobla TCP- kaj UDP-staka aŭskultado sur la sama haveno, kaj `Alt-Svc`-malkovro. Se tiu trajto estas malŝaltita, neniu kodo pri HTTP/3 aŭ QUIC estas kompilita.
- TLS-konektoj estas distribuitaj laŭ ALPN; senkriptitaj konektoj unue detektas la h2c-konektan antaŭparolon, kaj HTTP/1.1-petoj povas esti transdonitaj al la HTTP/1.1-parsilo sen atendi la antaŭparolon.
- HTTP/2-fluigaj respondoj plu uzas `ChunkTx` kaj la prokrastitan kapbaron, kun kontraŭpremo pro trafikkontrolo; kiam la alia flanko nuligas fluon, la komerca flanko estas tuj interrompita.
- Per la Ctrl+C/SIGTERM-Ŝlosiloj provizitaj de `hio_signal::ShutdownFlag` kaj `watch_ctrl_c`, oni povas elegante haltigi la servon, atendante ke la daŭrantaj konektoj finiĝu ene de la malpleniga fenestro.

## Uzado

La jena ekzemplo respondas al `examples/hello.rs`.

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

Ĉi tiu crateo provizas nur la eksplicite ricev-drajvitajn `Server::on` kaj `Server::with_listener`. La implicitaj `bind` kaj `with_ctrl_c`, kiuj prenas la nunan rultempon, estas provizitaj de la fasado [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), por eviti inversan dependon de la protokola pakaĵo al la fasado.

## Interfacoj

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; la QUIC-finaĵo kaj la QPACK-tabelo por `serve_h3` havas proprajn parametrojn, dum la konekta supro kaj tempolimoj estas unuece prenitaj el `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; instaliĝas per `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; kunprema strategiotavolo sur ruta nivelo, kiu povas superregi la kunpreman agordon de subarbo aŭ aldoni statikan `CodecStack` konsistantan el propraj `Codec`-oj.
- `StreamBody`, `ChunkTx` kaj finrevenokrioj: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; antaŭ ol prokrasti la kapon, oni ankoraŭ povas voki `header`, `set_cookie` kaj `set_status`; je fino de la fluo al la revenokrio estas transdonataj `StreamDone` kaj `StreamOutcome`.
- `Layer` kaj `Service`: kontrakto de mezprogramoj, kiuj laŭvalore envuŝas la internan servon.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: supraj limoj por petkapoj kaj petkorpoj, longaj konektoj, trotempo por unufoja legado, tuta budĵeto por ĉiuj kapoj, malpleniga vindozo, `with_max_stream_limit` kaj `with_compress`; `with_head_timeout` agordas `head_timeout`, la tutan budĵeton por kapoj, kiu aparte limigas TLS-interkonsenton, klaraĵan HTTP/2-detekton, la preface post interkonsento, kaj la tempon de la unua kap-bajto ĝis la kompleta petkapo; unu petkapo en HTTP/3 ankaŭ estas submetita al la sama budĵeto; senmova atendado de keep-alive sur jam establita konekto restas limigita nur de `read_timeout`.
## Dosieraranĝo

- `src/server.rs`: ligado de `Server`, aŭskultado, eleganta haltigo kaj protokola distribuo.
- `src/router.rs`, `src/layer.rs`: ĝenerala rutado, metoda kongruo kaj mezprogramaj tavoloj.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: komunaj tipoj kiel la petkonteksto, la petkorpo kaj la HTTP-versio.
- `src/compress.rs`, `src/compress_layer.rs`: kunpremaj decidoj, kodila baseno kaj kunprema strategiotavolo sur ruta nivelo.
- `src/response.rs`, `src/write.rs`: buferitaj respondoj, `StreamBody`, `ChunkTx` kaj la barilo por skribado de kaponoj.
- `src/h1/`: HTTP/1.1-konektoj kaj kaponvidoj; la gramatiko de kadrigado, la disdivido de kampoj kaj la chunked-malkodigo devenas de `hio_http1`, dum `scan.rs` konservas nur la servilajn specialaĵojn.
- `src/h2/`: HTTP/2-konektoj kaj fluotabloj; `conn/` estas dividita laŭ asignado, kadroj, vivociklo, pumpado kaj stato.
- `src/h3/`: HTTP/3-kaponvidoj kaj skribaj korutinoj.

## Kunpremado

La eco `compress` estas defaŭlte ŝaltita. Por ĉiu respondo, laŭ `Accept-Encoding` oni interkonsentas unu kodon el la servilaj preferoj `zstd`, `br`, `gzip`; respondoj pli malgrandaj ol `min_len`, jam koditaj respondoj, intervalaj respondoj, mediaj tipoj jam en kunpremita formato kaj respondoj markitaj per `no_compress` restas senkodatitaj. Se respondo eniras enhavinterkonsenton (ne estas malŝaltita, la prefera listo ne estas malplena, atingas `min_len`, kaj stato kaj media tipo estas kodigeblaj), ĝi ricevas `Vary: Accept-Encoding` sendepende de tio ĉu la peto deklaris aŭ trafis kodon subtenatan de la servilo; respondoj pli malgrandaj ol `min_len`, nekodigeblaj mediaj tipoj, `no_compress` kaj `disabled()` ne skribas tiun kampon. Dum reala kunpremado fortaj `ETag`-oj estas malfortigitaj.

`CompressLayer` ŝanĝas nur la strategion de certa subarbo: `CompressCfg::disabled()` malŝaltas kunpremadon kaj ne plu sendas `Vary: Accept-Encoding`, dum `min_len`, `pref_li` kaj kodaj parametroj superregas la servilan agordon. `with_stack` aldonas propra `CodecStack`; tiu tavolo interkonsentas la respondan kodon kaj mem kodas buferitajn kaj fluajn respondojn, samtempe malfortigante fortajn `ETag`-ojn kaj markante la respondon; kiam la skriba paŝtejo trovas jam ekzistantan kodon, ĝin preterlasas sen dua kunpremado; se la kliento ne akceptas tiun kodon kaj la respondo restas senkodatita, `Vary: Accept-Encoding` tamen estas skribata. Antaŭ ol liberigi prokrastitan kapon, oni ankoraŭ povas ŝanĝi staton kaj kapojn, tial propraj kodiloj ĝin lasas senŝanĝe: ne skribi `Content-Encoding`, ne skribi `Vary`, ne malfortigi `ETag`.

Buferitaj respondoj estas kunpremitaj kiel unu bloko; se la kunpremita versio ne estas pli malgranda, la originalo estas redonata. Ĉe fluaj respondoj, post ricevo de ĉiu bloko la kanalo estas tuj malplenigita, la kodilo estas elŝutita kaj la rezulto tuj skribata; malgrandaj fragmentoj ne devas atendi ĝis interne plena bloko-bufro. Kiam la sendanta flanko jam tute fermis la fluon de prokrastitaj kapoj, ĉio estas kunigita en unu blokon kaj skribata kun preciza `Content-Length`.

Petkorpoj kun `Content-Encoding` estas malkodatantaj antaŭ ol eniri `Ctx::body()`. Maksimume du tavoloj estas akceptataj kaj malkodatantaj inverse; la deklarita vindozo ne superu 8 MiB, kaj la malkodita eliro ne superu `SrvCfg::max_body_len`. Nekonataj aŭ tro profunde nestitaj kodoj redonas `415`, troa etendo redonas `413`, difektitaj kadroj redonas `400`; ĉe eraro en HTTP/1.1 la konekto estas fermita, dum en HTTP/2 kaj HTTP/3 nur la nuna fluo estas resetata.

## TLS

Kiam la trajto `tls` estas aktivigita, pasigu `hio_tls::TlsAcceptor` al `Server::with_tls`. Se ne aktivigita, neniuj TLS-dependaĵoj estas aldonitaj.

## HTTP/2

Aktivigu la trajton `h2`. La defaŭlta konstruo enhavas nur HTTP/1.1; se ne aktivigita, neniu dependaĵo estas aldonita.

TLS-konektoj estas distribuataj laŭ ALPN: interkonsento pri `h2` kondukas al HTTP/2-konekto, interkonsento pri `http/1.1` aŭ foresto de interkonsentita protokolo kondukas al HTTP/1.1, kaj aliaj protokoloj estas tuj fermitaj. La servilo deklaras la liston de subtenataj protokoloj per enkonstruitaj konstantoj:

```rust
// La servila agordo de rustls listigas la ALPN-protokolojn subtenatajn de ĉi tiu servilo.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Klartekstaj konektoj detektas la HTTP/2-konektan antaŭparolon, komparante ĝin bajteto post bajteto kaj haltante ĉe la unua nekoinkida punkto. Tial mallongaj HTTP/1.1-petoj povas esti tuj transdonitaj al la HTTP/1.1-analizilo sen atendado de pliaj bajtoj; la bajtoj legitaj dum la detektado estas senŝanĝe resendataj al tiu analizilo.

Kiam traktanto legas `Version::Http2` en HTTP/2-peto, ĝi plu uzas la samajn `Ctx`, `Router`, `Response`, `StreamBody` kaj `ChunkTx`. Buferita respondo estas kodita kiel unu `HEADERS`-kadro kaj `DATA`-kadroj submetitaj al fluokontrolo; ĉe fluanta respondo, antaŭ la sendado de la kaponoj estas observata la barilo por prokrastitaj kaponoj, kaj poste ĉiu datumbloko estas dividita laŭ la kadrogrando de la kontraŭflanka parto kaj la sendfenestroj de la konekto kaj la fluo. Kiam la kontraŭflanka parto sendas `RST_STREAM`, la fluo estas tuj interrompita, kaj la sekva `ChunkTx::send` de la aplikflanko returnas `StreamClosed`. `SrvCfg::with_max_stream_limit` difinas la publikigitan supran limon de samtempaj fluoj.

Dum malŝalto, la konekto sendas `GOAWAY` kun la unua rifuzata fluonumero, rifuzas novajn fluojn kaj atendas, ke la jam akceptitaj fluoj finiĝu. Post kiam la fluotablo estas malplenigita aŭ la malpleniga fenestro eksvalidiĝas, la konekto estas fermita.

## HTTP/3

Aktivigante la trajton `h3`, oni povas konektiĝi al la QUIC-transporto kaj la HTTP/3-protokola stako; sen aktivigo, la konstruaĵo ne enhavas ian ajn kodon pri HTTP/3 aŭ QUIC.

`Server::serve_h3` ligas UDP-socketon al la sama adreso kiel la TCP-aŭskultilo kaj samtempe funkciigas ambaŭ transportojn. HTTP/1.1- kaj HTTP/2-konektoj uzas TCP, dum QUIC-konektoj uzas UDP kaj estas konvertataj en HTTP/3-petfluojn. La du transportoj dividas la saman `Router`, la saman malŝaltŝaltilon kaj la samajn `Ctx`, `Response`, `StreamBody` kaj `ChunkTx`: kiam traktanto legas `Version::Http3`, la cetera agado estas tute identa al tiu de HTTP/1.1 kaj HTTP/2. La prokrastita responda kapo kaj la fluanta responda korpo plu uzas la saman barilon por skribado de kaponoj kaj la saman semantikon de nuligo.

Kiam iu ajn ciklo finiĝas, `serve_h3` haltigas la ceterajn transportojn kaj returnas la eraron, kiu kaŭzis la finon. Normala malŝalto kaj plena malplenigo de QUIC returnas `Ok`.

La TLS-agordo de QUIC devas listigi `hio_h3::ALPN_H3`. Post kiam kliento ekscias la finpunkton per `Alt-Svc`, ĝi konektiĝas al la sama haveno per UDP.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` kaj `Response::with_alt_svc` aldonas `Alt-Svc: h3=":PORT"; ma=86400` al respondoj de HTTP/1.1, HTTP/2 kaj HTTP/3. Se respondo jam havas kampon `alt-svc`, ĝia origina valoro estas konservata; se la haveno estas 0, la parametro estas ignorata. Se inversa prokurilo finas QUIC, sufiĉas transdoni la havenon de la prokurilo mem.

Kiam kliento sendas `STOP_SENDING` al responda fluo, la HTTP/3-skriba korutino estas tuj vektita. La skriba korutino forĵetas la ricevanton de la responda korpo, kaj la sekva `ChunkTx::send` de la aplikflanko tuj returnas `StreamClosed`, tiel ke la generilo de fluaj RPC-oj ne devas atendi peton, kiu neniam finiĝos.

Dum varma restartigo, la QUIC-finpunkto inkluzivas generacion kaj kernonumeron en la DCID sendita de la servilo. La eBPF-programo `SK_REUSEPORT` resendas datumpaketojn kun mallongaj kaponoj de la malnova generacio al la socketo posedanta ilian ŝlosilon, dum novaj Initial-paketoj sekvas la nunan generacion. Post aktivigo de la malŝaltŝaltilo, la malnova finpunkto sendas `GOAWAY` kun la unua rifuzata fluonumero, rifuzas novajn petojn kaj plu servas ĉiujn jam akceptitajn fluojn; post kiam la finpunkto malpleniĝas, ĝi eliras.
