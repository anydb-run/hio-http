# hio_srv

hio-ren HTTP zerbitzariak, berez, HTTP/1.1 eskaintzen du, eta ezaugarrien bidez HTTP/2 eta HTTP/3 gaitu daitezke.

Eskaera-cabecera-ak irakurketa-leihoaren barruan bertan deskonposatzen dira; bideratzaileak eta middleware-ak konpilazioan mota generiko gisa konbinatzen dira; erantzunek behin-behineko buferizazioa eta fluxu bidezko bidalketa onartzen dituzte. Konexio bakoitza hura onartzen duen nukleoan geratzen da, eta eskaeraren bidean ez dago `Arc`, giltzarik, `dyn` objekturik edo ontzitatutako futurerik.

## Ezaugarri nagusiak

- Kopiarik gabeko eskaera-cabecera deskonposaketa: eremen izenak eta balioak irakurketa-leihoaren barruko byte-tarteak dira, eta ez dira `String` gisa kopiatzen; SIMD bidezko bilaketa, RFC 9110 token-taula eta chunked deskodetzea `hio_http1`-etik datoz, eta bezeroarekin segurtasun-nukleo bera partekatzen dute.
- Eskaera-kontrabandoaren aurkako babes zorrotza: `Content-Length` eta `Transfer-Encoding` batera agertzea, luzera bikoiztuak, obs-fold eta kontrol-karaktereak ukatzen dira; gainera, eskaera-cabecera-aren tamaina eta eremuen kopurua mugatzen dira.
- Eskaera-gorputz hutsa, `Content-Length`-koa eta `Transfer-Encoding: chunked`-koa onartzen ditu, eta denak `LocalBuf` batera deskodetzen ditu.
- `H1Conn`-ek eskaera-gorputza `LocalBuf` batera irakur dezake, edo blokeka eman; `Router`-ren bideak eskaera-gorputza osorik biltzen du banatu aurretik, eta prozesatzeko funtzioak beti edukiera osoa jasotzen du.
- Erantzunek behin-behineko buferizazioa eta blokeka fluxu bidezko bidalketa onartzen dituzte; fluxu bidezko bidalketaren heldulekua `ChunkTx` da.
- Lehenetsiz, erantzunen konpresioa aktibatuta dago (`zstd` > `br` > `gzip`); HTTP/1.1, HTTP/2 eta HTTP/3 protokoloek erabaki-sistema bera partekatzen dute, kodetzaileak nukleoaren arabera berrerabiltzen dira, automatikoki `Vary: Accept-Encoding` gehitzen da, `ETag` sendoak ahuldu egiten dira, eta fluxu-erantzunak berehala kanporatzen dira.
- Lehenetsiz, `Content-Encoding` duten eskaera-gorputzak deskodetzen dira, 8 MiB-ko leihoaren eta `SrvCfg::max_body_len`-aren muga bikoitzaren arabera; huts eginez gero, hurrenez hurren `415`, `413` edo `400` itzultzen da.
- `StreamBody::deferred` eta `ChunkTx::write_head` erantzun-cabecera-ak atzeratuta bidaltzeko aukera ematen dute; `ChunkTx::release_head` sinkronoa `Drop` zaintzaileek erabiltzeko da, eta biak goiko geruzan cabecera-ak bidaltzeko hesia inplementatzeko erabil daitezke.
- Konexioan idazteak huts egiten duenean, kanala berehala ixten da, `ChunkTx`-ren bidalketak berehala akatsa itzultzen du, eta `ChunkTx::closed`-ek itxaron-egoeran geratu daiteke idazketa-eremuko ixtearen jakinarazpenaren zain, goiko mailako zereginak denboran bertan behera uzteko.
- `StreamBody::on_done` eta `Response::on_stream_done` bidez erregistratzen dira fluxuaren amaierako itzulerak; fluxua behar bezala amaitzean, kontrako aldeak etengo duenean edo idaztean akatsa gertatzean, azken egoera, idatzitako byte kopurua eta `StreamOutcome` jasotzen dira; hainbat erregistro badira, katean eta ordenan exekutatzen dira.
- Zerbitzariak `hio_srv::conn` log-helburua erabiltzen du konexio-mailako eskukada, cabecera-analisirako denbora-muga gainditzea eta protokoloaren markatze-akatsak erregistratzeko.
- `Router` generikoak `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` eta `layer` onartzen ditu.
- `tls` ezaugarria aukeran dago, eta zerbitzariaren eskuko esku-hartzea `hio_tls`-ren bidez egiten du.
- `h2` ezaugarria aukeran dago, eta HTTP/2 zerbitzaria eskaintzen du: HPACK, fluxu anitzeko multiplexazioa, trafiko-kontrola, `PRIORITY` deskonposaketa, `PING`, `RST_STREAM` eta `GOAWAY`.
- `h3` ezaugarria aukeran dago, eta `hio_quic`-n oinarritutako HTTP/3 zerbitzaria eskaintzen du: RFC 9114 frame-ak, RFC 9204 QPACK, ataka bereko TCP eta UDP stack bikoitzaren entzuketza, eta `Alt-Svc` aurkikuntza. Ezaugarri hau desgaituta dagoenean, ez da HTTP/3 edo QUIC kodearen ezer konpilatzen.
- TLS konexioak ALPN arabera banatzen dira; testu argiko konexioek lehenik h2c konexioaren preface-a detektatzen dute, eta HTTP/1.1 eskaerek ez dute preface-aren zain egon behar HTTP/1.1 deskonposatzaileari emateko.
- HTTP/2 fluxu bidezko erantzunek `ChunkTx` eta cabecera-ak atzeratzeko hesia bera erabiltzen dituzte, trafiko-kontrolaren kontrako presioarekin; kontrako aldeak fluxua berrabiarazten duenean, negozio-aldeko prozesamendua berehala eten egiten da.
- `hio_signal::ShutdownFlag` eta `watch_ctrl_c` bidez eskaintzen diren Ctrl+C/SIGTERM blokeoen bidez itzalpen dotorea egiten da, eta zain dauden konexioek hustutze-leihoan amaitzea espero da.

