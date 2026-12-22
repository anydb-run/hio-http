# hio_req

Klienta HTTP ya xêr-diyar a hio.

Ew URL û komeka girêdanan, peyamên HTTP/1.1, bihêlçandina HTTP/2, HPACK, DNS, TLS û JSON dikişîne heman rêzê, lê her beş bi xwe serbixwe ye: her girêdan tenê serekeke yekê e, rewş ji hêla `Rc`, `RefCell`, `Cell` ve tên birêvebirîn, serê rêya germ bê bawer û bê operasyonên atomîk e.

Lêhêr dikare wekî klîyentên asayî `get`, `post` û `.await` binivîse; li binê hîn komeka girêdanên yeksereke û girêdanên bihêlçandî tên dîsa bikaranîn; navber bi `AsyncFn` a Rust 2024 ve tên komkirin, hemû zincîr di dema kompasînê de monamîz dibe, `Box<dyn ...>` çênakire.

## Nirxandina performansê

${ ./bench.md }

## Taybetmendiyên sereke

- Yeksereke bê bawer: komeka girêdanan, tabloya çeman, pencewawenda qewerê hemû li gorî xwedîbûna xêzî tên modelkirin, ne di nav serekan de tên parvekirin.
- Dîsa bikaranîna girêdanê: girêdanên vala yên HTTP/1.1 li gorî cihê nameyî tên veguhastin, piştî valakirina bersiva `keep-alive` bi xweber vedigerin komê; girêdanên HTTP/2 li gorî cihê nameyî tên domandîn û dîsa tên bikaranîn.
- Têkilîya protokolê ya xweber: TLS li gorî `AlpnPolicy` `h2` û `http/1.1` peyda dike, piştî destdanê (handshake) li gorî `alpn_protocol` bihêlçandin an girêdana peyaman tê hilbijartin; li guherbarê (plain text) dikare rasterast agahdariya pêşîn a HTTP/2 bikar bîne.
- Bê-kopyakirina barkirinê: `.body_file(file, offset, len)` li ser girêdanên guherbar an valakirina kernelê diçe `send_file`; li ser TLS-a rewşa bikarhênerê bi xweber vedigerê xwendin-şîfrkirî, qet ji parastina tomarê derbas nabe.
- Bê-kopyakirina wergirtinê: `chunk_managed` a HTTP/2 rasterast beşa çarçeveya komî dide; HTTP/1.1 ji pencewawenda xwendinê ya girêdanê kopyeke dikişîne û di heman demê de pencewawendê vedigerîne.
- Navbera monamîz: `AsyncFn`, `Next`, `pipe` û `Middleware` lûleyek bê-qutiyê (zero-boxing) çêdikin; weşandina dîsa, derbasbûna demê û sernavên îstîmarê hemû di dema kompasînê de tên navxwekirin.
- Parastina peyaman a hişk: rîska kirîna daxwazê wek `Content-Length` li hember hev, `Transfer-Encoding` û `Content-Length` bi hev re, obs-fold û hwd. hemû tên redkirin.
- JSON-a bijîn: tenê dema taybetmendiya `json` vebehatibe `sonic-rs` tê têandin; avahiya bijîn bê girêdana JSON e.
- Hevpeyivîna naverê ya standard û vekirina herikbar a kompresyonê: dema aliyê bangker bi awayekî eşkere `accept-encoding` nedaye diyarkirin û `Range`/`HEAD` jî bi kar neyêne, bi xweber `zstd, br, gzip` tê şandin; laşê bersivê di `chunk_managed`, `into_buf` û `json` de bi awayê zêde-zêde tê şîfreberî; `auto_decompress(false)` baytên kompresyonê yên orîjînal diparêze, têkçûna vekirinê jî girêdanê xirab dike û wê na vegerîne kolanê. Taybetmendiya `compress` bi standard veçirandî ye.

## Bikaranîn û navgîn

Mînakên jêrîn li gorî `examples/req_basic.rs` in; serxweza parastina destan li ser paşxaneya simulasyonê ya diyar tê destpêkirin, bi rêzê navbera weşandina dîsa, navbera sernava îstîmarê, `get`/`post` a herêma xêzî û `into_buf` tên nîşandan.

