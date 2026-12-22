# hio_srv

hio HTTP-server pakub vaikimisi tuge HTTP/1.1-le ning võimaldab funktsionaalsuse abil aktiveerida ka HTTP/2 ja HTTP/3.

Päringupealkirjad analüüsitakse otse lugemisaknas ning marsruudid ja vahetarkvara koostatakse kompilatsiooni ajal üldistatud tüübiks. Vastused toetavad nii ühekordset puhverdamist kui ka voogedastamist. Iga ühendus jääb selle vastuvõtnu tuuma juurde ning päringuteel puudub `Arc`, lukud, `dyn`-objektid ja pakitud future.

## Põhifunktsioonid

- Nullkopeerimisega päringupealkirjade analüüs: nii väljanimed kui väärtused on lugemisaknas asuvad baitide lõigud, mida ei kopeerita `String`-iks; SIMD-skaneerimine, RFC 9110 tokenite tabel ja chunked-dekodeerimine pärinevad `hio_http1`-st ning jagavad kliendiga sama turvalise tuuma.
- Rangelt päringute salakaubaveo vältimine: keelatakse `Content-Length` ja `Transfer-Encoding` samaaegne esinemine, korduvad pikkused, obs-fold, kontrolltähed ning piiratakse päringupealkirjade suurust ja väljade arvu.
- Toetab tühje päringukehi, `Content-Length`-iga kehi ning `Transfer-Encoding: chunked` kehi, dekodeerides need ühtselt `LocalBuf`-iks.
- `H1Conn` võib lugeda päringukeha ühte `LocalBuf`-i või toota selle tükiti; `Router` marsruut kogub enne edastamist täieliku päringukeha ning töötlusfunktsioon saab alati täieliku sisu.
- Vastused toetavad nii ühekordset puhverdamist kui ka tükeldatud voogedastamist; voogedastamise käepide on `ChunkTx`.
- Vaikimisi on vastuse kompressioon sisse lülitatud (`zstd` > `br` > `gzip`); HTTP/1.1, HTTP/2 ja HTTP/3 jagavad sama otsustusloogikat, kooderit taandatakse tuuma kohta, `Vary: Accept-Encoding` lisatakse automaatselt, tugev `ETag` nõrgendatakse ning voog-vastused väljutatakse kohe.
- `Content-Encoding`-ga taotluskeha dekodeeritakse vaikimisi; kehtivad kahepaikne piirang – 8 MiB aken ja `SrvCfg::max_body_len`; ebaõnnestumisel tagastatakse vastavalt `415`, `413` või `400`.
- `StreamBody::deferred` ja `ChunkTx::write_head` võimaldavad vastusepealkirjade edastamist edasi lükata; sünkroonne `ChunkTx::release_head` on mõeldud `Drop`-kaitsme jaoks ning mõlemad võimaldavad ülemisel tasemel rakendada pealkirjade kirjutamistõket.
- Ühenduse kirjutamise ebaõnnestumisel suletakse kanal kohe, `ChunkTx` saatmine annab viga, ja `ChunkTx::closed` võimaldab oodata kirjutuspoolt sulgemise teavitust, et tühistada ülespoole asuvaid ülesandead õigeaegselt.
- `StreamBody::on_done` ja `Response::on_stream_done` kaudu registreeritav lõpp-tagasihiangu annab lõppoleku, kirjutatud baitide arvu ja `StreamOutcome` siis, kui voog lõpetatakse normaalselt, vastaspool katkestab või esineb kirjutamisviga; mitme registreerimise korral toimuvad need järjekorras ahelana.
- Server logib `hio_srv::conn` logivahenduse kaudu ühendustasandi käepigistust, peade lahutamise aegumist ning protokoli raamistusvead.
- Üldistatud `Router` toetab `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` ja `layer`.
- Valikuline `tls` funktsionaalsus täidab serveri käepilgu `hio_tls` põhjal.
- Valikuline `h2` funktsionaalsus pakub HTTP/2-serverit: HPACK, mitmevooguline multiplekseerimine, voolukontroll, `PRIORITY` analüüs, `PING`, `RST_STREAM` ja `GOAWAY`.
- Valikuline `h3` funktsionaalsus pakub `hio_quic` põhjal HTTP/3-serverit: RFC 9114 raamid, RFC 9204 QPACK, TCP ja UDP topeltstaki kuulamine samal sadamas ning `Alt-Svc` avastamine. Selle funktsionaalsuse keelamisel ei kompileerita ühtegi HTTP/3 ega QUIC koodi.
- TLS-ühendused suunatakse ALPN-i järgi; tekstühendused kontrollivad esmalt h2c-ühenduse preface'i ning HTTP/1.1 päringud saab ilma preface'i ootamata edasi anda HTTP/1.1 analüsaatorile.
- HTTP/2 voogedastatavad vastused kasutavad endiselt `ChunkTx`-i ja edasilükatud pealkirjatõket ning toetavad voolukontrolli tagasisurvet; vastaspoole poolt voo lähtestamisel katkestatakse äripoolne töötlus kohe.
- `hio_signal::ShutdownFlag` ja `watch_ctrl_c` pakuvad Ctrl+C/SIGTERM-lukku elegantseks väljalülitamiseks, oodates käigusolevate ühenduste lõppu tühjendusaknas.