## Erabilera

Hurrengo adibidea `examples/hello.rs`-ri dagokio.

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

Crate honek soilik onarpen bidezko `Server::on` eta `Server::with_listener` eskaintzen ditu. Uneko exekuzio-ingurunea isilka hartzen duten `bind` eta `with_ctrl_c` interfaze nagusiak [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md) eskaintzen ditu, protokolo-paketeek interfaze nagusiarekiko mendekotasun alderantzikatua izatea saihesteko.

## Interfazeak

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; `serve_h3`-ren QUIC muturra eta QPACK taularen parametroak; konexioen gehieneko kopurua eta denbora-muga `SrvCfg`-tik jasotzen dira.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; `SrvCfg::with_compress` bidez instalatzen da.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; erute-mailako konpresio-estrategiaren geruza da, zuhaitz azpi jakin baten konpresio-konfigurazioa gainidatz dezakeena, eta `Codec` pertsonalizatuz osatutako `CodecStack` estatiko bat ere manta dezakeena.
- `StreamBody`, `ChunkTx` eta amaierako itzulerak: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; cabecera atzeratua askatu aurretik, oraindik deitu daitezke `header`, `set_cookie` eta `set_status`; fluxua amaitzean, `StreamDone` eta `StreamOutcome` igortzen zaizkie itzuleren.
- `Layer` eta `Service`: middleware-aren kontratuak; barruko zerbitzua balio bidez biltzen dute.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: eskaera-cabecera eta -gorputzaren mugek, konexio iraunkorrak, irakurketako denbora-muga bakoitza, cabecera osoaren aurrekontu totala, hustutze-leihoa, `with_max_stream_limit` eta `with_compress`; `with_head_timeout`-ek `head_timeout` ezartzen du, cabecera osoaren aurrekontu gisa, eta TLS eskukada, HTTP/2 testu argizko detekzioa, eskukadaren osteko prefacea eta lehen cabecera-baitatik eskaera-cabecera osoa osatzeko denbora mugatzen ditu; HTTP/3 protokoloaren eskaera-cabecera bakar batek ere aurrekontu bera du; dagoeneko ezarritako konexioetako keep-alive hutsune-zainketa, berriz, `read_timeout`-ek bakarrik mugatzen du.
## Fitxategien antolamendua

