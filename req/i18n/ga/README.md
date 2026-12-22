# hio_req

Cliant HTTP ar leith do shnáithín i hio.

Cuardaíonn sé URL le pocain cheangail, pacáistí HTTP/1.1, iolrú bealaí HTTP/2, HPACK, DNS, TLS agus JSON sa chéad chiseal, ach tá gach codán neamhspleách óna chéile: tá gach ceangal saor in aisce do chró amháin amháin, agus bhailítear stádas le `Rc`, `RefCell` agus `Cell`; níl sloc ná oibríochtaí adamhaí ar an gconair tábach.

Is féidir leis an gciseal uachtarach a scríobh `get`, `post` agus `.await` mar a dhang airíonn seirbhíseanna coitianta, ach athúsáideann an gciseal íochtarach fós an póca ceangail aonchoí agus ceangail iolrú bealaí; déantar iarmheán a chomhcheangal le `AsyncFn` ó Rust 2024, agus monamorfítear an slabhra iomlán ag an am cóimeála, gan `Box<dyn ...>` a ghineadh.

## Measúnú feidhmíochta

${ ./bench.md }

## Príomhthréithe

- Aon-chroí gan sloc: tá pocain cheangail, tábla sreang agus fuinneog sreafa modelaithe de réir úinéis thráite, gan iad a roinnt idir chróin.
- Athúsáid ceangail: athbhailítear ceangail HTTP/1.1 inéagair de réir suímh, agus cuirtear isteach sa phóca go huathoibríoch i ndiaidh `keep-alive` freagra a dréanadh; tá ceangail HTTP/2 bunaithe de réir suímh agus á n-athúsáid.
- Comhar ginearálta uathoibríoch: cuireann TLS `h2` agus `http/1.1` ar fáil de réir `AlpnPolicy`; roghnaítear iolrú bealaí nó pacáiste-ceangal de réir `alpn_protocol` i ndiaidh na lámhdháile; is féidir HTTP/2 a úsáid go díreach le aitheantas roimh aghaidh ar an bpleáin.
- Uaslódáil gan cóipeáil: téann `.body_file(file, offset, len)` trí `send_file` ar cheangal gan criptiú nó ar cheangal díghlasáilte ón ngnúth; ar TLS stáit-úsáideora, tiontaíonn sé go huathoibríoch ar léamh/dhátá criptithe, agus ní éaceálfar cosaint taifid ar chor ar bith.
- Glacadh gan cóipeáil: ní bhainíonn `chunk_managed` HTTP/2 ach aon chodán fráma pócaistithe; aistríonn HTTP/1.1 cóip amháin ón bhfuinneog léim ceangail agus cuireann sé an fuinneog ar ais go díreach.
- Iarmheán monamorfach: déanann `AsyncFn`, `Next`, `pipe` agus `Middleware` phíobáil gan clabhsáigh, agus innlíneáiltear athbhearta, amaisiú agus ceangal gléasúcháin ag an am cóimeála.
- Cosaint dhocht ar phacáistí: cónflict `Content-Length`, `Transfer-Encoding` in éineacht le `Content-Length`, ríoga obs-fold agus rioscaí cínití pacáistí eile glacadh go léir.
- JSON roghnach: ní chuirtear `sonic-rs` isteach ach nuair a bhíonn gné `json` cruthaithe, gan bhunábhar JSON ar an gcothromú réamhshocraithe.
- Réamhshocruithe comhghníomhaithe ábhair agus díchriptiú sruthaithe: nuair nach léiríonn an gairmthóir `accept-encoding` go sainráite agus nach n-úsáidtear `Range`/`HEAD`, seoltar `zstd, br, gzip` go huathoibríoch; déantar corp an fhreagartha a dhíchriptiú de réir a chéile in `chunk_managed`, `into_buf` agus `json`; coinníonn `auto_decompress(false)` na beidíní comhbhrúite bunaidh, agus má theipeann ar an díchriptiú, dronnaithear an nasc seachas é a aisghabháil chuig an bpiscín. Tá an gné `compress` cumasaithe go réamhshocraithe.

## Úsáid agus comhéadan

Oiread `examples/req_basic.rs` an sampla seo; déanann sé freagróir cothaith a thosú ar chúl-bhaile móide imighitheach, agus taispeánann sé iarmheán athbhearta, iarmheán ceangail gléasúcháin, `get`/`post` áitiúil tráite agus `into_buf` as chéile.