## Kasutamine

Järgmine näide vastab failile `examples/hello.rs`.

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

See crate pakub ainult selgesõnalisi, vastuvõtuvajundatud `Server::on` ja `Server::with_listener`. Vaikimisi käivituskeskkonnast kavatsevad `bind` ja `with_ctrl_c` pakub fassaad [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), et vältida protokolli paketi tagasisõltuvust fassaadist.

## Liidesed

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; `serve_h3` QUIC-lõpppunkti ja QPACK-tabeli parameetrid, ühenduste ülempiir ja ajapiirang pärinevad ühtselt `SrvCfg`-st.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; paigaldatakse `SrvCfg::with_compress` kaudu.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; marsruuditasandi kompressioonistrategia kiht, mis suudab ühe alampuu kompressiooniseadet ümber defineerida või kinnitada staatilise `CodecStack`-i, mis on koostatud kohandatud `Codec`-idest.
- `StreamBody`, `ChunkTx` ja lõpptagasihiangu: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; viivitus-pee saatmisest varem on endiselt võimalik kasutada `header`, `set_cookie` ja `set_status`, ning voogu lõpetamisel antakse tagasihiangunle `StreamDone` ja `StreamOutcome`.
- `Layer` ja `Service`: vahetarkvara leping, mis pakendab sisemise teenuse väärtuse põhjal.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: taotluspeade ja taotluskeha ülemmargid, pikk ühendus, üksikloengu aegumine, täieliku pea kogubudžet, tühjenemisaken, `with_max_stream_limit` ja `with_compress`; `with_head_timeout` seab `head_timeout` – täieliku pea kogubudžeti, mis piirab eraldi TLS käepigistust, tasavae HTTP/2 avastamist, käepigistust järgnev preface'i ning esimese peabaadist kogu taotluspea täielikkuseni; HTTP/3 üks taotluspea jääb samasse budžetti piirangutesse; juba asetatud ühendusel on keep-alive aegumine piiratud ainult `read_timeout`-iga.
## Failide struktuur

- `src/server.rs`: `Server` sidumine, kuulamine, elegantne väljalülitamine ja protokolli suunamine.
- `src/router.rs`, `src/layer.rs`: üldistatud marsruutimine, meetodite sobitamine ja vahetarkvara kihid.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: ühised tüübid, nagu taotluskontekst, taotluskeha ja HTTP-versioon.
- `src/compress.rs`, `src/compress_layer.rs`: kompressiooni otsusloogika, kooderite pool ja marsruuditasandi strateegia kiht.
- `src/response.rs`, `src/write.rs`: puhurdatud vastus, `StreamBody`, `ChunkTx` ja päise kirjutamiskünnis.
- `src/h1/`: HTTP/1.1 ühendused ja päiste vaade; raamistuse grammatika, väljade jagamine ja chunked dekodeerimine pärinevad `hio_http1`-st, `scan.rs` sisaldab ainult serveri spetsiifika.
- `src/h2/`: HTTP/2 ühendused ja voogude tabel, `conn/` on jagatud dispantsiooni, raamide, elutsükli, pumpide ja olekute kaupa.
- `src/h3/`: HTTP/3 päiste vaade ja kirjutamiskoroutiin.

## Kompressioon

