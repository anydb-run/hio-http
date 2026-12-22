# hio_req

Neach-dèanaimh HTTP leithid-sònraichte do shnàithleanan aig hio.

Tha e a' cur URL, poball cheanglaichean, teacsaidean HTTP/1.1, ioma-phasaidh HTTP/2, HPACK, DNS, TLS is JSON ann an aon èideadh, ach tha gach pàirt neo-eisimeileach: tha gach ceangal a' buntainn ri aon chrìoch a-mhàin, tha staid fo stiùir `Rc`, `RefCell` is `Cell`, chan eil sgrìoban no gnìomhan atomach air an t-slighe theth.

Faodaidh an ìre àrd `get`, `post` is `.await` a sgrìobhadh mar a nì clìant cumanta; tha an ìre shìos fhathast a' reusanachadh a' phoball aon chrìoich is ceanglaichean ioma-phasaidh; bidh an t-eadar-sreath a' cleachdadh `AsyncFn` Rust 2024 airson cruthachadh, tha an slabhraidh gu lèir air a monomorphachadh aig àm co-dhèanta, chan eil `Box<dyn ...>` ga chruthachadh.

## Deuchainn coileanaidh

${ ./bench.md }

## Prìomh fheartan

- Aon chrìoch gun sgrìoban: tha an t-seirbheis cheanglaichean, clàr sreathan is uinneagan srutha uile air an dealbhadh a rèir dligheis an eadarlinn, chan eil iad air an roinn eadar chrìochan.
- Reusanachadh ceanglaichean: tha ceanglaichean falamh HTTP/1.1 air an toirt air ais a rèir làraich, aon uair 's gu bheil freagairt `keep-alive` air a fhalamhachadh bidh iad air ais san t-seirbheis gu fèin-ghnìomhach; tha ceanglaichean HTTP/2 a' fuireach a rèir làraich is air an reusanachadh.
- Comh-sgrìobhadh protocol fèin-ghnìomhach: a' toirt `h2` is `http/1.1` gu TLS a rèir `AlpnPolicy`, a-rèir `alpn_protocol` tagh ceangal ioma-phasaidh no ceangal teacsaidean a chionn a' cheangail-dàimh; faodaidh "eòlas roimhe" HTTP/2 a bhith air a chleachdadh gu dìreach fo theacsa glan.
- Gun choipean a' cur suas: `.body_file(file, offset, len)` a' dol tro `send_file` air ceangal glan no ceangal far a bheil an cridhe a' dèanamh; air TLS staid-shiubhail, a' tilleadh gu leughadh/sgrìobhadh crioptach gu fèin-ghnìomhach, cha tèid dìon nan eachdraidhean a sheachnadh gu bràth.
- Gun choipean a' faighinn: `chunk_managed` HTTP/2 a' toirt air ais blacaichean frèim pobaill gu dìreach; HTTP/1.1 a' copadh cùl-phàirt bho uinneag-lughdadh a' cheangail is ga thilleadh sa bhad.
- Eadar-sreath monomorphaichte: `AsyncFn`, `Next`, `pipe` is `Middleware` a' dèanamh tiùb gun bhogsa, atharrachadh, fad-dhùil is ceàrnag-fosglaidh uile a' gabhail a-steach aig àm co-dhèanta.
- Dìon teacsaidean teann: cunntas `Content-Length` a' bannachd, `Transfer-Encoding` is `Content-Length` a' coimhead còmhla, obs-fold is bacadh iarrtasan – thèid gach cunnart dhiubh a dhiùltadh.
- JSON taghaidh: chan eil `sonic-rs` a' tighinn a-steach ach a-mhàin nuair a bhios `json` air a chur an sàs, chan eil buairean JSON ann an co-dhèantachd àbhaisteach.
- Co-rèiteachadh àbhaisteach susbaint agus dì-chomharrachadh sruthach: nuair nach eil an neach-gairm ag ainmeachadh `accept-encoding` gu soilleir agus nach eil e a' cleachdadh `Range`/`HEAD`, thèid `zstd, br, gzip` a chur gu fèin-ghluasadach; thèid susbaint an fhreagairt a dhì-chomharrachadh mean air mhean ann an `chunk_managed`, `into_buf` agus `json`; cumaidh `auto_decompress(false)` na baithean brùite thùsail, agus ma dh'fhàilligeas an dì-chomharrachadh, thèid an ceangal a dhruadh agus cha tèid a chur air ais don taigh-bùth. Tha am feart `compress` air a chur air gu h-àbhaisteach.

