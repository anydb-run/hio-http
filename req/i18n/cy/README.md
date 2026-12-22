# hio_req

Gweithiwr HTTP lleol-dedwydd hio.

Mae'n rhoi URL a phŵl cysylltiadau, negeseun HTTP/1.1, amhledefu HTTP/2, HPACK, DNS, TLS a JSON ar yr un haen, ond mae pob rhan yn annibynnol ar y llall: mae pob cysylltiad yn perthyn i gorn unigol yn unig, mae cyflwr yn cael ei reoli gan `Rc`, `RefCell` a `Cell`, ac nid oes loci nac gweithrediadau atomig yn y llwybr poeth.

Gall haen uwch ysgrifennu `get`, `post` a `.await` yn yr un fath â chlytun cyffredin, tra bod yr haen isaf yn parhau i aildefnyddio pŵl cysylltiadau core-sengl a chysylltiadau amhledefedig; mae cyfrwng yn cael ei gyfuno gyda `AsyncFn` Rust 2024, mae'r gadwyn cyfan yn cael ei unffurfio ar amser cyfieithu, heb gynhyrchu `Box<dyn ...>`.

## Gwerthusiad perfformiad

${ ./bench.md }

## Nodweddau craidd

- Heb loci mewn un crn: mae pŵl cysylltiadau, tabl llifo a ffenestri llif wedi'u modelio yn ôl berchenwaith llinell, heb eu rhannu ar draws crnniau.
- Aildefnyddio cysylltiad: mae cysylltiadau anweithredol HTTP/1.1 yn cael eu haildolen yn ôl safle, yn dychwelyd yn awtomatig i'r pŵl ar ôl gwaddo ateb `keep-alive`; mae cysylltiadau HTTP/2 yn parhau yn ôl safle ac yn cael eu haildefnyddio.
- Negosïadu protocol yn awtomatig: mae TLS yn darparu `h2` a `http/1.1` yn ôl `AlpnPolicy`, ar ôl y dweud llaw mae `alpn_protocol` yn dewis amhledefu neu gysylltiad neges; mewn testun plaen gellir defnyddio gwybodaeth flaenorol HTTP/2 yn uniongyrchol.
- Ugweld sero-gopïo: mae `.body_file(file, offset, len)` yn mynd trwy `send_file` ar gysylltiad testun plaen neu gario gnoch; ar TLS sefyllfa defnyddiwr, yn dychwelyd yn awtomatig at darllen a sgrifennu amgrymedig, byth yn osgoi tarian record.
- Dderbyniad sero-gopïo: mae `chunk_managed` HTTP/2 yn dychwelyd darnau ffram pŵliedig yn uniongyrchol; mae HTTP/1.1 yn copïo o ffenestr darllen y cysylltiad ac yn dychwelyd y ffenestr ar unwaith.
- Cyfrwng unffurfiedig: mae `AsyncFn`, `Next`, `pipe` a `Middleware` yn ffurfio pibell sero-bosio, mae ail-geisio, terfyn amser a phen dilysu yn cael eu hollineu ar amser cyfieithu.
- Diogelwch neges yn anhyblyg: mae risgiau cwilchwristig cais fel `Content-Length` gwrthdrawodol, `Transfer-Encoding` a `Content-Length` yn cyd-daro, obs-fold a phrydlun arall yn cael eu gwrthod.
- JSON dewisol: dim ond pan fo nodwedd `json` wedi'i gychwyn fydd `sonic-rs` yn cael ei gyflwyno; nid oes dibyniaeth JSON yn yr adeilad diofyn.
- Rhwymedigaeth cynnwys rhagosodol a dadgrymu llifol: pan nad yw'r galwch yn datgan `accept-encoding` yn amlwg ac nad yw'n defnyddio `Range`/`HEAD`, anfonir `zstd, br, gzip` yn awtomatig; datgryptir corff yr ymateb yn ychwanegol o fewn `chunk_managed`, `into_buf` a `json`; mae `auto_decompress(false)` yn cadw'r bythau cywasgedd gwreiddiol, ac mae methu â dadgrymu yn halogi'r cysylltiad heb ei adfyrru i'r pwll. Mae'r nodwedd `compress` ar gael yn ddiofyn.

## Defnydd a rhyngwynebau