```rust
//! Taispeántas HTTP/1.1 ar chúl-bhaile móide imighitheach.
//!
//! Tosann an ríomhchlár ar fhreagróir cothaith istigh sa phróiseas, gearrann sé an chéad fhreagra go ciníoch ionas go mbeadh oibre ar an iarmheán athbhearta a dhéanamh,
//! ansin cuirtear iarrataí as a chéile trí chliant seicthe agus trí fheidhmeanna áisiúla áitiúla tráite.
//! Ní théann sé le soicéad dearfach ar aon nós, mar sin féadfaidh sé rith láithreach ar aon phlátafóirm.

use std::{
  cell::Cell,
  io::{Error as IoError, ErrorKind, Result as IoResult},
  net::Ipv4Addr,
  rc::Rc,
  time::Duration,
};

use hio_buf::{LocalBuf, LocalBufMut, WriteRentExt};
use hio_exec::{Executor, spawn_local};
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_req::mid::{RetryCfg, bearer_auth_mid, header_mid, retry_mid};
use hio_req::{ClientBuilder, get, install_default_client, post};
use hio_tcp::TcpListener;
use hio_trait::{AsyncReadRent, AsyncWriteRent, Clock, DriverCfg};

/// Is í an uimh mheasta is mó de shreang a léann an tseirbhéil taispeána ar aghaidh amháin.
const READ_CHUNK: usize = 4096;

/// Comhtháth freagra a fhaigheann an t-úsáideoir ón seirbhéil nuair atá an ceangal ag obair go ceart.
const BODY: &[u8] = b"hello from hio_req";

fn main() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("listener address");
    let first = Rc::new(Cell::new(true));
    let _server = spawn_local(async move {
      loop {
        let Ok((stream, _peer)) = listener.accept().await else {
          return;
        };
        let flag = Rc::clone(&first);
        drop(spawn_local(serve(stream, flag)));
      }
    });

    let client = ClientBuilder::new(Rc::clone(&driver))
      .with_clock(Rc::clone(&driver))
      .build()
      .expect("client");
    let url = format!("http://127.0.0.1:{}/demo", addr.port());

    // Tagann an chéad iarratas ar fhreagra gearrtha; osclaíonn an t-iarmheán athbhriathráil ceangal nua agus rithíonn sé go rithiúil.
    let resp = client
      .get(url.clone())
      .send_with(retry_mid(
        RetryCfg::new().with_delay(Duration::from_millis(1)),
      ))
      .await
      .expect("retried request");
    println!("retry status: {}", resp.status());
    let body = resp.into_buf().await.expect("retry body");
    println!("retry body: {}", String::from_utf8_lossy(body.as_slice()));

    // Ionsaíonn an t-iarmheán ceangail réimse amháin isteach in iarratas gnáth.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Úsáidtear an chliant réamhshocraithe áitiúil tráite ar an mbealach áisiúil.
    install_default_client(client);
    let body = get(url.clone())
      .header("x-demo", "convenience")
      .send()
      .await
      .expect("default get")
      .into_buf();
    println!("default get: {}", String::from_utf8_lossy(body.as_slice()));

    let body = post(url)
      .body_buf(b"payload".as_slice())
      .send()
      .await
      .expect("default post")
      .into_buf();
    println!("default post: {}", String::from_utf8_lossy(body.as_slice()));

    // Níl tógán an iarmhain ach luach gnáth; ní dhéanann an líne seo ach taispeáint go bhféadfaí luach cabhrach ceangail a thógáil gan cliant a bheith in áireamh.
    let _mid = header_mid("x-example", "value");
  });
}

/// Lean ar aghaidh ag léamh níos mó bíteanna isteach i `buf`; faigheann tú `false` nuair a bhíonn an t-ionsrád críochnaithe.
async fn fill<S: AsyncReadRent>(stream: &mut S, buf: &mut Vec<u8>) -> bool {
  let chunk = LocalBufMut::with_cap(READ_CHUNK);
  let (res, chunk) = stream.read(chunk).await;
  match res {
    Ok(0) => false,
    Ok(cnt) => {
      buf.extend_from_slice(&chunk.as_slice()[..cnt]);
      true
    }
    Err(_) => false,
  }
}

/// Léigh ceangal iarrata amháin agus faigh a fhaid.
async fn read_head<S: AsyncReadRent>(stream: &mut S, buf: &mut Vec<u8>) -> IoResult<usize> {
  loop {
    if let Some(pos) = buf.windows(4).position(|win| win == b"\r\n\r\n") {
      return Ok(pos + 4);
    }
    if !fill(stream, buf).await {
      return Err(IoError::from(ErrorKind::UnexpectedEof));
    }
  }
}

/// Freagair iarratas cothaith; gearrta an chéad fhreagra go ciníoch.
async fn serve<S: AsyncReadRent + AsyncWriteRent>(mut stream: S, first: Rc<Cell<bool>>) {
  let mut buf = Vec::new();
  loop {
    let Ok(head_end) = read_head(&mut stream, &mut buf).await else {
      return;
    };
    buf.drain(..head_end);
    if first.replace(false) {
      let _ = stream
        .write_all(LocalBuf::from_static(b"HTTP/1.1 200 OK\r\nContent-Len"))
        .await;
      return;
    }
    let mut out = format!(
      "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nX-Demo: yes\r\n\r\n",
      BODY.len()
    )
    .into_bytes();
    out.extend_from_slice(BODY);
    if stream
      .write_all(LocalBuf::copy_from_slice(&out))
      .await
      .0
      .is_err()
    {
      return;
    }
    let _ = stream.flush().await;
  }
}
```

