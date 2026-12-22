# hio_srv

Servera HTTP ya hio bi awayê bingehîn HTTP/1.1 pêşkêş dike û bi taybetmendiyan dikare HTTP/2 û HTTP/3 çalak bike.

Sernavên daxwazê di pencereya xwendinê de li cihê xwe tên şîrovekirin; rêç û middleware di dema kompîlasyonê de tên yekxistin û tîpa generîk pêk tînin; bersiv hem tamponkirina yekcarî hem jî şandina herikbar piştgirî dike. Her girêdan li ser wê navokê dimîne ku wê qebûl kiriye, û di rêya daxwazê de `Arc`, kilît, objeya `dyn` an jî future-a pakêtkirî tune ne.

## Taybetmendiyên bingehîn

- Şîrovekirina sernavên daxwazê bêyî kopîkirin: navên qadan û nirx tenê navberên byteyan ên di pencereya xwendinê de ne û wek `String` nayên kopîkirin; skanîna SIMD, tabloya tokenan a RFC 9110 û şîfrekirina chunked ji `hio_http1` tên, û bi client re heman bingeha ewlekarî parve dikin.
- Parastina hişk li dijî veqetandina daxwazan: hevbûna `Content-Length` û `Transfer-Encoding`, dirêjahiya dubare, obs-fold û karakterên kontrolê tên redkirin; herwiha mezinahiya sernavên daxwazê û hejmara qadan tên sînordarkirin.
- Ji laşê daxwazê yê vala, `Content-Length` û laşê daxwazê yê `Transfer-Encoding: chunked` piştgirî dike; hemû bi awayekî yekgirtî ji bo `LocalBuf` tên şîfrekirin.
- `H1Conn` dikare laşê daxwazê bixwîne û di `LocalBuf` de hilîne, an jî wê bi blokên cuda derxe; rêya `Router` berî belavkirinê laşê daxwazê yê temam berhev dike, ji ber vê yekê fonksiyona pêvajokê her tim naveroka temam distîne.
- Bersiv hem tamponkirina yekcarî hem jî şandina herikbar a bi blokên cuda piştgirî dike; desteya şandina herikbar `ChunkTx` e.
- Bi xweberî kompresyona bersivê tê çalak kirin (`zstd` > `br` > `gzip`); HTTP/1.1, HTTP/2 û HTTP/3 heman pergala biryardanê parve dikin, li gorî navokan encoderan ji nû ve bi kar tînin, xweber `Vary: Accept-Encoding` zêde dikin, `ETag`-a bihêz lawaz dikin û bersivên herikbar yekser derdixin.
- Bi xweberî laşê daxwazê yê xwedî `Content-Encoding` tê şîfrekirin; sînorên duqat ên pencereya 8 MiB û `SrvCfg::max_body_len` tên sepandin, û di serkeftinnebûnê de bi rêzê `415`, `413` an `400` tê vegerandin.
- `StreamBody::deferred` û `ChunkTx::write_head` destûr didin ku sernavên bersivê bi derengî bên şandin; `ChunkTx::release_head` a hevdem ji bo parastina `Drop` tê bikaranîn, û her du dikarin di qata jorîn de astengiya nivîsandina sernavan pêk bînin.
- Dema nivîsandina li ser girêdanê têk diçe, kanal yekser tê girtin û şandina `ChunkTx` jî di heman demê de xeletiyê dide; `ChunkTx::closed` dikare li benda ragihandina girtina aliyê nivîsandinê bimîne da ku karên jorîn di wextê xwe de bên betalkirin.
- Bi `StreamBody::on_done` û `Response::on_stream_done` fonksiyonên paşveçûnê yên dawiya herikê tên qeydkirin; dema herik bi awayekî normal bi dawî dibe, aliyê din têk dibe an di dema nivîsandinê de xeletî çêdibe, rewşa dawî, hejmara byteyên hatine nivîsandin û `StreamOutcome` tên wergirtin. Ger çend qeyd hebin, ew bi rêzê û bi awayê zincîreyî tên bicih anîn.
- Aliyê xizmetê bi armanca logê ya `hio_srv::conn` destpêkirinên asta girêdanê, derengmayîna analîzkirina serlênan û xeletiyên parçekirina protokolan tomar dike.
- `Router` a generîk `route`、`get`、`post`、`put`、`delete`、`patch`、`head`、`nest`、`merge` û `layer` piştgirî dike.
- Taybetmendiya `tls` ya vebijarkî bi bingeha `hio_tls` destpêkirina aliyê serverê temam dike.
- Taybetmendiya `h2` ya vebijarkî servera HTTP/2 pêşkêş dike: HPACK, herikên pir-riwayetî, kontrola herikînê, şîrovekirina `PRIORITY`, `PING`, `RST_STREAM` û `GOAWAY`.
- Taybetmendiya `h3` ya vebijarkî bi bingeha `hio_quic` servera HTTP/3 pêşkêş dike: çarçoveyên RFC 9114, QPACK-a RFC 9204, guhdarîkirina du-stack a TCP û UDP li ser heman portê, û dîtina `Alt-Svc`. Dema ev taybetmendî tê girtin, tu koda HTTP/3 an QUIC nayê kompîlkirin.
- Girêdanên TLS li gorî ALPN tên belavkirin; girêdanên metna sade pêşî peyama destpêkê ya h2c vedikolin, û daxwazên HTTP/1.1 bêyî bendana wê yekser tên radestkirin şîrovekarê HTTP/1.1.
- Bersivên herikbar ên HTTP/2 hîn jî `ChunkTx` û astengiya dereng a sernavan bi kar tînin û pêl-vêgera kontrola herikînê hildigirin; dema aliyê din herikê ji nû ve dest pê dike, aliyê karûbarê yekser tê rawestandin.
- Bi kilîta Ctrl+C/SIGTERM ya ku `hio_signal::ShutdownFlag` û `watch_ctrl_c` pêşkêş dikin, server bi awayekî nerm tê rawestandin û li bendê dimîne ku girêdanên di rê de di pencereya valakirinê de biqedin.

