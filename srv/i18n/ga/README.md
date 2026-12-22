# hio_srv

Freastalaí HTTP ó hio, a thugann HTTP/1.1 ar bhonn réamhshocraithe agus a chuireann HTTP/2 agus HTTP/3 ar fáil trí shaintréithe.

Déantar parsáil in-suíle ar cheannairc iarratais laistigh na fuinneoige léite; déantar comhdhúnadh slíodóirí agus mianaire ar chineálacha ginearálacha ag am cóimhiaraithe; tacaíonn freagairtí le buafarú aonairte agus le sreabhadh seachadta. Fanann gach nasc ar an gcro a ghlac é; níl `Arc`, glochanna, réadaí `dyn`, ná saoráid chomhairleáilte sa shlí iarratais.

## Príomhghnéithe

- Parsáil ceannairc iarratais gan chóipeáil: is spainní bítí laistigh na fuinneoige léite iad ainmneacha agus luachanna réimsí, gan aon chóipeáil go `String`; tagann scannáil SIMD, tábla token RFC 9110 agus dhíchódú chuidithe ó `hio_http1`, ag roinnt an núicléáin shábháil chéanna leis an gclíontóir.
- Cosaint dhírig ó smuigheacht iarratais: diúltaítear d'`Content-Length` agus `Transfer-Encoding` ag an am céanna, faid dhúbailte, obs-fold, carachtair rialaithe, agus teorantaítear méid ceannairc iarratais agus líon na réimsí.
- Tacaíonn le coirp iarratais folamh, le coirp iarratais `Content-Length` agus le coirp iarratais `Transfer-Encoding: chunked`, agus dhíchódú aontaithe go `LocalBuf`.
- Is féidir le `H1Conn` coirp iarratais a léamh isteach i `LocalBuf` amháin, nó a chur ar fáil bloc ar bhloc; glanfaidh slí `Router` an coirp iarratais iomlán roimh sheachadadh, agus faigheann an fheidhm chóimhálaithe an ábhar iomlán i gcónaí.
- Tacaíonn freagairtí le buafarú aonairte agus le sreabhadh chuidithe, agus is é `ChunkTx` lámháis an seachadaithe sreafaigh.
- Gníomhachtaithe comhbhrú freagartha go réamhshocraithe (`zstd` > `br` > `gzip`); roinneann HTTP/1.1, HTTP/2 agus HTTP/3 an scéim chinntithe chéanna; athúsáidtear comhbhrúiteoirí de réir chroí; cuirtear `Vary: Accept-Encoding` leis go huathoibríoch; laghdaítear `ETag` láidir; scriostaar freagraí sruthaithe láithreach.
- Díchódaithe go réamhshocraithe corpanna iarratais a bhfuil `Content-Encoding` acu, le teorainneacha dhúbailte: fuinneog 8 MiB agus `SrvCfg::max_body_len`; ar theip, aisghairtear `415`, `413` nó `400` faoi seach.
- Tacaíonn `StreamBody::deferred` agus `ChunkTx::write_head` le ceannairc fhreagartha a fhreáil go mallaithe, agus úsáideann an ghaire `Drop` an `ChunkTx::release_head` síncrónach; is féidir le dá gcéanna barúscríobh ceannairc a chur chun feidhme ar an leibhéal uachtarach.
- Nuair a theipeann ar scríobh an naisc, díbrítear an cainéal láithreach; earráideann seoladh `ChunkTx`; féadfaidh `ChunkTx::closed` fanacht go dtí fógra díbhearta an deighilte scríobha chun tascanna uachtair a chur ar ceal tráthúil.
- Cláraítear fónnaí críochnaithe srutha trí `StreamBody::on_done` agus `Response::on_stream_done`; nuair a chríochnaíonn an sruth go gnáth, nuair a chuireann an taobh eile stop leis, nó nuair a theipeann ar scríobh, gheibhtar an staid dheiridh, líon na mbíteanna a scríobhadh, agus `StreamOutcome`; nuair a chláraítear iolrú uaire, rítear iad i n-ord seicheamhach.
- Tríd sprioc logála `hio_srv::conn`, cláraíonn an freastalaí teagmhais leibhéal-naisc, amachóirí anailíse ceannairí, agus earráidí roinnt prótacail.
- Tacaíonn `Router` ginearálach le `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` agus `layer`.
- Carachtar roghnach `tls`, a dhéanann lámhshéin áite seirbhéise bunaithe ar `hio_tls`.
- Carachtar roghnach `h2`, a sholáthraíonn áit seirbhéise HTTP/2: HPACK, sreangtha iolrúch, rialú sreabha, parsáil `PRIORITY`, `PING`, `RST_STREAM` agus `GOAWAY`.
- Carachtar roghnach `h3`, a sholáthraíonn áit seirbhéise HTTP/3 bunaithe ar `hio_quic`: frámaí RFC 9114, QPACK RFC 9204, éisteacht dhá-staca TCP agus UDP ar an porta céanna, agus aithint `Alt-Svc`. Nuair a dhúnann tú an charachtar seo, ní chomhairteofar aon chód HTTP/3 nó QUIC.
- Deighiltar naisc TLS de réir ALPN; déanann naisc phlaintheacsa tástáil ar réamhfhocail nasc h2c ar dtús, is féidir iarratais HTTP/1.1 a sholáthar don pharsálaí HTTP/1.1 gan iad a threá ar an réamhfhocal.
- Leanann freagairtí sreafaigh HTTP/2 le `ChunkTx` agus le barúscríobh ceannairc fhreagairte mallaithe, le míshonrú rialaithe sreabha; nuair a athshocraíonn an comhpháirtí an tsreang, cuirtear an taobh gnó ar ceal láithreach.
- Dúnann sé go réidh trí `hio_signal::ShutdownFlag` agus an cluasach Ctrl+C/SIGTERM a sholáthraíonn `watch_ctrl_c`, ag fanacht le naisc atá i gcur i gcás a chríochnú laistigh na fuinneoige folamhaithe.