## Cleachdadh agus eadar-aghaidh

Tha an eisimpleir a leanas a' freagairt `examples/req_basic.rs`, a' cur air dòigh seirbheiseach fèin-shuidhichte air cùl-ùine mhochar, a' sealltainn eadar-sreath atharrachaidh, eadar-sreath ceàrnag-fosglaidh, `get`/`post` stèidh-eadarlinn is `into_buf` ann an òrdugh.

```rust
//! Sealladh HTTP/1.1 a' ruith air cùl-fhond mhochar cinnteach.
//!
//! Bidh an prògram a' cur air dòigh seirbheiseach keep-alive taobh a-staigh a' phròiseis, a' gearradh a' chiad fhreagairt gu fo-sheirbh airson gun bi obair aig an t-eadar-sreath atharrachaidh,
//! An uair sin a' cur iarrtasan tro chleamhnaiche le seòrsa is tro ghnàth-ghnìomhan cothromach stèidh-eadarlinn.
//! Cha b' eil an co-dhiugh a' bualadh seòrsa sam bith fìor, mar sin a' crìochnachadh sa bhad air gach loidhne-siostaim.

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

/// An àireamh as motha de bhiatan ann an leughadh aon-tìm leis an t-seirbheiseach seallaidh.
const READ_CHUNK: usize = 4096;

/// Bodhaig fhreagairt a thilleas an seirbheiseach às deidh ceangal a bhith stèidhichte.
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

    // Tha a' chiad iarrtas a' bualadh freagairt gearrte; tha an t-eadar-sreath atharrachaidh a' fosgladh ceangal eile is a' soirbheachadh.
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

    // Tha an t-eadar-sreath ceàrnag a' cur raon a-steach do iarrtas àbhaisteach.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Tha an slighe chothromach a' cleachdadh cleamhaighe stèidh-eadarlinn àbhaisteach.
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

    // Chan eil togalach an eadar-sreath ach luach àbhaisteach; chan eil an loidhne seo ach a' sealltainn gun urrainn luach taice ceàrnag a bhith air a thogail gun a bhith a' cumail cleamhaighe.
    let _mid = header_mid("x-example", "value");
  });
}

/// Leugh barrachd biatan is sgrìobh iad do `buf`, a' tilleadh `false` nuair a bhios an cur-a-steach a' crìochnachadh.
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

/// Leugh ceàrnag-iarrtais aon is a' tilleadh a dh'fhaid.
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

/// Seirbheis iarrtasan fèin-shuidhichte; tha a' chiad fhreagairt air a ghearradh gu fo-sheirbh.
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

## Smachd air feartan

Chan eil buairean taghaidh sam bith air an cur an sàs sa bhad.

- `json`: a' cur an sàs `sonic-rs` airson codachadh is dì-chodachadh, ag cur ris `.json_body()`, `Response::json()` is `DefaultResponse::json()`.
- `tls`: Cuidichidh e `hio_tls`, `rustls` agus `webpki-roots`, a' cur HTTPS, teisteanasan-creideis Mozilla togte, co-chomhairle ALPN, `ClientBuilder::with_tls_cfg` agus `with_root_cert` ris.

Chan eil feart `hio_req` fa leth aig kTLS: tha e air a dhearbhadh le `hio_tls/ktls` ann am mapa eisimeileachdan. Tha `Client::ktls_conn_cnt()` agus `user_tls_size()` a' toirt fios mu dhì-ùrlachd nan ceanglaichean saor.

Dùisg iad a rèir feum ann an buairean `Cargo.toml`, mar eisimpleir JSON is TLS aig an aon àm: `features = ["json", "tls"]`.

## Cleamhnaiche

`ClientBuilder::new(driver)` a' gabhail draibhear; aig a' chrìoch thògail gheibhear `Client` as urrainn ath-dhùblachadh. Chan eil an ath-dhùblachadh ach aon uair a' meudachadh cunntas iomraidh, tha gach clò a' roinn a' phoball cheanglaichean, an parsair is sònrachadh TLS.

Tha cloc `Client<D, C = SystemClock>` agus `ClientBuilder<D, C = SystemClock>` nam paramadairean coitcheann, agus mar àbhaist cleachdas iad cloc an t-siostaim.

Sònrachaidhean cumanta:

- `with_timeout(Duration)`: fad-dhùil àbhaisteach don iarrtas gu lèir; faodaidh `.timeout()` a chur air falbh a rèir iarrtais.
- `with_read_timeout(Duration)`: Ùine-earrann saor airson aon leughadh, mar àbhaist `None`; a' còmhdach làmh-lìonadh TLS, ceannartan freagairt agus gabhail pàirtean de chorp freagairt, a' ath-shuidheadh fèin gach turas a gheibhear dàta, a' dùnadh is a' toirt air falbh ceanglaichean sàmhach marbh HTTP/2 gu fèin-obrachail, `.read_timeout()` faidhe air a chur an àite airson gach iarrtas.
- `with_pool_cfg(PoolCfg)`: cuingeachadh as motha air ceanglaichean falamh a rèir làraich is air an t-siostam gu lèir, ùine beatha nan ceanglaichean falamh.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` no `H2PriorKnowledge`.
- `with_max_redirect(u32)`: àbhaisteach 5; nuair a thèid 0 a shuidheachadh, chan eil leantainn air ath-stiùir.
- `with_resolver(Resolver)`: Cuir an àite an t-solaraiche tarraing DNS àbhaisteach (mar àbhaist luchdaichidh e rèiteachadh DNS an t-siostaim tro `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: Cuir an àite an cloc a thathar a' cleachdadh airson stampaidhean-ama saor, agus atharraich paramadair cloc an togadair gu `C2`; ann an deuchainnean sùbhadh, cuir an draibhear samhlachail a-steach.
- `with_tls_cfg(ClientConfig)`: Cleachd làn chomharrachadh rustls a thog an neach-cuir (a' cur an àite nan teisteanasan-creideis togte); nuair a thèid a thogail, cuiridh e fhathast `alpn_protocols` an àite agus cuiridh e air fosgladh tarraing iuchraichean trafaig.
- `with_root_cert(der)`: Cuir crann-tiùna DER a bharrachd ris na teisteanasan-creideis Mozilla togte (`webpki-roots`).

Mar àbhaist, tha na teisteanasan-creideis Mozilla togte (`webpki-roots`) air an comasachadh; chan eil feum air rèiteachadh a bharrachd gus làraichean HTTPS cumanta a ruighinn. Ma tha feum agad air CA air a shoidhnigeadh fhèin no prìobhaideach, faodaidh tu `.with_root_cert(der)` a ghairm gus crann-tiùna a chur ris, no `.with_tls_cfg(cfg)` a chleachdadh airson làn-rèiteachadh a dhèanamh.

```rust
// Cleachd na teisteanasan-creideis togte gu dìreach gus HTTPS poblach a ruighinn; airson CA prìobhaideach, cuir .with_root_cert(der) ris gus crann-tiùna a chur ris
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

Tha `Client` a' toirt seachad `get`, `post`, `put`, `delete`, `head`, `patch`, `options` agus `request(method, url)`. Tha dòighean `RequestBuilder<'a, D, C>` uile slabhraidh; tha URL agus raointean a' gabhail `Cow` air inntrigeadh an neach-cuir a-steach:

- `header(name, value)`: Cuir raon ris; tionndaidhidh e ainm gu litrichean beaga gu h-iomlan; faodaidh ainm agus luach `&str` a ghabhail a-steach, agus ma tha nas lugha na 8 raointean, stòraichear iad ann an-lìne.
- `body_buf(impl IoBuf)`: a' copadh an ro-rèir ri-fhaicsneach gu bodhaig chuimhne.
- `body_local(LocalBuf)`: a' seòladh bodhaig chuimhne gu dìreach, gun choipean.
- `body_file(file, offset, len)`: a' cleachdadh eadar-rèim fìle mar bhodhaig iarrtais.
- `timeout(Duration)`: a' cur air falbh fad-dhùil an iarrtais seo.
- `read_timeout(Duration)`: Cuir an àite ùine-earrann saor leughaidh airson an iarrtais seo.
- `json_body(&T)`: a' cur an àite gu bodhaig JSON is a' suidheachadh seòrsa an t-ainmlich.
- `send()`: a' cur a-mach tro an t-siostam àbhaisteach.
- `send_with(mid)`: a' cuairteachadh eadar-sreath eile a-muigh `Client::execute`.
- `into_request()`: chan eil ach URL ga phàrsadh is `Request` ga thilleadh, freagairt don t-seirbheis dhut fhèin a thogail.

Tha `Response` a' nochdadh:

- `status()`: `StatusCode`; faodar `as_u16()` agus `reason()` a leughadh, agus `is_success()` / `is_bodyless()` a chleachdadh gus an seòrsa a dhearbhadh.
- `header(name)`: a' lorg a' chiad raon a rèir ainm, gun a bhith a' faireachdainn litir-mhòr no litir-bheag.
- `header_li()`: Tug seachad itearatar gun ghabhail-stòir a tha a' siubhal troimhe uile nan raointean ann an òrdugh loidhne.
- `chunk_managed()`: a' tilleadh an ath shuidhe de `LocalBuf`, a' tilleadh `None` aig a' chrìoch.
- `into_buf()`: Cruinnich corp freagairt a tha air fhàgail gu `LocalBuf`. Mar àbhaist, tha corp freagairt iomlan aig an neach-dèanaimh freagairt mu thràth; thugaidh `into_buf()` aige an t-sloc air ais sa bhad, gun `Result` a chur timcheall air.
- `json::<T>()`: a' dhioghalachadh a' bhodhaig fhreagairt a th' air fhàgail gu JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: Leugh no atharraich gu dinimigeach ùine-earrann saor airson gabhail ri corp freagairt san àm ri teachd.

Tha seòrsaichean corp iarrtais, modh agus còd-staid nan `Body`, `Method`, `StatusCode` agus `HeaderPair` fa leth; tha `Method` agus `StatusCode` bho `hio_http_base::vocab` agus tha iad air an roinn leis an t-seirbheis. Airson modhan leudachaidh, cleachd `custom_method(name)` gus dearbhadh a rèir gramaidic token RFC 9110; thugaidh e air ais caochladair modh agus an token tùsail. Atharraichidh `method(name)` an togadair an modh gu dìreach.

## Eadar-sreath

Tha an t-eadar-sreath stèidhichte air `AsyncFn`: is e `AsyncFn(Request) -> Result<Response>` an t-seirbheis, is e `AsyncFn(Request, Next<&S>) -> Result<Response>` an t-eadar-sreath. Tha `pipe` a' cruinneachadh an dà, tha `Middleware` a' cur an toraidh air adhart, chan eil sgaoileadh dinamis air an t-slabhraidh gu lèir.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Airson eadar-sreath a bheir sàbhaladh sònrachaidh, cleachd `Mid`: tha an dòigh `run` a' gabhail an t-seirbheis a-staigh mar pharamadair ghinearaiche, mar sin chan fheum gnàth-ghnìomhan taice seòrsa sònraichte an t-seirbhis a ainmeachadh, fhathast gu tur monomorphaichte.

- `retry_mid(RetryCfg)`: Feuch modhan cumhachdach a-rithist a-mhàin; mar àbhaist feuchaidh e dà thuras. Tha `RetryCfg` a' toirt taic do `with_max_retry`, `with_delay` agus `with_backoff`; tha dearbhadh togte ann airson `UnexpectedEof`, ath-shuidheachadh ceangail, briseadh pìoba agus ùine-earrann. Cha tèid iarrtasan le corp freagairt nach gabh ath-chur (leithid faidhle fosgailte) a dhèanamh a-rithist.
- `timeout_mid(Duration)`: fad-dhùil aon ùine, a' tilleadh `ReqError::Timeout` nuair a bhios e a' sàbhadh.
- `header_mid(name, value)`: a' cur a-steach nuair a tha an raon a dhìth.
- `bearer_auth_mid(token)`: a' cur `authorization: Bearer <token>` a-steach.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

Tha `Middleware::with` a' ceangal eadar-sreath `AsyncFn` tùsail, tha `Middleware::with_mid` a' ceangal togalach `Mid`, faodar an dà a chruinneachadh gu mullach.

## Cleamhnaiche stèidh-eadarlinn àbhaisteach

`install_default_client(client)` a' cur cleamhnaiche sònraichte an sàs air an eadarlinn is làrach a th' ann, `clear_default_client()` a' glanadh. An uair sin faodaidh tu gnàth-ghnìomhan saora a ghairm gu dìreach, chan fheum cleamhnaiche a chumail gu soilleir:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Am measg nan gnìomhan saor tha `get`, `post`, `put`, `delete`, `head`, `patch`, `options` agus `request(method, url)`, a thugaidh air ais `DefaultRequestBuilder`; às dèidh an cur, gheibhear `DefaultResponse`. Cleachdas an t-sloc àbhaisteach `thread_local! { LazyCell<RefCell<Option<...>>> }` airson an stòradh; mura tèid a chleachdadh, cha tèid stòr a thoirt seachad.

Tha an t-slighe chothromach seo a' feumachdainn seòrsa an draibhear a ghlanadh, mar sin a' cur aon bhogsa de fhutur ionadail aig gach gairm; tha `Client` le seòrsa agus an siostam eadar-sreath gu lèir a' cumail gun bhogsa. Cha b' eil cleamhnaiche stèidhte, a' tilleadh `ReqError::NoDefaultClient` aig cur a-mach.

## Reusanachadh ceanglaichean is comh-sgrìobhadh protocol

Cuiridh e ceanglaichean HTTP/1.1 a-steach do `ConnPool` a rèir làraich. Nuair a bhios corp freagairt air a fhalamh gu tur agus `keep-alive` fhathast dligheach, thèid an cead a thilleadh don t-sloc le `mark_reusable`; ma tha `Connection: close` ann an ceannart an iarrtais, cha tèid a thilleadh don t-sloc fiù 's ma tha am freagairt ag ràdh gum bi an ceangail maireannach; thèid ceanglaichean a thèid a thrèigsadh ro làimh, a bhios le mearachd phròtacail no a bhios seachad air ùine-earrann a dhùnadh sa bhad. Nì easgann glanadh 1 Hz air an eacarsaich ceanglaichean saor a tha seann-fhasanta a sguabadh às; faodar `Client::idle_conn_cnt()` agus `idle_site_cnt()` a chleachdadh gus staid an t-sloc fhaicinn; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` agus `driver` nan slighean-tomhais eile.

Tha ceanglaichean HTTP/2 air an gleidheadh a rèir làrach-lìn ann am mapa aon-chridhe, agus tha `H2Stream` fa leth aig gach iarrtas air an aon cheangal. An dèidh don cheangal `GOAWAY`, call a' chumhaich, no dùnadh fhaighinn, thèid a thoirt às a' mhapa san ath lorg agus cruthaichidh e ceangal ùr ma tha feum air; tha uachdar-làrach air a' mhapa, agus nuair a thèid sin a bhriseadh, thèid ceanglaichean nach gabh cleachdadh a chur às an toiseach. Tha an àireamh de shruthan co-shìnte air a cunntadh a rèir RFC 9113 §5.1.2 airson sruthan clàraichte: tha sruthan aig a bheil `END_STREAM` air a chur gu tùsail fhathast air an cunntadh mar letheach-dhùinte, a' gabhail àite an taobh eile gus an crìochnaich an taobh freagairt cuideachd. Thèid freagairtean eadar-mheadhanach `1xx` a chur às agus cha tèid an cunntadh san uachdar-ràmh co-shìnte; thèid `1xx` le `END_STREAM` agus barrachd air 8 `1xx` uile a ath-shuidheachadh mar mhearachd srutha; thèid `te` a chur air adhart a-mhàin nuair a tha a luach `trailers`, agus cha tèid na raointean ceangail eile a chur air an uèir. Tha `DATA` fadalach air srutha a chaidh a dhùnadh fhathast air a cunntadh san uinneag cheangail, agus thèid a chuibhreann a thilleadh ann am buidhnean leth-uinneige dìreach mar a thachras air slighe gabhail àbhaisteach, gun `WINDOW_UPDATE` a mheudachadh frèam air frèam.

Nuair a thathar a' taghadh protocol:

- Teacsa glan le `H2PriorKnowledge`: a' briseadh `TcpStream` gu dìreach, a' cur "eòlas roimhe" HTTP/2.
- Teacsa glan le pòla eile: cleachd HTTP/1.1.
- TLS: An dèidh an làmh-sgrìobhaidh, leugh ALPN; ma thèid `h2` a cho-rèiteachadh, roinn an sruth TLS agus thèid a-steach do HTTP/2; mura tèid `h2` a cho-rèiteachadh le `H2PriorKnowledge`, till mhearachd phròtacail sa bhad; airson ro-innleachdan eile, tilleadh gu HTTP/1.1.

Nuair a tha òstachd an URL na shuidheachadh IPv4 no IPv6, ceangal gu dìreach, gun lorg DNS; airson òstachdan eile, dealaich a rèir Happy Eyeballs v2 RFC 8305: lorg AAAA is A ann an t-àite, cruinnich a rèir gin, tog an ath cheangal gach 250 ms, buannachas a' chiad fhear soirbheachail is cealaich nan tagra eile. Ma dh'fhaileas lorg gin, chan eil e a' gabhail a' chin eile.

Ath-stiùir àbhaisteach, 5 leap ann am farsaing; taic ri 301, 302, 303, 307, 308. Iarrtasan neo-idempotent air 303 is 301/302 air an tionndadh gu `GET` is bodhaig an iarrtais air a chall, a' toirt air falbh cuideachd raon a' mion-sgrùdadh air a' bhodhaig sin; bidh 307/308 a' cumail a' dhòigh is bodhaig iarrtais rim cur a-rithist, ma chan urrainn a chur a-rithist, tilleadh an fhreagairt mar a bha i. `Location` choimeasach air a chruinneachadh a rèir RFC 3986, taghadh bloigh `#fragment` a-mhàin a' cumail an t-seòladh is an sreang-lorg, leap eadar ginearan a' toirt air falbh `authorization`, `cookie`, `proxy-authorization` is `host` a bh' ann roimhe. Nuair a bhios na leap air an cleachdadh, a' tilleadh `ReqError::TooManyRedirect`; nuair a tha `with_max_redirect` air 0 a shuidheachadh, chan eil leantainn, a' tilleadh freagairt `3xx` gu dìreach.

## Còrdadh nan faidhle

- `src/client/`: an cliant, an togair, iarrtasan agus freagairtean, an cliant àbhaisteach agus sgaoileadh phròtacalan. Air a roinn a rèir uallach ann an `mod.rs` (cridhe a' chliant agus sgaoileadh phròtacalan), `builder.rs` (poileasaidhean a' chliant agus rèiteachadh TLS), `h2_pool.rs` (clàr nan ceanglaichean ioma-ghleusaidh agus glanadh nan ceanglaichean fuasgailte), `request.rs` (modal iarrtais agus an togair), `response.rs` (ceannan freagairt agus corp freagairt sruthach), `conn.rs` (ceadachadh agus màl cheanglaichean), `redirect.rs` (ath-sgrìobhadh ath-stiùiridhean), agus `default.rs` (an cliant àbhaisteach a tha an urra ri snàithlean).
- `src/mid.rs`: eadar-sreath `AsyncFn`, `Next`, `pipe`, `Middleware` is atharrachadh, fad-dhùil, cead a-steach ceàrnag.
- `src/auth.rs`: pàrsadh URL is àrd-ùdar 24 bhàth sgeama.
- `src/pool/`: stòl cheanglaichean fuasgailte air a smachdachadh a rèir làrach agus iomlanachd, le eas-bhualaidhean ath-ghlacadh, air a roinn ann an `mod.rs` (poileasaidh), `inner.rs` (clàr làraichean agus cruach LRU), `lease.rs` (làimhseachain stòil agus màl), agus `reclaim.rs` (eas-bhualaidhean ath-ghlacadh).
- `src/h1/`: sealladh ceannan HTTP/1.1, leughadh bloighean agus còdachadh iarrtasan, air a roinn ann an `scan.rs`, `head.rs`, `conn.rs`, agus `encode.rs`; tha an gramaire choitcheann agus an t-sreap leughaidh bho `hio_http1`, agus chan eil `scan.rs` a' cumail ach còmhdach tana a tha sònraichte do HTTP/1.1.
- `src/h2/`: ioma-ghleusadh cliant HTTP/2, smachd sruth dà-thaobhach, inneal-staid srutha agus puing inntrigidh ceangail, air a roinn ann an `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, agus `stream.rs`; tha còdachadh is de-chòdachadh fhrèaman agus seasmhachain bho `hio_h2::frame`.
- `src/error.rs`: `ReqError` aon, a' cur mearachdan buairean air adhart gu soilleir.
- `tests/client.rs`: cùisean deireadh gu deireadh air HTTP/1.1, HTTP/2, cur fìle suas, ath-stiùir, JSON, eadar-sreath, cleamhnaiche àbhaisteach is TLS.
- `tests/read_timeout.rs`: cùis-deuchainn airson crìoch-àm leughaidh gun ghnìomh, ath-shuidheachadh sruthan slaodach, gearradh corp mòr, ghabhaltachd ath-stiùiridh, agus cur às do cheanglaichean ioma-ghleusaidh HTTP/2 a tha air fàs mar chorp marbh.
- `tests/h1.rs`: cùis-deuchainn airson sgrùdadh phacaidan HTTP/1.1 agus mìneachadh cheannan.
- `tests/h2.rs`: cùisean atharrachaidh air codachadh/dhioghalachadh HPACK, inneal staid frèim, smachd srutha, cealachadh is cuairt.
- `tests/pool.rs`: cùis-deuchainn airson màl stòl cheanglaichean, uachdar-ràmh làraichean, agus ath-ghlacadh.
- `tests/miri_mem.rs`: cealachadh, atharrachadh leth-phacaid, cealachadh dà cheud sreath, glanadh air 0 is deuchainn dùmhlachd mìle cheangal.

## Deuchainnean

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Tha pàirt mhochar `tests/miri_mem.rs` a' ruith fo Tree Borrows is dearbhadh tùis teann Miri; tha pàirt fhìor an loopback a' togail mìle ceangal fèin-shuidhichte air Linux is macOS, a' clò-adharc `ktls_cnt`, `user_tls_size`, `rss_delta_kb` is `kb_per_conn`, is a' dearbhadh gun till a' chunntas lorgairean chun an toiseach. Nuair a tha `ktls` air a chur an sàs air Linux is modull `tls` air a luchdadh leis a' chridhe, bu chòir `ktls_cnt` a bhith 1000, `user_tls_size` 0; ma dh'fhaileas, tilleadh do TLS staid-shiubhail, nas lugha na 2 KB gach ceangal.

## Mion-fhiosrachadh measaidh coileanaidh

${ ./bench/detail.md }