```rust
//! Nîşandana HTTP/1.1 ya li ser paşxaneya simulasyonê ya diyar.
//!
//! Bername pêşî serxweza parastina destan di nav pêvajoyê de destpêk dike, bersiva yekem bi qasîdê kûr dike da ku navbera weşandina dîsa kar hebe,
//! pişî daxwazên bi klîyenta bi-tîp û fonksiyonên hêsan ên herêma xêzî bişîne.
//! Di meylekê de nayê temkîna soketên rastîn, lewma li ser her pergalê dikare bi awayekî zû bi dawî bibe.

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

/// Hejmara herî zêde ya baytan ji bo xwenda yekcar a serxweza nîşandana.
const READ_CHUNK: usize = 4096;

/// Laşê bersivê ku serxwezê piştî girêdana normal dide vegerandin.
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

    // Daxwaza yekem li bersiva kûrkirî digihêje, navbera weşandina dîsa girêdaneke din vedibe û bi serkeftî dibe.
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

    // Navbera sernavê qadek di daxwaza asayî de dixe.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Rêya hêsan klîyenta bijîn a herêma xêzî bikar tîne.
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

    // Fonksiyona avakirina navberê tenê nirxek asayî ye; ev rûn tenê nîşan dide ku bê xwedîbûna klîyentê jî nirxên alîkariyê yên sernavê dikarin bên avakirin.
    let _mid = header_mid("x-example", "value");
  });
}

/// Zêdetir bayt bixwîne û bide `buf`, dema dawîbûna derketinê `false` dide.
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

/// Sernavê daxwazekê bixwîne û dirêjahiya wê bide vegerandin.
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

/// Daxwazên parastina destan xizmet bike; bersiva yekem bi qasîdê kûr dibe.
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

## Kontrolkirina taybetmendiyan

Bi bijîn ti girêdana bijîn veqetîn nayê çalîkkirin.

- `json`: `sonic-rs` ji bo kodekirin-şikirdinê çalîk dike, `.json_body()`, `Response::json()` û `DefaultResponse::json()` zêde dike.
- `tls`: `hio_tls`, `rustls` û `webpki-roots` çalak dike; HTTPS, bawernameyên kok ên Mozilla yên hundirîn, danûstandina ALPN, `ClientBuilder::with_tls_cfg` û `with_root_cert` zêde dike.

kTLS xwedî taybetmendiyeke serbixwe ya `hio_req` nîne: ew ji aliyê `hio_tls/ktls` di grafîka girêdayîbûnê de tê diyarkirin. `Client::ktls_conn_cnt()` û `user_tls_size()` rewşa barkirina ji têkiliyên vala ragihînin.

Li nav girêdanên `Cargo.toml` li gorî hewlê ve binivîsînin, mînakê bi hev re JSON û TLS çalîk bikin: `features = ["json", "tls"]`.

## Klîyent

`ClientBuilder::new(driver)` ajek wer digire, piştî avakirinê `Client`-a berhevkirî derdikeve. Berhevkirin tenê hejmarhejmara referansê carekê zêde dike, hemû destgiran komê girêdanan, şiroveyê û mûhîtebta TLS parve dikin.

Saetên `Client<D, C = SystemClock>` û `ClientBuilder<D, C = SystemClock>` parametreyên generîk in û bi awayê bingehîn saeta pergalê bi kar tînin.

Mûhîtebtyên asayî:

- `with_timeout(Duration)`: derengdariya bijîn a daxwaza tevahî, `.timeout()` li gorî daxwazê dikare guherîne.
- `with_read_timeout(Duration)`: dema vala ya xwendina yekcarî; bi awayê bingehîn `None` e. Ev dema destpêkirina TLS, sernavên bersivê û wergirtina parçeyên laşê bersivê diguherîne; her car ku daneyek tê wergirtin, dem bi xweber tê sifirkirin. Têkiliyên bêdeng ên HTTP/2 yên mirî bi xweber tên girtin û derxistin; `.read_timeout()` dikare li gorî her daxwazê were guhertin.
- `with_pool_cfg(PoolCfg)`: sînorê herî zêde yê girêdanên vala ji bo her cihê nameyî û giştî, dema mayîna vala.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` an `H2PriorKnowledge`.
- `with_max_redirect(u32)`: bijîn 5; dema wekî 0 tê dan, guherîna rêyê nayê şopandin.
- `with_resolver(Resolver)`: çareserkerê DNS-ê yê bingehîn diguherîne (bi awayê bingehîn konfigurasyona DNS-ê ya pergalê bi `load_system_cfg` bar dike).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: saeta ku ji bo demên vala tê bikaranîn diguherîne û parametreya saetê ya avakerê dike `C2`; di ceribandinên diyarkirî de ajokareke simûlekirî tê derbas kirin.
- `with_tls_cfg(ClientConfig)`: konfigurasyona rustls-ê ya temam a ji aliyê bangker ve hatî avakirin bi kar tîne (bawernameyên kok ên hundirîn diguherîne); di dema avakirinê de hîn jî `alpn_protocols` tê guhertin û derxistina mifteyên herikînê tê çalak kirin.
- `with_root_cert(der)`: li ser bawernameyên kok ên Mozilla yên hundirîn (`webpki-roots`) yek xaleke baweriyê ya DER zêde dike.