- `src/server.rs`: `Server`-ren lotura, entzuketza, itzalpen dotorea eta protokoloen banaketa.
- `src/router.rs` eta `src/layer.rs`: bideratze generikoa, metodoen parekatzea eta middleware-geruzak.
- `src/ctx.rs`、`src/body.rs` eta `src/http.rs`: eskaeren testuingurua, gorputza eta HTTP bertsioa barneko mota partekatuak.
- `src/compress.rs`, `src/compress_layer.rs`: konpresio-erabakiak, kodetzaileen multzoa eta erute-mailako estrategia-geruza.
- `src/response.rs` eta `src/write.rs`: erantzunak buferizatzea, `StreamBody`, `ChunkTx` eta idazteko blokeo-erreserba.
- `src/h1/`: HTTP/1.1 konexioak eta cabecera-ikuspegiak; markatze-gramatika, atalen banaketa eta chunked deskodetzea `hio_http1`-etik datoz, eta `scan.rs`-ek zerbitzari-espezializazioa baino ez du gordetzen.
- `src/h2/`: HTTP/2 konexioak eta fluxu-taulak; `conn/` banaketa, markak, bizitza-zikloa, ponpatzea eta egoeraren arabera banatuta dago.
- `src/h3/`: HTTP/3 cabecera-ikuspegiak eta idazteko korutinak.

## Konpresioa

`compress` ezaugarria lehenetsiz aktibatuta dago. Erantzun bakoitzak `Accept-Encoding`-aren arabera `zstd`, `br` edo `gzip` artean zerbitzariaren lehentasunetara egokitutako kodetze bat negoziatzen du; `min_len`-etik txikiagoak diren erantzunak, dagoeneko kodetuta daudenak, eremuko erantzunak, berez konprimatutako formatuko multimedia motak eta `no_compress` markadun erantzunak testu argiz mantentzen dira. Erantzunak edukien negoziazioan sartzen bada (ez badago desgaituta, lehentasun-zerrenda ez bada hutsa, `min_len` betetzen bada eta egoera nahiz multimedia mota kodetzeko modokoak badira), eskaerak zerbitzariak onartutako kodetzea adierazi edo aurkitu duen ala ez gorabehera, `Vary: Accept-Encoding` eramango du; `min_len`-etik txikiagoak direnek, kodetzeko modokoak ez diren multimedia motek, `no_compress`-ek eta `disabled()`-ek ez dute atal hori idazten. Konpresioa egitean, `ETag` sendoak ahuldu egiten dira.

`CompressLayer`-ek zuhaitz azpi jakin baten estrategia bakarrik aldatzen du: `CompressCfg::disabled()`-ek konpresioa desgaitzen du eta `Vary: Accept-Encoding` ez du gehiago bidaltzen; `min_len`, `pref_li` eta kodetze-parametroek zerbitzariaren konfigurazioa gainidazten dute. `with_stack`-ek `CodecStack` pertsonalizatu bat manta du; geruza horrek dagokion kodetzea negoziatzen du, eta bere kabuz kodetzen ditu buferretako nahiz fluxuko erantzunak; aldi berean, `ETag` sendoak ahuldu eta erantzunak markatzen ditu. Idazte-pipelineak dagoeneko kodetutako edukia aurkituz gero, saltatzen du eta ez du bigarren aldiz konprimatzen; bezeroak kodetze hori onartzen ez duenean eta testu argiz mantentzen denean, `Vary: Accept-Encoding` idazten jarraitzen du. Cabecera atzeratua askatu aurretik, egoera eta cabecera-ak oraindik alda daitezke; beraz, kodetze pertsonalizatuak haiek jatorrizko moduan transmititzen ditu: ez du `Content-Encoding` idazten, ez du `Vary` idazten eta ez du `ETag` ahuldu.