`compress` omadus on vaikimisi sisse lülitatud. Iga vastus sõlmib ühe kodeeringu `Accept-Encoding` ja serveri eelistuste `zstd`, `br`, `gzip` vahel; vastused, mis on väiksemad kui `min_len`, juba kodeeritud, vahemike vastused, endiselt juba kompressioonivormiga meediatüübid ning `no_compress` märgistatud vastused jäävad tasavaeks. Kui vastus siseneb siselepingule (ei ole sulgunud, eelistuste tabel pole tühi, `min_len` on saavutatud, olek ja meediatüüp on kodeeritav), siis isegi kui taotlus ei deklareeri kodeeringut ega see ei sobi serveri toetatute seas, lisatakse `Vary: Accept-Encoding`; `min_len`-ilt väiksemad, kodeerimata meediatüübid, `no_compress` ja `disabled()` ei kirjuta seda väljal. Tegeliku kompressiooni korral nõrgendatakse tugev `ETag`.

`CompressLayer` muudab ainult ühe alampuu strateegiat: `CompressCfg::disabled()` lülitab kompressiooni välja ja ei saada enam `Vary: Accept-Encoding`-i, `min_len`, `pref_li` ja kodeerimisparameetrid kirjutavad üle serveri seadistuste. `with_stack` kinnitab kohandatud `CodecStack`-i, mille järgi see kiht ise sõlmib vastava kodeeringu ja kodeerib puhver- ja voog-vastused, nõrgendades samal ajal tugev `ETag`-i ja märgistades vastust; kirjutamispaadi nähes juba kodeerimist jätab ta vahele – teises kompressiooni ei toimu; kui klient ei aktsepti seda kodeeringut ja jääb tasavaeks, kirjutatakse siiski `Vary: Accept-Encoding`. Viivitatud pead enne vabastamist on endiselt võimalik olekut ja pead muuta, seega kohandatud kodeeringud läbivad need muutmata: `Content-Encoding` ei kirjuta, `Vary` ei kirjuta, `ETag` ei nõrgenda.

Puhverdatud vastused kompressitakse tervikuna; kui kompressiooniga väiksemaks ei lähe, tagastatakse originaal. Voog-vastused väljutatakse iga sissetuleva tüki korral kanali tühjendus, kooderi väljutamine ja kohe kirjutamine; väikesed fragmentid ei pea ootama sisepuhvri täitumist. Viivitus-pee voog, mille saatja on täielikult suletud, liidetakse tervikkujuks ja kirjutatakse täpne `Content-Length`.

`Content-Encoding`-ga taotluskeha dekodeeritakse enne `Ctx::body()` sisenemist. Nõustutakse maksimaalselt kaks kihil, dekodeeritakse vastupidi, deklareeritud aken ei tohi ületada 8 MiB-i, dekodeerimise väljund ei tohi ületada `SrvCfg::max_body_len`-i. Tundmatu või liiga sügavalt nestitud kodeeringud tagastavad `415`, üle piiri laiendamine tagastab `413`, rikutud raamid tagastavad `400`; HTTP/1.1 viga järel ühendus sulgeb, HTTP/2 ja HTTP/3 taastavad ainult praeguse voogu.

## TLS

Kui `tls`-omadus on lubatud, edastatakse `hio_tls::TlsAcceptor` `Server::with_tls`-ile. Kui see pole lubatud, ei tooda TLS-sõltuvusi.

## HTTP/2

Lubage `h2`-omadus. Vaikimisi koostamine sisaldab siiski ainult HTTP/1.1-i; kui see pole lubatud, ei lisata ühtegi sõltuvust.

TLS-ühendused suunatakse ALPN-i põhjal: `h2`-kokkuleppel suunatakse HTTP/2 ühendusele, `http/1.1`-i või ühtegi kokkulepitud protokollit puududes suunatakse HTTP/1.1-ile, muud protokolld suletakse kohe. Server teavitab sisseehitatud konstantidega toetatud protokollide nimekirja:

```rust
// rustls-i serverikonfiguratsioon loetleb selle teenuse toetatud ALPN-protokolli.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Lihttekst-ühendus tuvastab HTTP/2 ühenduse esmakirjelduse, võrreldes baidi kaupa ja peatudes esimesel sobimatus kohal, nii et lühike HTTP/1.1 taotlus saadetakse HTTP/1.1 parserile, ilma et oleks vaja oodata järgmisi baidi; tuvastamise ajal loetud baidid esitlevad tagasi sellele parserile muutumatuna.

Käsitleja lugedes HTTP/2 taotluses `Version::Http2` jätkab sama `Ctx`, `Router`, `Response`, `StreamBody` ja `ChunkTx` kasutamist. Puhurdatud vastus kodeeritakse üheks `HEADERS` raamiks ja voogukontrolli piirangute all olevaks `DATA` raamiks; voolav vastus järgib peade saatmise enne lükatud päise kirjutamiskünnist, seejäli jagatakse iga andmeblook vastevahe raamide suuruse järgi ning ühenduse ja voogu kahe tasandi saatmiskiiruse aknate järgi, kui vastevähe saadab `RST_STREAM`-i, lõpetatakse see voog kohe, ärispoolt järgmine `ChunkTx::send` tagastab `StreamClosed`. `SrvCfg::with_max_stream_limit` määrab väljakuulutatud samaaegsete voogude piiri.

Toimepaneku käigus saadab ühendus `GOAWAY`-i, mis kandab esimese tagasilükatud voogu numbrit, lükkab tagasi uued voogud ja ootab juba aktsepteeritud voogude lõpetamist; kui voogude tabel on tühjendatud või tühjendamise aken on tähtaeg mööda, sulgetakse ühendus.

## HTTP/3

Kui `h3`-omadus on lubatud, saab kasutada QUIC transporti ja HTTP/3 protokollit; kui see pole lubatud, ei sisalda koostamine ühtegi HTTP/3 ega QUIC koodi.

`Server::serve_h3` sidus UDP soketi TCP kuulaadressiga samal aadressil ja juhib mõlemat transporti korraga. HTTP/1.1 ja HTTP/2 ühendused käituvad TCP-l, QUIC ühendused UDP-l ja muundatakse HTTP/3 taotlusvoogudeks. Mõlemad transportid jagavad sama `Router`-it, sama toimepaneku lüliti ja sama `Ctx`, `Response`, `StreamBody` ja `ChunkTx`: käsitleja lugedes `Version::Http3`, muu käitumine on täpselt sama kui HTTP/1.1 ja HTTP/2. Hilinevastuse päis ja voolav vastuse keha kasutavad sama päise kirjutamiskünnist ja tühistamise semantikat.

Mis tahes silmuse lõppemisel peatab `serve_h3` ülejäänud transpordi ja tagastab vea, mis põhjustas lõpetamise. Normaalne toimepanek ja QUIC-i tühjendamine tagastavad `Ok`.

QUIC-i TLS-konfiguratsioon peab loetlema `hio_h3::ALPN_H3`-i. Klient, kellel on `Alt-Svc` kaudu punktil ligipääs, kasutab UDP ühendust sama portaale.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` ja `Response::with_alt_svc` lisavad HTTP/1.1, HTTP/2 ja HTTP/3 vastustele `Alt-Svc: h3=":PORT"; ma=86400`. Kui vastusel on juba `alt-svc` väli, jääb see väärtus muutumatuks; port 0-i juhtumil ignoreeritakse. Kui QUIC-i lõpetab pöördproksi, edastage lihtsalt proksi enda port.

Kui klient saadab vastusvoogule `STOP_SENDING`-i, ärkatab HTTP/3 kirjutamiskoroutiin kohe. Kirjutamiskoroutiin viskab ära vastuse keha vastuvõtja, ärispoolt järgmine `ChunkTx::send` tagastab kohe `StreamClosed`, voolav RPC genereerija ei pea ootama taotlust, mis kunagi ei lõpeta.

Kuumal toimepanekul kandis QUIC-i lõpp-punkt serveri määranud DCID-s põlvkonda ja tuumanumbrit. eBPF `SK_REUSEPORT` programm saadab vana põlvkonna lühike peaga pakid tagasi soketi, mis hoiab selle võtit, ning uued Initial pakid järgnevad praegusele põlvkonnale. Kui toimepaneku lüliti aktiveeritakse, saadab vana lõpp-punkt esimese tagasilükatud voogu numbri `GOAWAY`-ga, lükkab tagasi uued taotlused, jätkab kõigi juba aktsepteeritud voogude teenindust ja lõpetab, kui lõpp-punkt on tühjendatud.