Bi awayê bingehîn, bawernameyên kok ên Mozilla yên hundirîn (`webpki-roots`) çalak in; ji bo daxwazên rasterast ên malperên HTTPS yên gelemperî tu konfigurasyona zêde ne hewce ye. Heke bawernameyeke bi îmzeya xwe an CA-yeke taybet hebe, dikare bi `.with_root_cert(der)` xaleke baweriyê were zêdekirin, an jî bi `.with_tls_cfg(cfg)` konfigurasyon bi tevahî were xwerûkirin.

```rust
// Bi bikaranîna rasterast a bawernameyên kok ên hundirîn, HTTPS-ya giştî bi dest bixin; ji bo CA-ya taybet dikare .with_root_cert(der) were bangkirin da ku xaleke baweriyê were zêdekirin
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

`Client` fonksiyonên `get`, `post`, `put`, `delete`, `head`, `patch`, `options` û `request(method, url)` pêşkêş dike. Hemû rêbazên `RequestBuilder<'a, D, C>` zincîreyî ne; URL û qad bi `Cow` ji têketina bangker tên deynkirin:

- `header(name, value)`: qadeke din zêde dike; nav bi awayekî yekgirtî dike biçûk. Nav û nirx dikarin wekî `&str` bên deynkirin; heke hejmara qadan ji 8 zêdetir nebe, ew bi awayê hundirîn tên hilanîn.
- `body_buf(impl IoBuf)`: pêşbûna naskirî ya nîşanbar wekî laşê bîranînê kopya dike.
- `body_local(LocalBuf)`: laşê bîranînê rasterast dide ferhênan, dîsa nake.
- `body_file(file, offset, len)`: navbera pelê wekî laşê daxwazê bikar tîne.
- `timeout(Duration)`: derengdariya vê daxwazê diguherîne.
- `read_timeout(Duration)`: dema vala ya xwendinê ji bo vê daxwazê diguherîne.
- `json_body(&T)`: wekî laşê JSON serialîze dike û mûhîtebta naverê dide.
- `send()`: bi lûleya bijîn dişîne.
- `send_with(mid)`: li derveyî `Client::execute` qateke din a navberê zêde dike.
- `into_request()`: tenê URL-ê şirove dike û `Request` dide vegerandin, ji bo kombûna xizmetên xwe-sazkirî hêsan dike.

`Response` van vedihewîne:

- `status()`: `StatusCode` e; dikare `as_u16()` û `reason()` were xwendin, û bi `is_success()` / `is_bodyless()` têkiliya wê tê diyarkirin.
- `header(name)`: li gorî navê qada yekem diguhêre, ji mezin-tiştî bêdeng e.
- `header_li()`: îteratoreke bê veqetandina bîranînê vedigire ku hemû qadan li gorî rêza xêzê derbas dike.
- `chunk_managed()`: parçeya `LocalBuf`-a din dide, dema dawî `None` dide.
- `into_buf()`: beşa mayî ya laşê bersivê di yek `LocalBuf` de kom dike. Bi awayê bingehîn, bersiva klientê laşê bersivê yê temam di dest de digire; `into_buf()`-a wê bîranînê bi awayekî hevdem vedigere û êdî `Result` nagire.
- `json::<T>()`: beşa mayî ya laşê bersivê wekî JSON şikirdîn dike.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: dema vala ya wergirtina laşê bersivê yê paşîn dixwîne an bi awayekî dînamîk diguherîne.