## Úsáid

Tugann an sampla thíos le `examples/hello.rs`.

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

Níl an crate seo ach `Server::on` agus `Server::with_listener` a sholáthraíonn tionscnamh tuaslagach. Soláthraíonn an gheatach [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md) `bind` agus `with_ctrl_c` atá ag glacadh an rithimáin reatha go neamhshuimiúil, chun éagsúlacht chomhbhunaithe an chraite comhráide leis an ngeatach a sheachaint.

## Comhéadain

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; paraiméid phointe deiridh QUIC agus tábla QPACK do `serve_h3`, tóghtar srianta nasc agus amacha ó `SrvCfg` go haonrudach.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; suiteáiltear é trí `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; sraith straitéise comhbhrúcháin ar leibhéal bealaigh, ar féidir léi socrú comhbhrúcháin crann fho-thaisce a shárú, nó `CodecStack` statach comhdhéanta de `Codec` saincheaptha a chur i bhfeidhm.
- `StreamBody`, `ChunkTx` agus fónnaí críochnaithe: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; sula seoltar an ceann mhoillithe, féadfar `header`, `set_cookie` agus `set_status` a ghairm fós; ag deireadh an tsrutha, seoltar `StreamDone` agus `StreamOutcome` chuig an bhfónnaí.
- `Layer` agus `Service`: conradh mianaire, a bhuaimíonn an t-seirbhís inmheánach ar luach.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: teorainneacha uasta ceannairí agus corph an iarratais, naisc fhada, amachóir léitheoireachta aonair, buiséad iomlán cheannairí, fhuinneog folaithe, `with_max_stream_limit` agus `with_compress`; socraíonn `with_head_timeout` buiséad iomlán `head_timeout`, a chuireann srian ar theagmhais TLS, ar an mbrath HTTP/2 téacsghnóthach, ar an bpreface tar éis an teagmhaigh, agus ón mbí chéad cheannaire go dtí ceannairí iomlána an iarratais; faoi bhuiséad céanna atá ceannairí iarratais aonair HTTP/3 freisin; fanacht folúsaigh keep-alive ar nasc bunaithe, ní thagann sí faoi smacht ach `read_timeout` amháin.
## Leaganadh comhaid

- `src/server.rs`: ceangal `Server`, éisteacht, dúnmhú réidh agus deighliú comhráide.
- `src/router.rs`, `src/layer.rs`: slíodóireacht ginearálach, comhshonrú modhanna agus ciseacha mianaire.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: gnéith poiblíte mar chontaeast iarata, corp iarata agus leagananna HTTP.
- `src/compress.rs`, `src/compress_layer.rs`: cinntí comhbhrúcháin, luch comhbhrúiteoirí agus sraith straitéise ar leibhéal bealaigh.
- `src/response.rs`, `src/write.rs`: freagraí buafaithe, `StreamBody`, `ChunkTx` agus barráire scríobh-cinn.
- `src/h1/`: nascanna HTTP/1.1 agus radharc ceannta; tagrú, roinnt réimsí agus codáil chunked ó `hio_http1`, ní choinníonn `scan.rs` ach speisialtóireachtaí an tseirbhíseora.
- `src/h2/`: nascanna HTTP/2 agus tábla sruthanna, roinnte `conn/` de réir dáileoidh, frâm, réimse saoil, pumpa agus staid.
- `src/h3/`: radharc ceannta HTTP/3 agus comhfheidhmí scríofa.

## Comhbhrú

Tá an gné `compress` gníomhachtaithe go réamhshocraithe. I gcás gach freagartha, déanann sé comhaontú ar chódú amháin as `zstd`, `br`, `gzip` de réir roghanna an fhreastalaí bunaithe ar `Accept-Encoding`; fanann freagraí níos lú ná `min_len`, freagraí atá códaithe cheana, freagraí raoin, cineálacha meán atá i bhfoirm chomhbhrúite acu féin, agus freagraí marcáilte le `no_compress` mar theacsghnóthach. Má thagann freagra faoi chomhaontú ábhair (mura bhfuil sé díghníomhaithe, mura bhfuil an liosta roghanna folamh, má shroicheann sé `min_len`, agus má féadfar staid agus cineál meán a chódú), beag beann ar an bhfíor a luaigh an t-iarratas é nó ar chosnaigh sé códú a dtacaíonn an tseirbhéir leis, cuirtear `Vary: Accept-Encoding` leis; ní scríobhtar an réimse seo do chásanna níos lú ná `min_len`, cineálacha meán nach féidir a chódú, `no_compress`, ná `disabled()`. Agus comhbhrú á dhéanamh i ndáiríre, laghdaítear `ETag` láidir.

Ní athraíonn `CompressLayer` ach straitéis crann fho-thaisce amháin: cuireann `CompressCfg::disabled()` stop leis an gcomhbhrú agus ní seoltar `Vary: Accept-Encoding` a thuilleadh; sáraíonn `min_len`, `pref_li` agus paraiméadair chódaithe socrú an fhreastalaí. Cuirtear `CodecStack` saincheaptha i bhfeidhm le `with_stack`; déanann an sraith sin comhaontú ar an gcódú comhfhreagrach agus déanann sí buifreanna agus freagraí sruthaithe a chódú léi féin, agus laghdaíonn sí `ETag` láidir agus marcálann sí an freagra; nuair a fheiceann an píblíne scríofa códú atá ann cheana, léipfidh sí é agus ní dhéanfaidh sí comhbhrú faoi dhó; mura nglacann an t-úsáideoir leis an gcódú agus má fhanann an t-ábhar mar theacsghnóthach, scríobhtar `Vary: Accept-Encoding` fós. Féadfar staid agus ceannairí an cheann mhoillithe a athrú fós sula scaoiltear é, agus mar sin seoltar an códú saincheaptha tríd gan athrú: ní scríobhtar `Content-Encoding`, ní scríobhtar `Vary`, agus ní laghdaítear `ETag`.

Comhbhrúitear buifir freagartha ina hiomláine; mura bhfuil sé níos lú tar éis comhbhrúcháin, filltear ar an mbunathar. I gcás freagraí sruthaithe, a luaithe a fhaightear bloic, baintear an cainéal, scriostaar an comhbhrúiteoir agus scríobhtar é láithreach; ní gá d'fho-bhloic bheaga fanacht go mbeidh an buifrín inmheánach lán. Nuair a bhíonn an taobh seolta ar fad díbrithe i sruth ceann mhoillithe, comhcheanglaítear iad ina bhloc iomlán agus scríobhtar `Content-Length` cruinn.

Díchódaithe corp iarratais a bhfuil `Content-Encoding` aige sula dtagann sé isteach in `Ctx::body()`. Glactar le dhá shraith ar a mhéad, díchódaithe in ord inbhéartach; ní fhéadfaidh an fhuinneog aonordaithe a bheith níos mó ná 8 MiB, agus ní fhéadfaidh an t-aschur díchódaithe a bheith níos mó ná `SrvCfg::max_body_len`. Ar chódú anaithnid nó ró-líonrach, aisghairtear `415`; ar shíneadh thar theorainn, aisghairtear `413`; ar fhhráma damáiste, aisghairtear `400`; i gcás HTTP/1.1, díbrítear an nasc tar éis earráide; i gcás HTTP/2 agus HTTP/3, athshocraítear an sruth reatha amháin.

## TLS

Nuair a bhíonn an gné `tls` ceadais, seol `hio_tls::TlsAcceptor` chuig `Server::with_tls`. Mura bhfuil ar siúl, ní mbaintear brí as TLS.

## HTTP/2

Ceadais an gné `h2`. Sa tógáil réamhshocraithe, ní chionnaítear ach HTTP/1.1, agus mura bhfuil ar siúl, ní mbaintear brí as aon ghné.

Scaiptear nascanna TLS de réir ALPN: má shuitear `h2`, téar isteach i nasc HTTP/2; má shuitear `http/1.1` nó mura shuitear aon phrótacal, téar isteach i HTTP/1.1; cuirtear aon phrótacal eile a dhúnadh. Déanann an tseirbhíseoir úsáid as tairiseach isteach chun liosta na bprótacal a thacaítear a dhíseartú:

```rust
// Liostaíonn socruithe seirbhíseora rustls na comhshocruithe ALPN a thacaíonn an tseirbhís seo.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Déanann nasc gan chriopteáil a fheachtáil ar réamhfhocal nasc HTTP/2, ag comparáid gach beartán agus ag stopaí ag an gcéad neamhréamhlú, mar sin ní gá d'iarata HTTP/1.1 ghearr fanacht le beartaí ina dhiaidh sula gceannóidh an léiritheoir HTTP/1.1; athcheadaítear na beartaí a fuartha le linn an fhéachtála ar an léiritheoir sin mar atá.