## Geataí gnéithe

Níl aon spleáchas roghnach cruthaithe ar an réamhshocrú.

- `json`: cruthaíonn sé eancadú/díeancadú `sonic-rs`, agus cuireann sé `.json_body()`, `Response::json()` agus `DefaultResponse::json()` leis.
- `tls`: Cinnítear `hio_tls`, `rustls` agus `webpki-roots` i bhfeidhm, agus cuitear HTTPS, teistiméirí fréamhacha tógtha de chuid Mozilla, comhaontú ALPN, `ClientBuilder::with_tls_cfg` agus `with_root_cert` leis.

Níl gné neamhspleách `hio_req` ag kTLS: cinntear é ag `hio_tls/ktls` sa ghraf spleáchais. Tuairiscíonn `Client::ktls_conn_cnt()` agus `user_tls_size()` an díbharradh ar naisc shaoibhre.

Osclaítear i gcuid na n-ábhar spionta i `Cargo.toml` de réir riachtanas, mar shampla JSON agus TLS ag an am céanna: `features = ["json", "tls"]`.

## Cliant

Ghlacann `ClientBuilder::new(driver)` tiománaí; tar éis cothromú, faightear `Client` a ghrádófar. Ní mhéadaíonn grádú ach comhairimh aonair, agus roinneann gach lámhán an póca ceangail, an parséalaí agus an chomhláthas TLS.

Is paraiméadair ghinearálaithe iad uaireadóirí `Client<D, C = SystemClock>` agus `ClientBuilder<D, C = SystemClock>`; úsáidtear uaireadóir an chórais mar rogha réamhshocraithe.

Comhláthais ghinearálta:

- `with_timeout(Duration)`: teorainn réamhshocraithe don iarratas iomlán; is féidir le `.timeout()` a athrú faoi iarratas ar leith.
- `with_read_timeout(Duration)`: am folmha aonluachach do léamh, `None` mar rogha réamhshocraithe; cuimsíonn sé lámhdhéanta TLS, glacadh ceannteidil freagartha agus glacadh codánach an choirp, athshocraítear é go huathoibríoch gach uair a fhaightear sonraí, agus scriostar agus díbrítear go huathoibríoch naisc sháinnithe HTTP/2; féadfar é a shárú ar bhonn gach iarratais le `.read_timeout()`.
- `with_pool_cfg(PoolCfg)`: teorainneacha ceangail inéagair in aghaidh an suímh agus go huilíoch, agus am beatha ceangail inéagair.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` nó `H2PriorKnowledge`.
- `with_max_redirect(u32)`: 5 ar an réamhshocrú; nuair a chuirtear 0, ní leanfar atáthruithe.
- `with_resolver(Resolver)`: athraíonn sé an réiteoir DNS réamhshocraithe (luchtóidh sé socruithe DNS an chórais trí `load_system_cfg` mar rogha réamhshocraithe).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: athraíonn sé an t-uaireadóir a úsáidtear le haghaidh stampála ama folmha agus athraíonn sé paraiméadar uaireadóir an tógálaí go `C2`; i dtástálacha cinnte, cuirtear tiománaí ionsamhlaithe isteach.
- `with_tls_cfg(ClientConfig)`: úsáideann sé cumraíocht rustls iomlán a thógann an glaothóir (agus teistiméirí fréamhacha tógtha áadís); fós, cuirfear iallach ar `alpn_protocols` agus cuirfear baint eochrach tráchta i bhfeidhm le linn an tógála.
- `with_root_cert(der)`: cuireann sé bonn iontaofa DER amháin leis na teistiméirí fréamhacha tógtha de chuid Mozilla (`webpki-roots`).

Tá teistiméirí fréamhacha tógtha de chuid Mozilla (`webpki-roots`) cumasaithe mar rogha réamhshocraithe, mar sin ní gá aon chumraíocht bhreise chun suíomhanna coitianta HTTPS a iarraidh go díreach; más gá teistiméir sainshríofa nó CA príobháideach, féadfar bonn iontaofa a chur leis le `.with_root_cert(der)` nó cumraíocht a chomhshacáil go hiomlán le `.with_tls_cfg(cfg)`.

```rust
// Úsáid teistiméirí fréamhacha tógtha go díreach chun HTTPS poiblí a rochtain; chun CA príobháideach a úsáid, cuir bonn iontaofa leis le .with_root_cert(der)
let client = hio_req::ClientBuilder::new(driver.clone())
  .with_timeout(std::time::Duration::from_secs(30))
  .build()?;

let resp = client
  .post("https://example.com/api")
  .header("accept", "application/json")
  .body_buf(b"payload".as_slice())
  .send()
  .await?;
```

Cuireann `Client` `get`, `post`, `put`, `delete`, `head`, `patch`, `options` agus `request(method, url)` ar fáil. Tá modhanna `RequestBuilder<'a, D, C>` go léir slabhraite; úsáideann an URL agus na réimsí `Cow` chun ionchur an ghlaoiteora a iasachtú:

- `header(name, value)`: cuireann sé réimse leis; iompraítear gach ainm go miniclitir; féadfar `&str` a iasachtú don ainm agus don luach, agus stóráiltear iad go hinlíne má tá ocht nó níos lú réimse ann.
- `body_buf(impl IoBuf)`: aistrítear réamhchodán inléir chuig comhtháth ar an gcuimhne.
- `body_local(LocalBuf)`: seoltar an comhtháth ar an gcuimhne go díreach, gan aistriú.
- `body_file(file, offset, len)`: úsáidtear eatramh comhaid mar chomhtháth an iarratais.
- `timeout(Duration)`: athraíonn sé teorainn an iarratais seo.
- `read_timeout(Duration)`: sáraíonn sé an t-am folmha do léamh don iarratas seo.
- `json_body(&T)`: séasálann sé mar chomhtháth JSON agus socraíonn sé an cineál ábhair.
- `send()`: seolann sé ar an bpiothach réamhshocraithe.
- `send_with(mid)`: cuanann iarmheán eile lasmuigh de `Client::execute`.
- `into_request()`: parsálann sé an URL amháin agus faigheann tú `Request`, chun comhcheangal seirbhísí saincheaptha a éascú.

Nochtar ag `Response`:

- `status()`: `StatusCode`; féadfar `as_u16()` agus `reason()` a léamh, agus féadfar a chatagóir a chinneadh le `is_success()` / `is_bodyless()`.
- `header(name)`: lorgaíonn sé an chéad réimse de réir ainm, gan aird ar íos agus uachtar.
- `header_li()`: thugann sé iarnród gan aon alocaíocht a thaispeáin ar na réimsí go léir i gceannairde na líne.
- `chunk_managed()`: faigheann tú an chodán `LocalBuf` eile, agus faigheann tú `None` ag an deireadh.
- `into_buf()`: chomhcheanglaíonn sé an corp freagartha atá fágtha isteach in `LocalBuf`. Tá an chorp fhreagartha iomlán i seilbh ag freagra an chliaint réamhshocraithe; thugann a `into_buf()` an buafar ar ais go comhsyntróach, gan é a chur isteach i `Result` a thuilleadh.
- `json::<T>()`: dhíchrioptaíonn sé an chomhtháth fhreagra atá fágtha mar JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: léann nó coigeartaíonn sé go dinimiciúil an t-am folmha do glacadh na gcórp freagartha ina dhiaidh sin.