## Bikaranîn

Mînakên li jêr bi `examples/hello.rs` re têkildar in.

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

Ev crate tenê `Server::on` û `Server::with_listener` yên bi qebûlkirina eşkere têne ajotin pêşkêş dike. `bind` û `with_ctrl_c` yên ku bi awayekî veşartî dema heyî distînin ji aliyê rûyê [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md) ve tên pêşkêşkirin, da ku pakêta protokolê bi awayekî berevajî bi rûyê ve girêdayî nebe.

## Navrûyên API

- `Router`：`new`、`with_state`、`route`、`get`、`post`、`put`、`delete`、`patch`、`head`、`nest`、`merge`、`layer`。
- `Server`：`on`、`with_listener`、`cfg`、`with_shutdown_flag`、`with_alt_svc`、`with_tls`、`local_addr`、`serve`、`serve_h3`。
- `H3Cfg`：`new`、`with_qpack`； parametreyên qada QUIC û tabloya QPACK ên `serve_h3`; sînorê girêdanan û dema bendê hemû ji `SrvCfg` tên standin.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; bi `SrvCfg::with_compress` tê sazkirin.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; qateke stratejiya kompresyonê ya asta rêçê ye ku dikare mîhengên kompresyonê yên binageheke diyarkirî biguhezîne an jî `CodecStack`-eke statîk ji `Codec`-ên kesane pêk were girê bide.
- `StreamBody`, `ChunkTx` û fonksiyonên paşveçûnê yên temamkirinê: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; berî ku serlênanên derenghatî bên şandin, hîn jî dikare `header`, `set_cookie` û `set_status` bên gazîkirin; di dawiya herikê de `StreamDone` û `StreamOutcome` tên şandina paşveçûnê.
- `Layer` û `Service`：peymana middlewareyê, ku xizmeta navxweyî li gorî nirxê dipêçin.
- `Ctx`：`peer`、`method`、`path`、`query`、`body`、`header`、`state`、`param`、`attr`。
- `SrvCfg`: sînorên serlênan û laşê daxwazê, girêdanên dirêj, derengmayîna her xwendinê, budceya giştî ya serlênan, pencereya valakirinê, `with_max_stream_limit` û `with_compress`; `with_head_timeout` budceya giştî ya serlênan `head_timeout` diyar dike û bi rêzê destpêkirina TLS, tespîtkirina HTTP/2 ya nivîsa sade, preface piştî destpêkirinê û dema ji byteya yekem a serlênanê heta serlênanên temam sînordar dike; di HTTP/3 de yek serlêdana daxwazê jî di bin heman budceyê de ye; li ser girêdanên avakirî, bendana vala ya keep-alive tenê di bin sînorê `read_timeout` de dimîne.
## Rêzkirina pelan