Léann an fheidhm láimhseála `Version::Http2` in iarata HTTP/2, agus leanann sí an chuid chéanna de `Ctx`, `Router`, `Response`, `StreamBody` agus `ChunkTx`. Codlaítear freagraí buafaithe mar fhram `HEADERS` amháin agus frâm `DATA` foighidte ag rialáil srutha; leanann freagraí sruthaithe barráire cinn déalaí sula n-eascrúfar an ceann, ansin roinnte gach bloic sonra de réir méid frâm an chomhpháirtigh agus fuinneoga sábháilte ar dhá leibhéal — nasc agus sruth; nuair a sheolann an comhpháirtí `RST_STREAM`, cuirtear an sruth sin as dá chéile láithreach, agus ar an gclár `ChunkTx::send` eile ar thaobh na gnó, filíonn `StreamClosed`. Sainníonn `SrvCfg::with_max_stream_limit` an teorainn uachtarach sruthanna comhfhreestala a fhoilsítear.

Ag an gcéad chéim shocrúcháin, sheolann an nasc `GOAWAY` a iompraíonn uimhir an chéad shrutha chaolaithe, díníonn sruthanna nua, fanann go dtí go n-críochnóidh na sruthanna a ghlactar leo; nuair a bhíonn an tábla sruthanna glan nó nuair a bhíonn an fuinneog dréanach istigh, cuirtear an nasc as.

