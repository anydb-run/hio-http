# hio_srv

Gwasanaeth HTTP hio, sy’n darparu HTTP/1.1 yn ddiofyn, ac y gellir galluogi HTTP/2 a HTTP/3 drwy nodweddion.

Dadansoddir penodau y gofyniad yn eu lle o fewn y ffenestr ddarllen; cyfunir llwybrau a meddalweddau canolradd yn fathau generig yn ystod y cyfnod cyfieithu; mae ymatebion yn cefnogi buffio unwaith a thrawsgludo llifol. Mae pob cysylltiad yn aros ar y craidd a’i dderbyn, ac nid oes `Arc`, clo, gwrthrych `dyn` na future wedi’i becynnu yn llwybr y gofyniad.

## Prif nodweddion

- Dadansoddi penodau y gofyniad heb gopïo: mae enwau’r meysydd a’u gwerthoedd i gyd yn ystodiau baitiau o fewn y ffenestr ddarllen, heb eu copïo i `String`; mae sganio SIMD, tabl tocynnau RFC 9110 a’r ddehongliad chunked yn dod o `hio_http1`, gan rannu’r un craidd diogel â’r cleient.
- Atal smyglo gofyniadau’n llym: gwrthod cyd-fynd `Content-Length` a `Transfer-Encoding`, hydau ailadroddus, obs-fold a chymeriadau rheoli; cyfyngu ar faint penodau y gofyniad a’u nifer.
- Cefnogi corff gofyniad gwag, `Content-Length` a chorff `Transfer-Encoding: chunked`, gan ddehongli’r cyfan i `LocalBuf`.
- Gall `H1Conn` ddarllen y corff gofyniad i `LocalBuf`, neu’i gynhyrchu fesul bloc; cyn ei ddosbarthu, casglir y corff gofyniad cyfan gan lwybr y `Router`, ac mae’r ffwythiant trin bob amser yn cael y cynnwys cyfan.
- Mae ymatebion yn cefnogi buffio unwaith a thrawsgludo llifol fesul bloc; y drws anfon llifol yw `ChunkTx`.
- Mae cywasgu ymatebion wedi'i actifadu'n ddiofyn (`zstd` > `br` > `gzip`); mae HTTP/1.1, HTTP/2 a HTTP/3 yn rhannu'r un set benderfyniadau, mae codwyr yn cael eu hailddefnyddio fesul craidd, caiff `Vary: Accept-Encoding` ei ychwanegu'n awtomatig, mae `ETag` cryf yn cael ei wanhau, ac mae ymatebion llifol yn cael eu hollong ar unwaith.
- Mae corff y cais sydd â `Content-Encoding` yn cael ei dadgodio'n ddiofyn, dan ddau gyfyngiad: ffenestr 8 MiB a `SrvCfg::max_body_len`; os methu, dychwelir `415`, `413` neu `400` yn y drefn honno.
- Mae `StreamBody::deferred` a `ChunkTx::write_head` yn cefnogi oedi cyn anfon penodau’r ymateb; defnyddir `ChunkTx::release_head` cydamserol gan warchodwyr `Drop`, ac gall y ddau weithredu rhwystr ysgrifennu penodau ar y lefel uchaf.
- Pan fydd ysgrifennu i'r cysylltiad yn methu, caiff y sianel ei chau ar unwaith; mae anfon `ChunkTx` yn achos camgymeriad ar unwaith, ac mae `ChunkTx::closed` yn gallu aros am hysbysiad bod y pen ysgrifennu wedi'i gau er mwyn canslo tasgau uwchlaw'n brydlon.
- Drwy `StreamBody::on_done` a `Response::on_stream_done`, cofrestrir dychweliadau diwedd llif; pan fydd y llif yn cwblhau'n normal, yn cael ei atal gan y pwynt pell neu'n wynebu camgymeriad ysgrifennu, derbynir y gyflwr ddiwethaf, nifer y beidiau a ysgrifennwyd a `StreamOutcome`; mae sawl cofrestriad yn cael eu gweithredu'n gadwynol yn eu drefn.
- Mae'r gweinydd yn cofnodi cydweithrediadau lefel cysylltiad, amseroedd terfynol dadansoddi pennau a chamgymeriadau fframio protocol drwy darged log `hio_srv::conn`.
- Mae’r `Router` generig yn cefnogi `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` a `layer`.
- Nodwedd `tls` ddewisol, sy’n cwblhau’r cyd-ddealltwriaeth gwasanaeth ar sail `hio_tls`.
- Nodwedd `h2` ddewisol, sy’n darparu gwasanaeth HTTP/2: HPACK, llifiau aml-ddefnyddio, rheoli llif, dadansoddi `PRIORITY`, `PING`, `RST_STREAM` a `GOAWAY`.
- Nodwedd `h3` ddewisol, sy’n darparu gwasanaeth HTTP/3 ar sail `hio_quic`: fframiau RFC 9114, QPACK RFC 9204, gwrando dwy-stack TCP a UDP ar yr un porth, a darganfod `Alt-Svc`. Pan fydd y nodwedd hon yn cael ei chau, ni chaiff unrhyw god HTTP/3 na QUIC ei gyfieithu.
- Dosbarthir cysylltiadau TLS yn ôl ALPN; mae cysylltiadau testun clir yn archwilio preface cysylltiad h2c yn gyntaf, a gellir rhoi gofyniadau HTTP/1.1 i’r dadansoddwr HTTP/1.1 heb aros am y preface.
- Mae ymatebion llifol HTTP/2 yn defnyddio `ChunkTx` a’r rhwystr penodau oedi, gyda gwrthiant rheoli llif; pan fydd y naill ochr yn ailosod y llif, cau’r ochr fusnes ar unwaith.
- Defnyddio’r cloiau Ctrl+C/SIGTERM a ddarperir gan `hio_signal::ShutdownFlag` a `watch_ctrl_c` i gau’n drefnus, gan aros i’r cysylltiadau presennol ddod i ben o fewn y ffenestr adael.