Tîpên laşê daxwazê, rêbazê, koda rewşê û cotên sernavê bi rêzê `Body`, `Method`, `StatusCode` û `HeaderPair` in. `Method` û `StatusCode` ji `hio_http_base::vocab` tên û bi aliyê serverê re heman nûnek parve dikin. Ji bo rêbazên berfirehkirî, `custom_method(name)` li gorî rêzimana tokenê ya RFC 9110 kontrol dike û guhertoya rêbazê û tokena orîjînal vedigere; `method(name)` ya avakerê rêbazê rasterast diguherîne.

## Navber (Middleware)

Navber li ser `AsyncFn` ye: xizmet her `AsyncFn(Request) -> Result<Response>` ye, navber `AsyncFn(Request, Next<&S>) -> Result<Response>` ye. `pipe` her duyan dike yek, `Middleware` encama kombûnê hîn li ser qutî dike, hemû zincîr bê belavkirina dinamîk e.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Navberên ku mûhîtebta xwe dihêlin bi `Mid` tên ceribandin: metodê wê yê `run` xizmeta navxweyî wekî parametreya jenerîk digire, lewma fonksiyonên alîkar ne divê tîpa xizmeta taybet navbidin, hîn tam monamîzê dimîne.

- `retry_mid(RetryCfg)`: tenê rêbazên powerdar ji nû ve diceribîne; bi awayê bingehîn du caran tê dubarekirin. `RetryCfg` piştgirî dide `with_max_retry`, `with_delay` û `with_backoff`; kontrolkirinên hundirîn `UnexpectedEof`, ji nû ve destpêkirina têkiliyê, qutbûna lûleyê û dema derbasbûyî vedihewînin. Daxwazên ku laşê wan nayê dubarekirin (wekî pelên vekirî) ji nû ve nayên ceribandin.
- `timeout_mid(Duration)`: derengdariya hewlê yekcar, dema derbasbûna demê `ReqError::Timeout` dide.
- `header_mid(name, value)`: dema qada wê nîne dixe.
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` dixe.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` navbera `AsyncFn`-a orjînal têxîn dike, `Middleware::with_mid` fonksiyona avakirina `Mid` têxîn dike, her du dikarin bi gorî zincîrê li dû hev tên komkirin.

## Klîyenta bijîn a herêma xêzî

`install_default_client(client)` klîyenteke taybet li ser xêza niha saz dike, `clear_default_client()` paşde dike. Piştî vê dikare fonksiyonên azad rasterast bixwînin, ne divê klîyent bi awayekî zelal bên xwedîkirin:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Fonksiyonên serbixwe `get`, `post`, `put`, `delete`, `head`, `patch`, `options` û `request(method, url)` hene; `DefaultRequestBuilder` vedigerînin û piştî şandinê `DefaultResponse` bi dest dixin. Slotên bingehîn bi `thread_local! { LazyCell<RefCell<Option<...>>> }` tên hilanîn û dema nayên bikaranîn tu veqetandinek çênabe.

Ev rêya hêsan hewcedariya jêbirina tîpa ajerê ya taybet e, lewma her bixwîn qutîkek ji bo future-a herêmî çêdike; `Client`-a bi tîp û hemû lûleya navberê bê-qutî dimîne. Dema klîyent nehatibe sazkirin şandin `ReqError::NoDefaultClient` dide.

## Dîsa bikaranîna girêdanê û têkiliya protokolê