- `src/server.rs`：girêdana `Server`、guhdarkirin, rawestandina nerm û belavkirina protokolê.
- `src/router.rs`、`src/layer.rs`：rêçkirina generîk, hevahengkirina rêbazan û qata middlewareyê.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: cureyên hevpar ên wekî konteksta daxwazê, laşê daxwazê û guhertoya HTTP.
- `src/compress.rs`, `src/compress_layer.rs`: biryardana kompresyonê, koma encoderan û qata stratejiya asta rêçê.
- `src/response.rs`, `src/write.rs`: bersiva bufferkirî, `StreamBody`, `ChunkTx` û astengiya nivîsandina serî.
- `src/h1/`: girêdana HTTP/1.1 û dîtina serî; gramerê çarçovekirinê, parçekirina qadan û vekodkirina chunked ji `hio_http1` tên, `scan.rs` jî tenê taybetkirina aliyê serverê diparêze.
- `src/h2/`: girêdana HTTP/2 û tabloya herikan; `conn/` li gorî belavkirin, çarçove, çerxa jiyanê, pomp û rewşan tê parçekirin.
- `src/h3/`: dîtina serî ya HTTP/3 û korûtînên nivîsandinê.

## Kompresyon

Taybetmendiya `compress` bi xweberî çalak e. Ji bo her bersivê, li gorî `Accept-Encoding` û tercîhên aliyê xizmetê, ji `zstd`, `br` û `gzip` yek şîfrekirin tê hevahengkirin; bersivên ji `min_len` biçûktir, yên jixwe şîfrekirî, bersivên beşî, cureyên medyayê yên jixwe di formateke kompresyonê de û bersivên bi nîşana `no_compress` wek nivîsa sade tên hiştin. Heta ku bersiv bikeve nav hevahengkirina naverokê (nehatibe girtin, lîsteya tercîhan vala nebe, bigihîje `min_len` û rewş û cureya medyayê şîfrebar bin), bêyî ku daxwazê şîfrekirinek ragihandiye an jî bi şîfrekirineke piştgirîkirî ya aliyê xizmetê re li hev hatibe, `Vary: Accept-Encoding` tê zêdekirin; bersivên ji `min_len` biçûktir, cureyên medyayê yên neşîfrebar, `no_compress` û `disabled()` ev qadekê nadin. Di kompresyona rastîn de `ETag`-a bihêz tê lawazkirin.