## HTTP/3

Cuir an gné `h3` i bhfeidhm chun gluais QUIC agus an stac phrótacail HTTP/3 a cheangal; mura bhfuil ar siúl, ní bhíonn aon chód HTTP/3 nó QUIC sa tógáil.

Ceanglaíonn `Server::serve_h3` sochad UDP ag an seolad céanna a úsáideann an tascáil TCP, agus tairseanann sé an dá ghluais ag an am céanna. Téann nascanna HTTP/1.1 agus HTTP/2 thar TCP, téann nascanna QUIC thar UDP, agus tiontaítear i n-iarataí sruthanna HTTP/3. Roinneann an dá ghluais an céad `Router`, an céad shwitch shocrúcháin, agus an chuid chéanna de `Ctx`, `Response`, `StreamBody` agus `ChunkTx`: léann an fheidhm láimhseála `Version::Http3`, agus tá an iompar eile díreach mar an gcéanna le HTTP/1.1 agus HTTP/2. Leanann cinn déalaí freagra agus corpraí freagra sruthaithe an barráire scríobh-cinn agus an seméintice cealaícháin chéanna.

Nuair a chríochnaíonn aon lúib, stopann `serve_h3` na gluaiseacha eile agus filíonn an t-earráid a chuir deiridh orthu. Filíonn `Ok` do shocrúchán ginearálta agus críochnú dréanúcháin QUIC.