Is iad `Body`, `Method`, `StatusCode` agus `HeaderPair` cineálacha an choirp iarratais, an mhodha, an chód stádais agus na bpéirí ceannteidil, faoi seach; tagann `Method` agus `StatusCode` ó `hio_http_base::vocab` agus roinntear iad leis an bhfreastalaí. Deirtear le `custom_method(name)` a sheiceáil de réir chomhréire token RFC 9110, agus tugann sé ar ais leagan an mhodha agus an token bunaidh; athraíonn `method(name)` an tógálaí an modh go díreach.

## Iarmheán

Tá an iarmheán bunaithe ar `AsyncFn`: is é an seirbhís aon `AsyncFn(Request) -> Result<Response>`, agus is é an iarmheán `AsyncFn(Request, Next<&S>) -> Result<Response>`. Chuanghlaíonn `pipe` an dá rud, agus cuanann `Middleware` an toradh comhcheangailte go leanúnach; níl aon dháileadh dinimiciúil ar an slabhra iomlán.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Úsáideann iarmhain a theastaíonn comhláthas a stóradh `Mid`: déanann a mhodh `run` an tseirbhís inmheánach a bheith ina pharaiméad ghinearálta, mar sin ní gá do fheidhmeanna cabhracha cineál seirbhíse shonracha a ainmniú, agus fanann sé iomlán monamorfach.