Erantzun osoa buferretan konprimatzen da; konpresioaren ondoren jatorrizko edukia baino txikiagoa ez bada, jatorrizko bertsiora itzultzen da. Fluxuko erantzunetan, bloke bakoitza jasotzean kanala hustu, kodetzailea garbitu eta berehala idazten da; bloke txikiek ez dute barruko bloke-buferak betetzeko itxaron behar. Cabecera atzeratuko fluxuak, bidaltzailea erabat ixten denean, bloke bakarrean bateratzen dira, eta `Content-Length` zehatza idazten da.

`Content-Encoding` duten eskaera-gorputzak `Ctx::body()`-ra iritsi aurretik deskodetzen dira. Gehienez bi geruza onartzen dira, eta ordena alderantzizkoan deskodetzen dira; adierazitako leihoa ezin da 8 MiB-tik gorakoa izan, eta deskodetutako irteera ezin da `SrvCfg::max_body_len`-etik handiagoa izan. Ezagutzen ez diren edo gehiegizko mailatan nestatutako kodetzeek `415` itzultzen dute; gehiegizko hedapenak `413` itzultzen du, eta markak hondatuta daudenean `400` itzultzen da. HTTP/1.1 protokoloan akats baten ondoren konexioa ixten da; HTTP/2 eta HTTP/3 protokoloetan, berriz, fluxu jakin bat baino ez da berrabiarazten.

## TLS

`tls` ezaugarria aktibatuz gero, pasa `hio_tls::TlsAcceptor` `Server::with_tls`-ra. Aktibatuta ez badago, ez da TLS mendekotasunik sartuko.

## HTTP/2

Aktibatu `h2` ezaugarria. Berezko konpilazioak HTTP/1.1 bakarrik barne hartzen du; aktibatuta ez badago, ez da mendekotasunik gehituko.

TLS konexioak ALPNaren arabera banatzen dira: `h2` negoziatuz gero, HTTP/2 konexio batera sartzen dira; `http/1.1` negoziatuz gero, edo protokolorik negoziatu ez bada, HTTP/1.1 batera sartzen dira; gainerako protokoloak zuzenean ixten dira. Zerbitzariak bere kabuzko konstante baten bidez adierazten ditu onartutako protokoloen zerrenda:

```rust
// rustls zerbitzariko konfigurazioak zerbitzu honek onartutako ALPN protokoloak zerrendatzen ditu.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Testu argiko konexioek HTTP/2 konexioaren hasierako marka detektatzen dute, bytez byte konparatuz eta lehen desadostasunean geldituz; hortaz, HTTP/1.1 eskaera laburrek ez dute hurrengo byteak itxaron behar HTTP/1.1 analisatzaileari igarotzeko. Detekzioaren bitartean irakurritako byteak aldatu gabe analisatzaileari berriz bidaltzen dira.

HTTP/2 eskaera batean `Version::Http2` irakurtzen duenean, tratamendu-funtzioak `Ctx`, `Router`, `Response`, `StreamBody` eta `ChunkTx` mota bera erabiltzen jarraitzen du. Erantzun buferizatua `HEADERS` markan eta fluxu-kontrolpeko `DATA` marketan kodetzen da; erantzun estrimatuak, cabecera-erreserba bete arte itxaron ondoren, datu-bloke bakoitza muturrekoaren markaren tamainaren eta konexio- nahiz fluxu-mailako bidalketa-leihoen arabera zatitzen du. Muturrekoak `RST_STREAM` bidaltzen duenean, fluxua berehala eten egiten da, eta negozio-aldeko hurrengo `ChunkTx::send` deiak `StreamClosed` itzultzen du. `SrvCfg::with_max_stream_limit`-ek kanpotik iragartzen diren aldi bereko fluxuen gehieneko kopurua ezartzen du.

Itxierako prozesuan, konexioak lehen ukatutako fluxu-zenbakia daraman `GOAWAY` bat bidaltzen du, fluxu berriak ukatzeko, eta onartutako fluxuak amaitu arte itxaroten du. Fluxu-taula hustu edo bidalketa-leihoak denbora-muga gainditu ondoren, konexioa ixten da.

## HTTP/3

`h3` ezaugarria aktibatuz gero, QUIC garraioa eta HTTP/3 protokolo-stacka erabil daitezke; aktibatuta ez badago, konpilazioak ez du HTTP/3 edo QUIC kodeik barne hartzen.

`Server::serve_h3`-k UDP soketa bat lotzen du TCP entzulearen helbide berean, eta bi garraioak aldi berean kudeatzen ditu. HTTP/1.1 eta HTTP/2 konexioek TCP erabiltzen dute; QUIC konexioek UDP, eta HTTP/3 eskaera-fluxuetara bihurtzen dira. Bi garraioek `Router` bera, itxiera-kontrolde bera eta `Ctx`, `Response`, `StreamBody` eta `ChunkTx` mota bera partekatzen dituzte: tratamendu-funtzioak `Version::Http3` irakurtzen duenean, gainerako portaera HTTP/1.1 eta HTTP/2 kasuetakoa bera da. Erantzun-cabecera-erreserba eta erantzun-gorputz estrimatuak idazteko blokeo-erreserba eta bertan behera uzteko semantika bera erabiltzen dute.

Zikloetako edozein amaitzean, `serve_h3`-k gainerako garraioak geldiarazten ditu eta amaiera eragin duen errorea itzultzen du. Itxiera normalak eta QUIC hustutzearen amaitzeak `Ok` itzultzen dute.

QUIC-en TLS konfigurazioak `hio_h3::ALPN_H3` zerrendatu behar du. Bezeroak `Alt-Svc` bidez helmuga jakiten duenean, UDP bidez lotzen da portu berean.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` eta `Response::with_alt_svc` funtzioek `Alt-Svc: h3=":PORT"; ma=86400` gehitzen diete HTTP/1.1, HTTP/2 eta HTTP/3 erantzunei. Erantzunak `alt-svc` atala badu jada, jatorrizko balioa gordetzen da; portua 0 bada, ez da kontuan hartzen. QUIC errebote-proxiek amaitzen badu, proxiaren portua pasatu besterik ez da behar.

Bezeroak erantzun-fluxu bati `STOP_SENDING` bidaltzen dionean, HTTP/3 idazteko korutina berehala esnatzen da. Idazteko korutinak erantzun-gorputzaren hartzailea baztertzen du, eta negozio-aldeko hurrengo `ChunkTx::send` deiak `StreamClosed` itzultzen du berehala; hortaz, estrimako RPC sortzaileak ez du inoiz amaituko den eskaera baten itxaron behar.

Berrabiarazte hotsoan, QUIC helmugak zerbitzariak emandako DCID barruan belaunaldi- eta nukleo-zenbakiak eramaten ditu. eBPF `SK_REUSEPORT` programak belaunaldi zaharreko cabecera laburreko paketeak beren giltza duten soketara bidaltzen ditu; Initial pakete berriak, berriz, uneko belaunaldiari jarraitzen diote. Itxiera-kontroldea aktibatzean, helmuga zaharrak lehen ukatutako fluxu-zenbakia daraman `GOAWAY` bat bidaltzen du, eskaera berriak ukatzeko, eta onartutako fluxu guztiak zerbitzatu jarraitzen du; helmuga hustu ondoren, itxita ateratzen da.