Caithfidh socruithe TLS QUIC `hio_h3::ALPN_H3` a liostáil. Nuair a bhíonn an tionscnóir eolais ar an bpointe deiridh trí `Alt-Svc`, ceanglaíonn sé le UDP ar an bport céanna.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

Cuirfidh `Server::with_alt_svc` agus `Response::with_alt_svc` `Alt-Svc: h3=":PORT"; ma=86400` le freagraí HTTP/1.1, HTTP/2 agus HTTP/3. Nuair atá réimse `alt-svc` cheana ar an bhfreagra, coinnítear an luach bunaidh; deireann ar phort 0. Má chríothaíonn iompróir cúlphróiseas QUIC, cuir isteach port an iompróra féin.

Nuair a sheolann an tionscnóir `STOP_SENDING` ar shruth an fhreagra, caitheann an comhfheidhmí scríofa HTTP/3 láithreach. Fuigheallann an comhfheidhmí scríofa an taobh glacach den chorp freagra, agus ar an gclár `ChunkTx::send` eile ar thaobh na gnó, filíonn `StreamClosed` láithreach, gan gá do ghléasán RPC sruthaithe fanacht ar iaratas nach gcríochnóidh sé riamh.

Le linn atosachú teata, iompraíonn pointí deiridh QUIC glúin agus uimhir chloige sa DCID a seoltar síos ag an tseirbhíseoir. Le cláir eBPF `SK_REUSEPORT`, cuirtear pacáistí giorrcheannt den ghlúin seo caite ar ais chuig an nsochad a bhíonn ina ábhraí ar a eochracha, agus leanann pacáistí Initial nua an glúin reatha. Tar éis don suíoc shocrúcháin a bhrú, seolann an pointe deiridh seo caite `GOAWAY` leis an gcéad uimhir srutha chaolaithe, díníonn sé iarataí nua, leanann sé á seirbhís ar gach sruth a ghlactar leis, agus scoileann nuair a bhíonn an pointe deiridh dréanaithe.