- `retry_mid(RetryCfg)`: naidhmid ach modhanna cumhachtacha; athdhearcfaidh sé dhá uair mar rogha réamhshocraithe. Tacaíonn `RetryCfg` le `with_max_retry`, `with_delay` agus `with_backoff`; cuimsíonn an tomhas ionsuite `UnexpectedEof`, athshocrú naisc, píopa briste agus am as. Ní ndhéanfar iarracht arís ar iarratais nach féidir a nglór a ath-chur (mar shampla, comhad atá oscailte).
- `timeout_mid(Duration)`: teorainn do iarracht amháin; faigheann tú `ReqError::Timeout` má tá amaisiú ann.
- `header_mid(name, value)`: ionsaítear an réimse nuair atá iarratas gan é.
- `bearer_auth_mid(token)`: ionsaíonn sé `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

Nascann `Middleware::with` iarmheán `AsyncFn` amhach, agus nascann `Middleware::with_mid` tógán `Mid`; is féidir leibh iad a chomhcheangal i slabhra ilroinnte.

## Cliant Réamhshocraithe Áitiúil Tráite

Cuirtear cliant saini isteach ar an ngréasán reatha le `install_default_client(client)`, agus scriostar le `clear_default_client()`. Ansin is féidir leat feidhmeanna saora a ghlaoigh go díreach, gan gá cliant a bheith in áireamh i ngléas:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Áirítear sna feidhmeanna saora `get`, `post`, `put`, `delete`, `head`, `patch`, `options` agus `request(method, url)`; tugann siad `DefaultRequestBuilder` ar ais, agus tar éis an t-iarratas a sheoladh, faightear `DefaultResponse`. Sábháiltear an sliotán réamhshocraithe le `thread_local! { LazyCell<RefCell<Option<...>>> }`; ní dhéantar aon alocaíocht nuair nach bhfuil sé á úsáid.

Caithfidh an bhealach áisiúil seo cineál an tiománaí shonraigh a fhágáil amach, mar sin clabhsálfear fuíreall áitiúil ar gach glao; fanann `Client` seicthe agus an píobáil iarmhain iomlán gan aon chlabhsáil. Má níl cliant suite, faigheann tú `ReqError::NoDefaultClient` ar seoladh.

## Athúsáid Cheangail agus Comhar Ginearálta

Cuirtear naisc HTTP/1.1 isteach i `ConnPool` de réir suímh. Nuair a bhaintear an corp freagartha go hiomlán agus nuair atá `keep-alive` i bhfeidhm, cuirtear an t-iasacht ar ais sa pool le `mark_reusable`; má tá `Connection: close` sna ceannteidil iarratais, ní chuirtear ar ais sa pool é fiú má deir an freagra go bhfuil an nasc maireachtálach, agus scriostar é roimh ré; scriostar go díreach naisc a ghlactar mar earráid prótacail nó a théann in am. Glanann gabháil athchúrsach 1 Hz ar an ngníomhachtóir naisc shaoibhre atá imithe in éag; féadfar staid an phoill a fheiceáil le `Client::idle_conn_cnt()` agus `idle_site_cnt()`; is iad `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` agus `driver` na pointí breathnóireachta eile.

Koinnítear naisc HTTP/2 bunaithe ar shuíomh i mapáil aon-chroí; tá `H2Stream` neamhspleách ag gach iarratas ar an nasc céanna. Nuair a fhaigheann nasc `GOAWAY`, nuair a theipeann ar an tarchur nó nuair a dhúnfar é, baintear as an mapáil é sa chéad chuardach eile agus cruthaítear nasc nua de réir mar is gá; tá uasteorainn suíomhanna ag an mapáil, agus má sháraítear í, baintear na naisc nach bhfuil ar fáil ar dtús. Ríomhtar líon na sruthanna comhuaineacha de réir RFC 9113 §5.1.2 do shruthanna cláraithe: áirítear fós sruthanna a seol `END_STREAM` ón taobh áitiúil mar theilgean leathchloise, agus glacann siad suíomh ar thaobh an chomhraic go dtí go gcríochnóidh an taobh freagartha freisin. Díbrítear freagraí idirmheánacha `1xx` agus ní áirítear iad san uasteorainn chomhuaineach; athshocraítear `1xx` a bhfuil `END_STREAM` acu agus `1xx` a sháraíonn 8 mar earráid srutha; ní athsheoltar `te` ach nuair is `trailers` é a luach, agus ní chuirtear aon réimse eile a bhaineann leis an nasc ar an sorn. Áirítear fós `DATA` déanach ar shruth a dúnadh i bhfuinneog an naisc; aisíoctar a chion i mbaill ar leith de leath na fuaigne, díreach cosúil leis an mbealach glactha gnáth, agus ní mhéadaítear `WINDOW_UPDATE` le gach fráma.

Ag roghnú gnáth:

- Pleáin le `H2PriorKnowledge`: scaolann `TcpStream` go díreach, agus seolann aitheantas roimh aghaidh HTTP/2.
- Pleáin le straitéis eile: úsáid HTTP/1.1.
- TLS: tar éis an lámhach, léitear ALPN; má chomhroghnaítear `h2`, roinntear an sruth TLS agus téann sé isteach in HTTP/2; mura chomhroghnaítear `h2` le `H2PriorKnowledge`, tarraingítear earráid phrotacail ar ais láithreach; i gcás straitéisí eile, téitear ar ais go HTTP/1.1.

Nuair is litreacha IPv4 nó IPv6 í príomha an URL, ceanglaítear go díreach gan aon chuardach DNS; prósálfar príomhanna eile de réir Happy Eyeballs v2 ó RFC 8305: cuardaítear AAAA agus A go comhpharáidach, oiriúntar de réir chluain i n-eascra, cuirear an ceangal eile ar siúl gach 250 miliseconnd, agus buaíonn an ceann rithiúil chéanna agus cuirtear ceal ar iarrachtaí eile. Ní mheallfaidh faillíocht nó folamh ar chuardach aon chluain ceann eile.

Tá sriú atáthruithe ar 5 gán ar an réamhshocrú, agus tacaítear le 301, 302, 303, 307, 308. Tiontaíonn 303 agus 301/302 iarratas nach gcumhdaigh iarratas chun `GET` agus caitear comhtháth an iarratais, agus scriostar an réimse a dhúnann an chomhtháth sin; coinníonn 307/308 an modh agus comhtháth atá in athchruthú, agus má níl athchruthú indéanta, faigheann tú an fhreagra mar atá. Comhcheanglaítear `Location` choibhneasta de réir RFC 3986; coinníonn tagairt fragment amháin (`#fragment`) an bealach agus an tairiseach reatha, agus scriostar `authorization`, `cookie`, `proxy-authorization` agus `host` réamh i gcomhair bogadh trasfhoinse. Nuair a sroichtear sriú na n-aite, faigheann tú `ReqError::TooManyRedirect`; nuair a chuirtear `with_max_redirect` ar 0, ní leanfar atáthruithe, agus faigheann tú `3xx` freagra díreach.