Mae'r enghraifft ganlynol yn cyfateb i `examples/req_basic.rs`, yn dechrau gweinydd cynnal-gyrfain ar ôl-ddiwythiant simwleiddiedig penderfynol, yn dangos cyfrwng ail-geisio, cyfrwng pen dilysu, `get`/`post` llinell-leol a `into_buf` yn olynol.

```rust
//! Dangos HTTP/1.1 sy'n rhedeg ar ôl-ddiwythiant simwleiddiedig penderfynol.
//!
//! Mae'r rhaglen yn dechrau gweinydd cynnal-gyrfain o fewn y broses, yn torri'r ateb cyntaf yn bwysig i roi gwaith i'r cyfrwng ail-geisio,
//! yna anfon caeiau drwy glytun arweddol a ffwythiannau lleol cyfleus llinell.
//! Dim cysylltu â chyd-destun gwirionyn, felly gellir ei orffen ar unrhyw platfform ar unwaith。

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

/// Nifer mwyaf o deiniadau mae'r gweinydd yn eu darllen ar yr unwaith。
const READ_CHUNK: usize = 4096;

/// Corff yr ateb a ddarperir gan y gweinydd ar ôl i'r cysylltiad fod yn weithredol。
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

    // Mae'r cais cyntaf yn cyfarfod ateb toriedig; mae'r cyfrwng ail-geisio yn agor cysylltiad newydd ac yn llwyddo。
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

    // Mae'r cyfrwng pen yn chwythu maes at gais arferol。
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Mae'r llwybr cyfleus yn defnyddio'r clytun ddiofyn llinell-leol。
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

    // Mae'r adeiladwr cyfrwng yn werth arferol; mae'r rhes hon yn dangos bod modd adeiladu gwerth arwrpen pen heb dal clytun。
    let _mid = header_mid("x-example", "value");
  });
}

/// Yn parhau darllen mwy o deiniadau at `buf`, yn dychwelyd `false` ar ddiwedd yr ateb。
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

/// Darllen pen cais a dychwelyd ei hyd。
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

/// Gwasanaethu cais cynnal-gyrfain; yr ateb cyntaf yn cael ei dorri yn bwysig。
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

## Rheoli nodweddion

Dim dibyniaeth dewisol yn cael ei chychwyn yn ddiofyn。

- `json`: yn chychwyn `sonic-rs` am amgrymu ac dadgrymu, yn ychwanegu `.json_body()`, `Response::json()` a `DefaultResponse::json()`。
- `tls`: yn actifadu `hio_tls`, `rustls` a `webpki-roots`, gan ychwanegu HTTPS, tystysgrifau gwreiddiol Mozilla mewnol, cyfarchiad ALPN, `ClientBuilder::with_tls_cfg` a `with_root_cert`.

Nid oes gan kTLS nodwedd `hio_req` annibynnol: penderfynir gan `hio_tls/ktls` yn y graff ddibyniaeth. Mae `Client::ktls_conn_cnt()` a `user_tls_size()` yn adrodd am ddatgloi cysylltiadau gwag.

Agor yn ôl anghenion ym mysg y dibyniaethau yn `Cargo.toml`, er enghraifft chychwyn JSON a TLS ar yr un pryd: `features = ["json", "tls"]`。

## Clytun

Mae `ClientBuilder::new(driver)` yn derbyn gyfrwr, ar ôl adeiladu caiff `Client` a ellir ei gopïo。Mae copïo yn codi cyfrif cyfeirio unwaith yn unig; mae pob llawen yn rhannu pŵl cysylltiadau, dadgrynyddwr a chynllun TLS。

Mae cloc `Client<D, C = SystemClock>` a `ClientBuilder<D, C = SystemClock>` yn baramedr generig, ac fe ddefnyddir cloc y system yn ddiofyn.

Sefydlogau cyffredin:

- `with_timeout(Duration)`: terfyn ddiofyn y cais cyfan; mae `.timeout()` yn gallu ei gorwedd ar gyfer pob cais。
- `with_read_timeout(Duration)`: amser terfyn gwag darllen unwaith, yn ddiofyn `None`; mae'n drosi cydymffurfio TLS, penodau ymateb a derbyn blociau corff ymateb, gan ailosod yn awtomatig bob tro y derbynnir data, cau a gwaredu cadwyni llonyw HTTP/2 yn awtomatig, a gellir drosi gan `.read_timeout()` fesul gofyniad.
- `with_pool_cfg(PoolCfg)`: terfyn cysylltiadau anweithredol ar gyfer pob safle a chyffredinol, amser byw anweithredol。
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` neu `H2PriorKnowledge`。
- `with_max_redirect(u32)`: 5 yn ddiofyn; pan fo'n 0 nid yw'n dilyn ailgyfeirio。
- `with_resolver(Resolver)`: yn disodli'r datryswr DNS diofyn (mae'n lwytho cyfluniad DNS y system drwy `load_system_cfg` yn ddiofyn).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: yn disodli'r cloc a ddefnyddir ar gyfer stampiau amser gwag, ac yn newid paramedr cloc yr adeiladwr i `C2`; mae hyn yn pennu'r gyriant ffug a drosglwyddir mewn profion penodol.
- `with_tls_cfg(ClientConfig)`: yn defnyddio cyfluniad rustls cyflawn a adeiladwyd gan y galwr (gan ddisodli'r tystysgrifau gwreiddiol mewnol); wrth adeiladu, bydd yn drosi `alpn_protocols` a galluogi echdynnu allweddion traffig.
- `with_root_cert(der)`: yn ychwanegu un mynwent ymddiriedaeth DER at y tystysgrifau gwreiddiol Mozilla mewnol (`webpki-roots`).

Yn ddiofyn, mae'r tystysgrifau gwreiddiol Mozilla mewnol (`webpki-roots`) yn cael eu hariannu, felly gellir gofyn am safleoedd HTTPS cyffredin heb gyfluniad ychwanegol; os oes angen CA hunan-lofnodedig neu breifat, gellir galw `.with_root_cert(der)` i ychwanegu mynwent ymddiriedaeth, neu `.with_tls_cfg(cfg)` i addasu'r cyfluniad yn llwyr.

```rust
// Defnyddio'r tystysgrifau gwreiddiol mewnol yn uniongyrchol i gyrchu HTTPS cyhoeddus; ar gyfer CA preifat, galw .with_root_cert(der) i ychwanegu mynwent ymddiriedaeth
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

Mae `Client` yn darparu `get`, `post`, `put`, `delete`, `head`, `patch`, `options` a `request(method, url)`. Mae dulliau `RequestBuilder<'a, D, C>` i gyd yn gadwynol, ac mae'r URL a'r meysydd yn defnyddio `Cow` i fentho o fewnbwn y galwr:

- `header(name, value)`: yn ychwanegu maes; mae'r enw yn cael ei drawsnewid i lythrennau bach yn gyson; gellir benthycio enw a gwerth fel `&str`, ac os nad oes mwy na 8 maes, caiff eu storio'n fewnol.
- `body_buf(impl IoBuf)`: yn copïo blaenaf weithredol i gorff atgoffa。
- `body_local(LocalBuf)`: yn trosglwyddo'r gorff atgoffa yn uniongyrchol, dim mwy copïo。
- `body_file(file, offset, len)`: yn defnyddio rhaniad ffeil fel corff y cais。
- `timeout(Duration)`: yn gorwedd terfyn y cais hwn。
- `read_timeout(Duration)`: yn drosi amser terfyn gwag darllen ar gyfer y gofyniad presennol.
- `json_body(&T)`: yn seiladu fel corff JSON ac yn gosod math cynnwys。
- `send()`: yn anfon trwy'r pibell ddiofyn。
- `send_with(mid)`: yn rhapio haen cyfrwng arall yn allanol i `Client::execute`。
- `into_request()`: yn dadgrymu URL yn unig a dychwelyd `Request`, yn addas ar gyfer cyfuno gwasanaeth cyfnewidiol。

Mae `Response` yn datgelu:

- `status()`: `StatusCode`, y gellir ei ddarllen drwy `as_u16()` a `reason()`, a defnyddio `is_success()` / `is_bodyless()` i benderfynu ei gategori.
- `header(name)`: yn chwilio am y maes cyntaf yn ôl enw, heb sylwedd i lythyr。
- `header_li()`: yn dychwelyd iteradur heb neilltuo sy'n treiddio drwy'r holl feysydd yn ôl y drefn linol.
- `chunk_managed()`: yn dychwelyd darn `LocalBuf` nesaf, yn dychwelyd `None` ar ddiwedd。
- `into_buf()`: yn uno'r gweddill o gorff ymateb i un `LocalBuf`. Yn ddiofyn, mae ymateb y gweithiwr eisoes yn dal y corff ymateb cyfan, felly mae ei `into_buf()` yn dychwelyd y buffer yn gyfnewidol heb ei lapio mewn `Result`.
- `json::<T>()`: yn dadgrymu'r gorff ateb sy'n weddill i JSON。
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: yn darllen neu'n addasu'n ddeinamig amser terfyn gwag ar gyfer derbyn y corff ymateb sy'n dilyn.

Mae mathau'r corff gofyniad, y dull a'r cod statws yn `Body`, `Method`, `StatusCode` a `HeaderPair` yn y drefn honno; mae `Method` a `StatusCode` yn dod o `hio_http_base::vocab` ac yn cael eu rhannu â'r gweinydd. Ar gyfer dulliau estynedig, defnyddiwch `custom_method(name)` i wirio yn erbyn gramadeg token RFC 9110, gan ddychwelyd amrywiad y dull a'r token gwreiddiol; mae `method(name)` yr adeiladwr yn disodli'r dull yn uniongyrchol.

## Cyfrwng

Mae cyfrwng yn seiliedig ar `AsyncFn`: gwasanaeth yw unrhyw `AsyncFn(Request) -> Result<Response>`, mae cyfrwng yn `AsyncFn(Request, Next<&S>) -> Result<Response>`。Mae `pipe` yn cyfuno'r ddau, mae `Middleware` yn parhau i rhapio'r canlyniad cyfunedig; dim dosbarthiad dinamig yn y gadwyn gyfan。

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Defnyddiwch `Mid` i weithredu cyfrwng sy'n rhaid storio cynllun: mae ei ddull `run` yn gymhwyso'r gwasanaeth mewnol fel paramedr cyffredin, felly nid oes rhaid i weithfynion arwrpen enwi math gwasanaeth penodol, ac yn dal yn unffurf yn llwyr。

- `retry_mid(RetryCfg)`: yn ailgeisio dim ond dulliau pwerol; yn ddiofyn, ceisir ddwywaith. Mae `RetryCfg` yn cefnogi `with_max_retry`, `with_delay` a `with_backoff`, ac mae'r meini prawf mewnol yn drosi `UnexpectedEof`, ailsefydlu cysylltiad, torri pibell ac amseroedd terfyn. Ni chaiff gofyniadau â chorff ymateb na ellir ei ailchwarae (fel ffeil agored) eu hailgeisio.
- `timeout_mid(Duration)`: terfyn un gais; os terfyn yn cael ei chyrchu, yn dychwelyd `ReqError::Timeout`。
- `header_mid(name, value)`: yn chwythu pan fo'r maes hwn wrth gael。
- `bearer_auth_mid(token)`: yn chwythu `authorization: Bearer <token>`。

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

Mae `Middleware::with` yn cysylltu cyfrwng `AsyncFn` gwrthrychol; mae `Middleware::with_mid` yn cysylltu adeiladwr `Mid`; gellir cyfuno'r ddau yn ddosbarthiadol yn y gadwyn。

## Clytun ddiofyn llinell-leol

Mae `install_default_client(client)` yn gosod clytun penodol i'r llinell gyfredol; mae `clear_default_client()` yn ei glirio。Yna gellir alweu ffwythiannau rhydd yn uniongyrchol, heb orfod dal y clytun yn glir:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Mae'r ffwythiannau rhydd yn cynnwys `get`, `post`, `put`, `delete`, `head`, `patch`, `options` a `request(method, url)`, sy'n dychwelyd `DefaultRequestBuilder`; ar ôl ei anfon, caiff `DefaultResponse`. Mae'r sleoedd diofyn yn cael eu cadw drwy `thread_local! { LazyCell<RefCell<Option<...>>> }`, heb neilltuo pan nad ydynt yn cael eu defnyddio.

Mae'r llwybr cyfleus hwn yn rhaid didymu math cyfrwr penodol, felly mae pob alwad yn bosio ffutu lleol; mae `Client` gydag arwedd a'r pibell gyfrwng gyfan yn cadw sero-bosio。Os nad oes clytun wedi'i osod, mae anfon yn dychwelyd `ReqError::NoDefaultClient`。

## Aildefnyddio cysylltiad a negosïadu protocol

Mae cysylltiadau HTTP/1.1 yn cael eu rhoi i mewn i `ConnPool` yn ôl safle. Pan fo'r corff ymateb wedi'i adael yn llawn a `keep-alive` yn ddilys, caiff y rhent ei adfer i'r pwll drwy `mark_reusable`; os oes `Connection: close` yn y penodau gofyniad, ni chaiff ei adfer i'r pwll hyd yn oed os yw'r ymateb yn datgan cysylltiad parhaus, a chaiff cysylltiadau wedi'u gwrthdroi'n gynnar, gwallau protocol neu amseroedd terfyn eu cau'n syth. Mae crochen adfer 1 Hz ar y gweithredwr yn glirio cysylltiadau gwag sydd wedi henwi, a gellir gwylio cyflwr y pwll drwy `Client::idle_conn_cnt()` a `idle_site_cnt()`; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` a `driver` yw'r porthau arsylwi eraill.

Cadwir cysylltiadau HTTP/2 yn ôl safle mewn mapio un craidd, ac mae pob cais ar yr un cysylltiad yn dal `H2Stream` annibynnol. Pan dderbynnir `GOAWAY`, pan fethodd y trosglwyddiad, neu pan gauir y cysylltiad, caiff y chwiliad nesaf ei dynnu a'i ail-greu os oes angen; mae terfyn safle gan y mapio, ac os caiff ei oresgyn, caiff cysylltiadau anghydnaws eu dileu yn gyntaf. Cyfrifir nifer y llifiau cydamserol yn ôl RFC 9113 §5.1.2: mae llifiau lle mae `END_STREAM` wedi'i anfon yn lleol yn dal i gael eu cyfrif fel hanner-agored, gan feddiannu lle ar y cyfeiriad arall nes bod yr ymateb hefyd yn dod i ben. Taflir ymatebion canolradd `1xx` heb eu cyfrif yn y terfyn cydamserol; mae `1xx` sydd ag `END_STREAM` a mwy na 8 o `1xx` i gyd yn achosi ailosod camgymeriad llif; dim ond pan fo gwerth `te` yn `trailers` y caiff ei anfon ymlaen, ac ni chaiff meysydd eraill sy'n ymwneud â chysylltiadau eu postio ar-lein. Mae `DATA` hwyr ar lifiau sydd wedi'u cau yn dal i gael eu cyfrif yn y ffenestr cysylltiad, a'i chyfaddawd yn cael ei adfer yn swmp yn ôl hanner y ffenestr yr un ffordd â'r llwybr derbyn arferol, heb chwyddo `WINDOW_UPDATE` ffrâm wrth ffrâm.

Prydlun protocol:

- Testun plaen gyda `H2PriorKnowledge`: rhannu `TcpStream` yn uniongyrchol, anfon gwybodaeth flaenorol HTTP/2。
- Testun plaen gyda chynllun arall: defnyddio HTTP/1.1。
- TLS: ar ôl y llafn, darllenir ALPN; os caiff `h2` ei gytuno, rhennir y llif TLS i fewn i HTTP/2; os na chaiff `H2PriorKnowledge` ei gytuno i `h2`, dychwelir gwall protocol yn syth; mae strategaethau eraill yn dychwelyd i HTTP/1.1.

Pan fo prif ychydig URL yn nifer IPv4 neu IPv6, cysylltu yn uniongyrchol heb ddechrau holi DNS; prif ychydig eraill yn cael eu trin yn ôl Happy Eyeballs v2 RFC 8305: holi AAAA a A mewn cyfathawraeth, trefnu gwrthdrologaidd yn ôl teulu, dechrau cysylltiad nesaf bob 250 milieiliad, yr un cyntaf i lwyddo yn ennill ac yn canslo'r ceisiadau eraill。Ni fydd methiant holi teulu neu fod yn wag yn taro'r teulu arall。

Mae ailgyfeirio yn ddiofyn yn fwyaf na 5 neudl, yn cefnog 301, 302, 303, 307, 308。Mae caeiau di-wneud 303 a 301/302 yn cael eu newid i `GET` a chael eu gadael, yn dal i dynnu meysydd sy'n disgrifio'r corff hwnnw; mae 307/308 yn cadw'r dull a chorff cais a gellir ei ail-ystyri, os na ellir ei ail-ystyri yn dychwelyd yr ateb fel y mae。Mae `Location` perthnast yn cael ei gyfuno yn ôl RFC 3986; cyfeiriadau rhannau fel `#fragment` yn cadw'r llwybr a chefn ymholiad cyfredol; yn ymddangos ar draws gwreiddyn bydd `authorization`, `cookie`, `proxy-authorization` a `host` hen yn cael eu dileu。Os yw nifer neudlau wedi'i ddefnyddio'n llwyr, yn dychwelyd `ReqError::TooManyRedirect`; os yw `with_max_redirect` wedi'i osod i 0 nid yw'n dilyn, yn dychwelyd ateb `3xx` yn uniongyrchol。

## Trefoliad Ffeiliau

- `src/client/`: cleient, adeiladur, caisiau ac ymatebion, cleient rhagosodiadol a dosbarthu protocol. Wedi'i rannu yn ôl cyfrifoldeb i `mod.rs` (crwd y cleient a dosbarthu protocol), `builder.rs` (strategi cleient a chyfluniad TLS), `h2_pool.rs` (dabl cysylltiadau llwyth lluosog a glanir gwrthrychau wag), `request.rs` (model cais ac adeiladur), `response.rs` (pen ymateb a chorff ymateb llifol), `conn.rs` (trosglud a chymhwyso cysylltiad), `redirect.rs` (ailgynhyrchu ailgyfeirio), `default.rs` (cleient rhagosodiadol lleol i'r gwthyn).
- `src/mid.rs`: cyfrwng `AsyncFn`, `Next`, `pipe`, `Middleware` a ail-geisio, terfyn amser, chwythu pen。
- `src/auth.rs`: dadgrymu URL a hawlder 24 byt yn y llinell。
- `src/pool/`: pwll cysylltiadau gwrthrychau wag gydag rheoli fesul safle ac swm cyfanswm a hoci adfer, wedi'i rannu i `mod.rs` (strategi), `inner.rs` (dabl safle a stac LRU), `lease.rs` (llawllun pwll a chymhwyso), `reclaim.rs` (hoci adfer).
- `src/h1/`: golygfa ben HTTP/1.1, darllen mewn blociau a chodiant cais, wedi'u rhannu i `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; mae gramadeg gyffredinol a phorth darllen yn dod o `hio_http1`, ac nid yw `scan.rs` ond yn cadw cwrapp tiw HTTP/1.1.
- `src/h2/`: llwyth lluosog cleient HTTP/2, rheoli llif dwygyfeiriadol, meiciniau cyflwr llif a phorth cysylltiad, wedi'u rhannu i `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; mae codiad a chodiad fframiau a chysonion yn dod o `hio_h2::frame`.
- `src/error.rs`: `ReqError` cyfunedig; mae gwallau dibyniaeth yn cael eu trosglwyddo'n awtomatig。
- `tests/client.rs`: achosion o ddevedd i ddevedd HTTP/1.1, HTTP/2, ugweld ffeil, ailgyfeirio, JSON, cyfrwng, clytun ddiofyn a TLS。
- `tests/read_timeout.rs`: achosion ar gyfer amserter gwrthrychol darllen, ailosod llifoedd araf, torri corff mawr, etifeddiaeth ailgyfeirio a chuar cysylltiadau gwymp HTTP/2 llwyth lluosog.
- `tests/h1.rs`: achosion ar gyfer gweinyddu dogfennau HTTP/1.1 a dadansoddi pen.
- `tests/h2.rs`: achosion adnabod amgrymu/dadgrymu HPACK, peiriant cyflwr ffram, rheolydd llif, canslo a chael adfywio。
- `tests/pool.rs`: achosion ar gyfer cymhwyso pwll cysylltiadau, terfyn safle ac adfer.
- `tests/miri_mem.rs`: canslo, ail-geisio hanner ffram, canslo cant o lifoedd, ailbennu i sero ac archwilio dwysedd mil cysylltiad。

## Profion

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Mae rhan simwleiddiedig `tests/miri_mem.rs` yn rhedeg o dan Tree Borrows Miri a thrin gwynebau llym; mae'r rhan gylch real yn sefydlu mil o gysylltiadau cynnal-gyrfain ar Linux a macOS, yn argraffu `ktls_cnt`, `user_tls_size`, `rss_delta_kb` a `kb_per_conn`, ac yn gwirio bod nifer y disgrifwyr wedi dychwelyd i'r dechrau。Os yw Linux yn chychwyn `ktls` a bod y gnoch wedi lwytho'r modwl `tls`, dylai `ktls_cnt` fod yn 1000 a `user_tls_size` yn 0; os na, yn dychwelyd at TLS sefyllfa defnyddiwr, gyda phob cysylltiad yn defnyddio llai na 2 KB。

## Manyleb Arholiad Perfformiad

${ ./bench/detail.md }