## Defnydd

Mae’r enghraifft isod yn cyfateb i `examples/hello.rs`.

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

Nid yw’r crate hwn yn darparu ond `Server::on` a `Server::with_listener` a yrrir gan dderbyn eglur. Mae `bind` a `with_ctrl_c` sy’n cymryd yr amgylchedd rhedeg presennol yn ddewisol yn cael eu darparu gan y drws [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), er mwyn osgoi i’r pecyn protocol ddibynnu’n ôl ar y drws.

## Rhyngwynebau

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; mae pwyntiau terfyn QUIC a pharamedrau tabl QPACK o `serve_h3`, ynghyd â’r terfyn cysylltiadau a’r amseroedd terfyn, i gyd yn cael eu tynnu o `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; gosodir drwy `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; haen strategaeth cywasgu lefel llwybr, a all gorhau cyfluniad cywasgu coeden is benodol, neu gysylltu `CodecStack` sefydlog a ffurfiwyd o `Codec` arferol.
- `StreamBody`, `ChunkTx` a'r dychweliad cwblhau: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; cyn anfon y pen oedi, gellir dal i alw `header`, `set_cookie` a `set_status`, ac ar ddiwedd y llif, caiff `StreamDone` a `StreamOutcome` eu trosglwyddo i'r dychweliad.
- `Layer` a `Service`: contract meddalwedd canolradd, sy’n lapio gwasanaeth mewnol yn ôl gwerth.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: terfynau pennau a chorff y cais, cysylltiadau hir, amser terfynol un darlleniad, cyfanswm cyllideb y pen cyfan, ffenestr adael gwag, `with_max_stream_limit` a `with_compress`; mae `with_head_timeout` yn gosod `head_timeout`, cyllideb cyfan y pen, gan gyfyngu'n unig ar gydweithrediad TLS, chanfod HTTP/2 testun clir, y preface ar ôl y cydweithrediad, a'r cyfnod o'r bait pen cyntaf hyd at y cais pen cyfan; mae un pen cais HTTP/3 hefyd dan yr un gyllideb; ar gysylltiadau wedi'u sefydlu, dim ond `read_timeout` sy'n cyfyngu ar yr arosiad gwag keep-alive.
## Trefn ffeiliau