## Leagan amach na gcomhad

- `src/client/`: cliant, tógálaí, iarratais agus freagraí, cliant réamhshocraithe agus dáileacht prótacail. Roinntear de réir freagrachta ina `mod.rs` (croílár an chliaint agus dáileacht prótacail), `builder.rs` (straitéisí an chliaint agus socrú TLS), `h2_pool.rs` (clár naisc iliomaithe agus glanadh naisc saora), `request.rs` (samhail iarratais agus tógálaí), `response.rs` (ceannteideal freagra agus corp freagra sruthaithe), `conn.rs` (tarchur agus cíos naisc), `redirect.rs` (atseoladh iarratais le haththreo), `default.rs` (cliant réamhshocraithe atá ar leith don snáithe).
- `src/mid.rs`: iarmheán `AsyncFn`, `Next`, `pipe`, `Middleware` agus athbhearta, amaisiú, ionseach ceangail.
- `src/auth.rs`: parsáil URL agus údarúocht 24 sheang inmheánach.
- `src/pool/`: carnadh naisc saora a rialaítear de réir suímh agus de réir an iomláin, in éineacht le crocaí athghabhála; roinntear ina `mod.rs` (straitéis), `inner.rs` (clár suímh agus carnadh LRU), `lease.rs` (láimhseán an charnáin agus cíosanna), `reclaim.rs` (crocaí athghabhála).
- `src/h1/`: radharc ar cheannteideal HTTP/1.1, léamh blocaithe agus códú iarratais; roinntear ina `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; tagann an chomhréiteacht ghinearálta agus an fhuinneog léitheoireachta ó `hio_http1`, agus ní choinníonn `scan.rs` ach an fóinn tanaí atá sainaitheanta do HTTP/1.1.
- `src/h2/`: iliomú cliant HTTP/2, rialú dhá-threo ar shruth, meaisín stádais srutha agus iontráil naisc; roinntear ina `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; tagann códú agus déchódú frámaí agus tairisigh ó `hio_h2::frame`.
- `src/error.rs`: `ReqError` aonair, agus cuirtear earráiteacha spleáchais ar aghaidh go hionann.
- `tests/client.rs`: cásanna tástála ón gceann go dtí an ceann eile do HTTP/1.1, HTTP/2, uaslódáil chomhaid, atáthruithe, JSON, iarmheán, cliant réamhshocraithe agus TLS.
- `tests/read_timeout.rs`: cásanna tástála: foighde gan ghníomh le linn léitheoireachta, athshocrú sruthanna mall, gearrthógáil chorpann mhór, oidhreacht aththreo agus baint naisc zombaí iliomaithe HTTP/2.
- `tests/h1.rs`: cásanna tástála do shcanadh teachtaireachtaí HTTP/1.1 agus anailís cheannteideal.
- `tests/h2.rs`: cásanna athbháis do eancadú/díchrioptaíocht HPACK, meaisín stádais frámaí, rialú sreafa, cealt agus tógáil.
- `tests/pool.rs`: cásanna tástála do chíosanna carnáin naisc, teorainn suímh agus athghabháil.
- `tests/miri_mem.rs`: cealt, athbhearta leath-phacáiste, cealt dá sraith, athbhailiú go nialas agus ailiú dhlús ceangal míle.

## Tástálacha

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Rithear cuid mhóide `tests/miri_mem.rs` faoi Tree Borrows Miri agus seiceáil bhocht foinse; ar Linux agus macOS, tógann cuid fhorgha fíor míle ceangal cothaith, agus priontáiltear `ktls_cnt`, `user_tls_size`, `rss_delta_kb` agus `kb_per_conn`, agus seiceáiltear go bhfilleann líon tásánach ar an gcéim tosaigh. Ar Linux le `ktls` cruthaithe agus an módúl `tls` lódáilte ag an ngnúth, ba chóir go mbeadh `ktls_cnt` ar 1000 agus `user_tls_size` ar 0; má thuairníonn, athraíonn sé ar TLS stáit-úsáideora, agus níl ach níos lú ná 2 KB in aghaidh an cheangail.

## Mionsonraí meastóireachta feidhmíochta

${ ./bench/detail.md }