Têkiliyên HTTP/1.1 li gorî malperê di `ConnPool` de tên bicihkirin. Dema laşê bersivê bi tevahî tê valakirin û `keep-alive` derbasdar be, kirê bi `mark_reusable` vedigere kolanê; heke sernavê daxwazê `Connection: close` hebe, heta heke bersiv têkiliyeke domdar ragihîne jî têkiliyê vedigere kolanê na, lê zû tê avêtin. Têkiliyên ji ber avêtina zû, xeletiya protokolê an dema derbasbûyî rasterast tên girtin. Qonaxa paqijkirinê ya 1 Hz li ser ajokerê têkiliyên vala yên kevn paqij dike; `Client::idle_conn_cnt()` û `idle_site_cnt()` dikarin rewşa kolanê bibînin. `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` û `driver` jî rêyên din ên çavdêriyê ne.

Girêdanên HTTP/2 li gorî malperê di nexşandina yek-navendî de tên parastin; daxwazên çendal ên li ser heman girêdanê her yek `H2Stream`-eke serbixwe digire. Piştî ku girêdan `GOAWAY` werdigire, veguhastin têk diçe an tê girtin, lêgerîna careke din wê ji nexşandinê derdixe û li gorî pêdiviyê girêdaneke nû diafirîne; nexşandin sînorê malperan heye, dema ku tê derbaskirin pêşî girêdanên neberdest tên derxistin. Hejmara herikên hevdem li gorî RFC 9113 §5.1.2 wekî herikên tomarbûyî tê hesabkirin: herikên ku ji aliyê me ve `END_STREAM` hatine şandin hîn jî wekî nîv-girtî tên hesibandin û cihê xwe li aliyê din digire heta ku aliyê bersivê jî biqede. Bersivên navberî yên `1xx` tên avêtin û di sînorê herikên hevdem de nayên hesabkirin; `1xx`-ên bi `END_STREAM` û herikên `1xx` ên ji 8 zêdetir her du jî wekî xeletiya herikê tên resetkirin; `te` tenê dema nirxa wê `trailers` be tê veguhastin, qadên din ên têkildarî girêdanê nayên şandin. `DATA`-yên dereng ên li ser herikên girtî hîn jî di pencereya girêdanê de tên hesabkirin; sînorê wan wekî rêça wergirtina normal bi awayê komî bi nîv-pencerê tê vegerandin, `WINDOW_UPDATE`-an çarçove bi çarçove mezin nake.

Dema protokol tê hilbijartin:

- Guherbar bi `H2PriorKnowledge`: `TcpStream` rasterast parçe dike, agahdariya pêşîn a HTTP/2 dişîne.
- Guherbar bi polîtîka din: HTTP/1.1 bikar tîne.
- TLS: piştî destdanê ALPN tê xwendin; heke `h2` were hevahengkirin, herika TLS tê parçekirin û têxistin HTTP/2; heke `H2PriorKnowledge` `h2` hevaheng neke, rasterast xeletiya protokolê tê vegerandin, stratejiyên din jî vedigerin HTTP/1.1.

Dema lîsteya xwêna URL-ê navê IPv4 an IPv6 ye, rasterast girê dayê, lûtneya DNS nayê destpêkirin; lîsteyên din li gorî Happy Eyeballs v2 ya RFC 8305 tên berçawgirtin: lûtneyên AAAA û A bi hev re tên xwestin, li gorî malbatê bi rêzê tên rêzkirin, her 250 ms girêdana din tê destpêkirin, yekem serkeftî wê tê birîn û hewlên mayî tên betal kirin. Xebla lûtneya malbatekê an valabûna wê malbata din nagelê.

Guherîna rêyê bi bijîn herî zêde 5 gavan e, 301, 302, 303, 307, 308 piştgirî dike. Daxwazên ne-idempotent yên 303 û 301/302 vediguherin `GET` û laşê daxwazê qut dike, bi heman demê qadên ku laşê daxwazê nîşan didin jî tên derxistin; 307/308 metoda û laşê daxwaza dîsa-şandbar diparêze, dema nabe dîsa were şandin bersiv wekî xwe tê vegerandin. `Location`-a li hember bi RFC 3986 tên berhevdan, `#fragment` wekî referansa tenê beşî path û xeta pirsê ya niha diparêze, gavbarê navber çavkaniyan `authorization`, `cookie`, `proxy-authorization` û qada `host`-a kevn qut dike. Dema hejmara gavan qet dibe `ReqError::TooManyRedirect` tê dîtin; dema `with_max_redirect` wekî 0 tê dan nayê şopandin, rasterast bersiva `3xx` tê vegerandin.