- `src/server.rs`: mewnblaniad `Server`, gwrando, cau’n drefnus a dosbarthu protocolau.
- `src/router.rs`, `src/layer.rs`: llwybrau generig, cyfatebu dulliau a haenau meddalwedd canolradd.
- Mathau cyffredin: cyd-destun cais, corff cais a fersiwn HTTP.
- `src/compress.rs`, `src/compress_layer.rs`: penderfyniadau cywasgu, pwll codwyr ac haen strategaeth lefel llwybr.
- Atebion byfferedig, `StreamBody`, `ChunkTx` a rhwystr penysgrifennu.
- Cysylltiadau HTTP/1.1 a ddangosiadau pen; mae gramadeg fframio, rhannu meysydd a ddechodiad chunked yn dod o `hio_http1`, mae `scan.rs` yn cadw'n unig benodolion gweinydd.
- Cysylltiadau HTTP/2 a thabl lifo, `conn/` wedi'i rhannu yn ôl dosbarthu, fframiau, cylch oes, pwmp a sefyllfa.
- Dangosiadau pen HTTP/3 a chygorutin ysgrifennu.

## Cywasgu

Mae nodwedd `compress` wedi'i actifadu'n ddiofyn. Ar gyfer pob ymateb, caiff un o `zstd`, `br`, `gzip` — yn ôl blaenoriaeth y gweinydd — ei drafod yn ymateb i `Accept-Encoding`; ni chaiff ymatebion is na `min_len`, ymatebion sydd eisoes â chywasgiad, ymatebion ystyr, mathau cyfryngol sydd eisoes mewn fformat cywasgedig, na ymatebion wedi'u marcio â `no_compress` eu cywasgu. Cyn belled â bod yr ymateb yn mynd i mewn i drafod cynnwys (heb ei ddiffodd, heb fod y rhestr flaenoriaeth yn wag, wedi cyrraedd `min_len`, a'i gyflwr a'i fath cyfryngol yn gyfatebol i gywasgu), caiff `Vary: Accept-Encoding` ei ychwanegu waeth a yw'r cais wedi nodi neu taro cywasgiad a gefnogir gan y gweinydd. Ni chaiff y maes hwn ei ysgrifennu ar gyfer ymatebion is na `min_len`, mathau cyfryngol anghyfatebol i gywasgu, `no_compress` na `disabled()`. Wrth gywasgu mewn gwirionedd, caiff `ETag` cryf ei wanhau.

Mae `CompressLayer` yn newid strategaeth coeden is benodol yn unig: mae `CompressCfg::disabled()` yn diffodd cywasgu ac yn rhoi'r gorau i anfon `Vary: Accept-Encoding`, tra bo `min_len`, `pref_li` a pharamedrau cywasgu yn gorhau cyfluniad y gweinydd. Mae `with_stack` yn cysylltu `CodecStack` arferol, a fydd yn trafod y cywasgiad cyfatebol ac yn codio'r ymatebion storio a'r ymatebion llifol ei hun, gan wanhau `ETag` cryf a marcio'r ymateb ar yr un pryd. Pan fydd y piblinell ysgrifennu'n gweld cywasgiad eisoes, bydd yn ei neilltuo heb ei ail-gywasgu; pan fydd y cleient yn methu derbyn y cywasgiad a'r ymateb yn aros yn destun clir, caiff `Vary: Accept-Encoding` ei ysgrifennu o hyd. Cyn rhyddhau'r pen oedi, gellir dal i newid y cyflwr a'r pennau, felly mae cywasgiadau arferol yn cael eu trosglwyddo heb eu newid: heb ysgrifennu `Content-Encoding`, heb ysgrifennu `Vary`, heb wanhau `ETag`.