`CompressLayer` tenê stratejiya binageheke diyarkirî diguhezîne: `CompressCfg::disabled()` kompresyonê radibe û êdî `Vary: Accept-Encoding` nade; `min_len`, `pref_li` û parametreyên şîfrekirinê mîhengên aliyê xizmetê diguherînin. `with_stack` `CodecStack`-eke kesane girê dide; ev qat şîfrekirina têkildar hevaheng dike û bersivên bantî û herikbar bi xwe şîfre dike, herwiha `ETag`-a bihêz lawaz dike û bersivê nîşan dike. Ger di pipelinea derxistinê de şîfrekirineke berê were dîtin, ew tê derbas kirin û kompresyona duyem nayê kirin; ger xerîdar şîfrekirina têkildar qebûl neke û bersiv wek nivîsa sade bimîne, dîsa `Vary: Accept-Encoding` tê nivîsandin. Berî serlênanên derenghatî bên berdan, hîn jî dikare rewş û serlênan bên guhertin; ji ber vê yekê şîfrekirina kesane wan bi heman awayî derbas dike: `Content-Encoding` nade, `Vary` nade û `ETag` lawaz nake.

Bersivên bantî bi tevahî tên kompreskirin; ger encama kompresyonê ne biçûktir be, bersiva orîjînal tê vegerandin. Di bersivên herikbar de, her parçeyek ku tê wergirtin kanalê vala dike, encoderê derdixe û yekser dinivîse; parçeyên biçûk neçar nînin heta tijîbûna bantika hundirîn bisekinin. Di herikên bi serlênanên derenghatî de, dema aliyê şandiner hemû tişt girt, parçe bi hev tên yekkirin û `Content-Length`-eke rast tê nivîsandin.

Laşê daxwazê yê xwedî `Content-Encoding` berî ku bikeve `Ctx::body()` tê şîfrekirin. Herî zêde du qat tên qebûlkirin û bi rêza berevajî tên şîfrekirin; pencereya ragihandî ji 8 MiB zêdetir nabe û derana şîfrekirinê ji `SrvCfg::max_body_len` zêdetir nabe. Şîfrekirinên nenas an jî şîfrekirinên navîn ên zêde `415` vedigerînin, derxistina ji sînor zêdetir `413` vedigerînin û çarçoveyên xerab `400` vedigerînin; di HTTP/1.1 de piştî xeletiyê girêdan tê girtin, lê di HTTP/2 û HTTP/3 de tenê herika heyî tê resetkirin.

## TLS

Dema taybetmendiya `tls` were çalak kirin, `hio_tls::TlsAcceptor` derbas `Server::with_tls` ye. Heke neyê çalak kirin, tu girêdayîbûna TLS nayê zêdekirin.

## HTTP/2

Taybetmendiya `h2` tê çalak kirin. Avakirina standard hîn jî tenê HTTP/1.1 dihewîne; heke neyê çalak kirin, tu girêdayîbûn nayê zêdekirin.

Girêdanên TLS li gorî ALPN tên belavkirin: heke `h2` were hevahengkirin, girêdana HTTP/2 tê avakirin; heke `http/1.1` were hevahengkirin an jî tu protokolek nehatibe hevahengkirin, HTTP/1.1 tê bikaranîn; protokolekên din rasterast tên girtin. Server bi sabîteke hundirîn lîsteya protokolekên piştgirîkirî ragihîne:

```rust
// Konfigurasyona serverê ya rustls protokolekên ALPN ên ku ev xizmet piştgirî dike rêz dike.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Girêdanên nivîsa sade pêşgotina girêdana HTTP/2 vedikolin, byte bi byte berawird dikin û li yekem byte-ê ku naguncin rawestin. Ji ber vê yekê, daxwazên kurt ên HTTP/1.1 bêyî bendana byteên paşê tên radestkirina analîzkera HTTP/1.1; byteên ku di dema vedîtinê de tên xwendin jî bêguhertin ji nû ve tên şandin wê analîzkerê.

Fonksiyona pêvajoyê di daxwazeke HTTP/2 de `Version::Http2` dixwîne û heman `Ctx`, `Router`, `Response`, `StreamBody` û `ChunkTx` bi kar tîne. Bersiva bufferkirî wekî çarçoveyeke `HEADERS` û çarçoveyên `DATA` yên bi sînorên kontrola herikînê tê kodkirin; bersiva herikbar berî şandina serî astengiya derengxistina serî bi cih tîne, paşê her bloka daneyan li gorî mezinahiya çarçoveya aliyê dijber û pencereyên şandina du astan (girêdan û herik) tê parçekirin. Dema aliyê dijber `RST_STREAM` dişîne, ew herik rasterast tê rawestandin û şandina paşîn a `ChunkTx::send` li aliyê kar `StreamClosed` vedigerîne. `SrvCfg::with_max_stream_limit` sînorê herikên hevdem ên ku ji derve tê ragihandin destnîşan dike.

Di dema rawestandina serverê de, girêdan `GOAWAY`-eke ku hejmara yekem a herikên redkirî dihewîne dişîne, herikên nû red dike û li bendê dimîne ku herikên qebûlkirî biqedin; piştî valakirina tabloya herikan an jî derbasbûna dema pencereyê, girêdan tê girtin.

## HTTP/3

Bi çalak kirina taybetmendiya `h3`, veguhastina QUIC û komela protokolên HTTP/3 têne girêdan; heke neyê çalak kirin, di avakirinê de tu koda HTTP/3 an QUIC tune ye.

`Server::serve_h3` li heman navnîşana ku TCP li bendê ye soketeke UDP girêdide û her du veguhastinên bi hev re dixebitîne. Girêdanên HTTP/1.1 û HTTP/2 ji TCP derbas dibin, girêdanên QUIC jî ji UDP derbas dibin û tên veguherandin herikên daxwazên HTTP/3. Her du veguhastin heman `Router`, heman têlê rawestandina serverê û heman `Ctx`, `Response`, `StreamBody` û `ChunkTx` parve dikin: fonksiyona pêvajoyê `Version::Http3` dixwîne, hemû tevgerên din bi HTTP/1.1 û HTTP/2 re bi temamî yek in. Seriyên bersivên dereng û laşê bersivên herikbar heman astengiya nivîsandina serî û semantîka betalkirinê bi kar tînin.

Di dawiya her çerxekê de, `serve_h3` veguhastinên din rawestîne û xeletiya ku bû sedema qediyanê vedigerîne. Rawestandina normal û valakirina QUIC bi serkeftî `Ok` vedigerînin.

Konfigurasyona TLS ya QUIC divê `hio_h3::ALPN_H3` tê de hebe. Piştî ku xerîdar bi `Alt-Svc` navnîşana aliyê dijber dizane, bi UDP ve girêdayî heman portê tê.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` û `Response::with_alt_svc` ji bo bersivên HTTP/1.1, HTTP/2 û HTTP/3 `Alt-Svc: h3=":PORT"; ma=86400` zêde dikin. Heke bersiv jixwe qada `alt-svc` hebe, nirxa wê ya berê tê parastin; heke port 0 be, tê paşguhkirin. Heke proxy-ya berevajî QUIC biqedîne, tenê portê xwe yê proxy-yê derbas bikin.

Dema xerîdar ji bo herika bersivê `STOP_SENDING` dişîne, korûtîna nivîsandina HTTP/3 rasterast tê hişyarkirin. Korûtîna nivîsandinê wergirê laşê bersivê bênav dike û şandina paşîn a `ChunkTx::send` li aliyê kar rasterast `StreamClosed` vedigerîne; ji ber vê yekê çêkerê RPC-ya herikbar neçar nîne li bendê bimîne daxwazekê ku qet nediqede.

Di dema nûvekirina germ de, xala QUIC di DCID-a ku server belav dike de hejmareke nifşê û hejmareke navikê dihewîne. Bernameya eBPF ya `SK_REUSEPORT` pakêtên serîkurt ên nifşa kevn vedigire soketên ku mifteyên wan hildidin, lê pakêtên destpêkê yên nû li pey nifşa heyî diçin. Piştî ku têlê rawestandina serverê tê çalak kirin, xala kevn bi hejmara yekem a herikên redkirî `GOAWAY` dişîne, daxwazên nû red dike, hemû herikên qebûlkirî xizmet dike û piştî valakirina xwe derdikeve.