## Rêzkirina pelan

- `src/client/`: Klients, avaker, daxwaz û bersiv, klientsê bijêre û dabeşkirina protokolê. Li gorî berpirsiyarî parvekirî ye: `mod.rs` (navenda klientsê û dabeşkirina protokolê), `builder.rs` (polîtîkayên klientsê û cerûveya TLS), `h2_pool.rs` (tabloya girêdanên pir-herik û paqijkirina bêkar), `request.rs` (modela daxwazê û avaker), `response.rs` (serê bersiv û laşê bersiva herikî), `conn.rs` (veguhertin û kirrêya girêdanê), `redirect.rs` (vegerandina nû), `default.rs` (klientsê bijêra thread-herêmî).
- `src/mid.rs`: navbera `AsyncFn`, `Next`, `pipe`, `Middleware` û weşandina dîsa, derbasbûna demê, danîna sernavê.
- `src/auth.rs`: şiroveya URL û 24 bayt li nav xwe authority.
- `src/pool/`: Havûza girêdanên bêkar ên bi saît û giştî kontrolkirî û xelekên vegerandinê, parvekirî ye: `mod.rs` (polîtîka), `inner.rs` (tabloya saîtan û bina LRU), `lease.rs` (destê havûzê û kirrê), `reclaim.rs` (xelekê vegerandinê).
- `src/h1/`: Nêrîna serê HTTP/1.1, xwendina bi perçeyan û kodkirina daxwazê, parvekirî ye: `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; grama giştî û pêşangeya xwendinê ji `hio_http1` tê, `scan.rs` tenê pîçek tûj a veçûna taybetî ya HTTP/1.1 diparêze.
- `src/h2/`: Pir-herika klientsê HTTP/2, kontrola herikê du-alî, makîneya rewşa herikê û deriyê girêdanê, parvekirî ye: `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; kodkirin û vekodkirina çarçevayan û hawiran ji `hio_h2::frame` tê.
- `src/error.rs`: `ReqError`-a yekgirtî, xebla girêdanê bi awayekî şefaf tên dirêjkirin.
- `tests/client.rs`: testên dawî-dawî yên HTTP/1.1, HTTP/2, barkirina pelan, guherîna rêyê, JSON, navber, klîyenta bijîn û TLS.
- `tests/read_timeout.rs`: Testên dema-xwendina bêkar, vegerandina herikê hêdî, birîna laşê mezin, mirasgirtina veguherandinê û derxistina girêdanên zombî yên pir-herika HTTP/2.
- `tests/h1.rs`: Testên skanerandina nûçeya HTTP/1.1 û şikandina serê.
- `tests/h2.rs`: testeke veguhastinê ji bo kodekirin-şikirdina HPACK, makîneya rewşa çarçevayê, kontrola qewerê, betalkirin û vekirin.
- `tests/pool.rs`: Testên kirrêya havûza girêdanê, sînorê saîtan û vegerandina.
- `tests/miri_mem.rs`: betalkirin, weşandina nîm-pakêtê ya dîsa, betalkirina sed çem, veguhastina sifirê û şêrvekirina tûjiya hezîran girêdanan.

## Test

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Beşa simulasyonê ya `tests/miri_mem.rs` li ser Tree Borrows û lêkolîna çavkaniyê ya hişk a Miri kar dike; beşa rastîn a loopback li ser Linux û macOS hezîran girêdanên parastina destan çêdike, `ktls_cnt`, `user_tls_size`, `rss_delta_kb` û `kb_per_conn` çap dike û kontrol dike ku hejmara nîşandanên vegerin xala destpêkê. Dema Linux `ktls` çalîk dike û kernel modûla `tls` barkiribe, `ktls_cnt` divê 1000 be, `user_tls_size` divê 0 be; ji na vedigerê TLS-a rewşa bikarhênerê, her girêdan ji 2 KB kêmtir hewl dike.

## Detayên pîvandina lezgînîyê

${ ./bench/detail.md }