Cywasgir ymatebion storio fel bloc cyfan; os nad yw'r fersiwn gywasgedig yn llai na'r gwreiddiol, caiff y testun gwreiddiol ei adfer. Ar gyfer ymatebion llifol, wrth i bob darn ddod i mewn, caiff y sianel ei wagio, y codwr ei ollwng allan a'i ysgrifennu ar unwaith; nid oes angen aros i ffrâm fewnol y bloc bach lenwi. Pan fydd y pen oedi wedi'i gau'n llawn ar y pen anfon, caiff ei uno'n un bloc a chyflwyno `Content-Length` cywir.

Dadcodir corff y cais sydd â `Content-Encoding` cyn iddo fynd i mewn i `Ctx::body()`. Ceiir hyd at ddwy haen, a'u dadcodi yn y drefn wrthdro; ni chaiff y ffenestr ddatgloi fod yn fwy na 8 MiB, ac ni chaiff y gwaith allbwn ddatgloi fod yn fwy na `SrvCfg::max_body_len`. Dychwelir `415` ar gyfer cywasgiadau anhysbys neu ormod o haenau nythol, `413` pan fydd y datgloi'n mynd y tu hwnt i'r terfyn, a `400` ar gyfer ffrâm ddirwydedig. Ar HTTP/1.1, caiff y cysylltiad ei gau ar ôl camgymeriad; ar HTTP/2 a HTTP/3, dim ond y llif cyfredol a ailosodir.

## TLS

Ar ôl galluogi'r nodwedd `tls`, pasiod `hio_tls::TlsAcceptor` i `Server::with_tls`. Pan fo allan, nid yw dibyniaeth TLS yn cael ei chynnwys.

## HTTP/2

Galluogwch y nodwedd `h2`. Mae'r adeilad ar ôl dal yn cynnwys HTTP/1.1 yn unig; pan fo allan, nid yw unrhyw ddbyniaeth yn cael ei ychwanegu.

Rhennir cysylltiadau TLS yn ôl ALPN: cydamganu `h2` yn mynedo i gysylltiad HTTP/2, cydamganu `http/1.1` neu ddim cydamganiad protocol yn mynedo i HTTP/1.1, protocol eraill yn cael eu cau yn uniongyrchol. Mae'r gweinydd yn datgrynu'r rhestr o brotocolau a gefir gan ddefnyddio cysonion fewnol:

```rust
// Mae gosodiad gweinydd rustls yn rhestru'r protocolau ALPN a gefnogir gan y gwasanaeth hwn.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Mae cysylltiadau plaen yn archwilio blaenllaw cysylltiad HTTP/2, yn cymhario byth am byth a stopio ar y gwahaniaeth cyntaf, felly nid oes angen i geisiadau HTTP/1.1 byr aros am bythiau dilynol cyn eu rhoi i'r dechrynydd HTTP/1.1; bydd y bythiau a ddarllenwyd yn ystod yr archwiliad yn cael eu chwarae'n ôl i'r dechrynydd hwnnw fel eu p'un.

Mae swyddogaethau trin yn darllen `Version::Http2` mewn ceisiadau HTTP/2, yn parhau i ddefnyddio yr un set o `Ctx`, `Router`, `Response`, `StreamBody` a `ChunkTx`. Mae atebion byfferedig yn cael eu codi fel un ffram `HEADERS` a fframiau `DATA` sydd wedi'u hameiddio gan reoli llif; mae atebion llifol yn dilyn y rhwystr oedi pen cyn anfon y pen, yna yn rhannu pob bloc data yn ôl maint ffram y cyferbyniwr a ffenestri anfon ddwy lefel: cysylltiad a llif. Pan fo'r cyferbyniwr yn anfon `RST_STREAM`, caewyd y llif ar unwaith, a bydd y `ChunkTx::send` nesaf ar y ochr busnes yn dychwelyd `StreamClosed`. Mae `SrvCfg::with_max_stream_limit` yn gosod y terfyn uchaf o lifo cyd-arae sydd wedi'i gynnal allan.

Ar gau, mae cysylltiadau yn anfon `GOAWAY` sy'n cario rhif y llif gwrthod cyntaf, yn gwrthod lifo newydd, a byddant yn aros tan id lifo a dderimwyd orffen; caewyd y cysylltiad ar ôl i'r tabl lifo gael ei glanhau neu'r ffenestr gwacthau gael ei chydlynu.

## HTTP/3

Mae galluogi'r nodwedd `h3` yn cysylltu cludiant QUIC a physt protocol HTTP/3; pan fo allan, nid yw unrhyw god HTTP/3 neu QUIC yn cael ei gynnwys yn yr adeilad.

Mae `Server::serve_h3` yn rhwymo sôcet UDP ar yr un cyfeiriad â'r gwrthydd TCP ac yn gyrru'r ddau gludiant ar unwaith. Mae cysylltiadau HTTP/1.1 a HTTP/2 yn mynd drwy TCP, mae cysylltiadau QUIC yn mynd drwy UDP ac yn cael eu trosi i lifo ceisiadau HTTP/3. Mae'r ddau gludiant yn rhannu yr un `Router`, yr un tog terfyn, a'r un set o `Ctx`, `Response`, `StreamBody` a `ChunkTx`: mae swyddogaethau trin yn darllen `Version::Http3`, a phob ymddwyniad arall yn union yr un fath â HTTP/1.1 a HTTP/2. Mae pen ateb oedi a chorff ateb llifol yn dilyn yr un rhwystr penysgrifennu a'r un semegoleg canslo.

Pan fo unrhyw gylch yn gorffen, bydd `serve_h3` yn atal y cludiant eraill a dychwelyd y gwall a achosodd y gorffeniad. Mae terfyn arferol a gwacthao QUIC yn gorffen yn dychwelyd `Ok`.

Rhaid i osodiad TLS QUIC rhestru `hio_h3::ALPN_H3`. Pan fo'r cleient yn derbyn y pwynt pen draw drwy `Alt-Svc`, mae'n cysylltu â'r porth unall drwy UDP.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

Bydd `Server::with_alt_svc` a `Response::with_alt_svc` yn ychwanegu `Alt-Svc: h3=":PORT"; ma=86400` i atebion HTTP/1.1, HTTP/2 a HTTP/3. Pan fo ateb eisoes yn cario maes `alt-svc`, caewr y gwerth gwreiddiol; pan fo'r porth yn 0, caewd yn cael ei wrthybu. Os yw asiant gwrthdro yn gorffen QUIC, pasiod porth ei hun yr asiant.

Pan fo'r cleient yn anfon `STOP_SENDING` ar lif ateb, caewyd cygorutin ysgrifennu HTTP/3 yn cael ei ddarganfod ar unwaith. Bydd y cygorutin ysgrifennu yn gwrthod derbyniwr corff ateb, a bydd y `ChunkTx::send` nesaf ar y ochr busnes yn dychwelyd `StreamClosed` ar unwaith, felly nid oes angen i genhedlyddion RPC llifol aros am geisiadau nad ydynt byth yn gorffen.

Yn ystod ailgychwynnaw poeth, mae pwynt pen QUIC yn cario genhedlaeth a rhif craidd yn y DCID a gwyddelir gan y gweinydd. Mae rhaglenni eBPF `SK_REUSEPORT` yn dychwelyd datagramau pen byr o genhedloedd hynafol yn ôl i'r sôcet sy'n dal ei allwedd, tra bod pwyntiau Initial newydd yn dilyn y genhedlaeth gyfredol. Ar ôl i'r tog terfyn gael ei chynnal, bydd y pwynt pen hynafol yn anfon `GOAWAY` gyda rhif y llif gwrthod cyntaf, yn gwrthod ceisiadau newydd, yn parhau gwasanaethu pob llif a dderimwyd, a gadael ar ôl i'r pwynt ben gael ei wacthao.
