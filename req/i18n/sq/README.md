# hio_req

Klienti HTTP me bazë të fijeve i hio-së.

Ai vendos URL-në, puelin e ndërlidhjeve, mesazhet HTTP/1.1, multipleksimin HTTP/2, HPACK, DNS, TLS dhe JSON në të njëjtin shtresë, por secila pjesë është e pavarur nga e tjetra: secila ndërlidhje i përket vetëm një bërthamë, gjendja menaxhohet nga `Rc`, `RefCell`, `Cell`, dhe në rrugën e nxehtë nuk ka bllokime apo operacione atomike.

Shtresa e lartë mund të shkruajë `get`, `post` dhe `.await` si kliencë e zakonshëm, ndërsa shtresa e poshtëm vazhdon të përdorë puelin e ndërlidhjeve të një bërthamë dhe ndërlidhjet me multipleksim; middleware-t kombinohen me `AsyncFn` të Rust 2024, dhe e gjithë zinxhiri monomorfizohet në kohën e kompilimit, pa prodhuar `Box<dyn ...>`.

## Vlerësimi i performancës

${ ./bench.md }

## Siglidhet kryesore

- Pa bllokim në një bërthamë: puelin e ndërlidhjeve, tabelën e rrjedhëve dhe dritaret e trafikut modeli të saj bazohet në pronësinë e korrikut, pa shkëmbim mes bërthamave.
- Ripoimi i ndërlidhjeve: ndërlidhjet e papërdorura HTTP/1.1 rikthehen në puel sipas sitit, dhe pasi përgjigja e `keep-alive` zhbëhet, ato kthehen automatikisht në puel; ndërlidhjet HTTP/2 qëndrojnë në mënyrë të përhershme sipas sitit dhe ripoëhen.
- Negociimi automatik i protokollit: TLS ofron `h2` dhe `http/1.1` sipas `AlpnPolicy`, dhe pas dorëzimit të dorës zgjidhet ndërlidhja me multipleksim apo mesazh me `alpn_protocol`; në tekst të qartë mund të përdoret drejtpërdrejt njohuri e mëparshme HTTP/2.
- Ngarkimi me zero kopjim: `.body_file(file, offset, len)` përdor `send_file` në ndërlidhjet e tekstit të qartë ose të ngarkuar në kernel; në TLS të hapësirës së përdoruesit kthehet automatikisht në lexim/shkrim të kriptuar, duke mos e anashkaluar asnjëherë mbrojtjen e regjistrave.
- Marrja me zero kopjim: `chunk_managed` i HTTP/2 kthen drejtpërdrejt bloke frame të poelëzuara; HTTP/1.1 kopjon një herë nga dritarja e leximit të ndërlidhjes dhe menjëherë e kthen dritarin.
- Middleware monomorfik: `AsyncFn`, `Next`, `pipe` dhe `Middleware` formojnë një kanal me zero vredhje, dhe përsëritjet, afatet kohore dhe fushat e autentikimit inlinen në kohën e kompilimit.
- Mbrojtje e rreptë e mesazheve: Konflikte si ekzistenca e njëkohshme e `Content-Length`, `Transfer-Encoding` dhe `Content-Length`, rreziqe të kontrabandimit të kërkesave si obs-fold, të gjitha refuzohen.
- JSON opsional: `sonic-rs` përfshihet vetëm kur aktivizohet karakteristika `json`; ndërtimi i zakonshëm nuk ka varësi JSON.
- Negociimi parazgjedhur i përmbajtjes dhe çkompresimi me rrjedhë: kur palët thirrëse nuk e kanë deklaruar qartë `accept-encoding` dhe nuk përdorin `Range`/`HEAD`, dërgohet automatikisht `zstd, br, gzip`; trupi i përgjigjes dekodohet inkrementalisht në `chunk_managed`, `into_buf` dhe `json`; `auto_decompress(false)` ruan bajtet origjinale të kompresuara, ndërsa dështimi i çkompresimit e shenjon lidhjen si të dëmtuar pa e kthyer në rezervuar. Tipari `compress` është i aktivizuar parazgjedhur.

## Përdorimi dhe ndërfaqet

Përshëritja e mëposhtëme korrespondon me `examples/req_basic.rs`, duke nisë një shërbyes keep-alive në një back-end simulativ deterministik, dhe demonstron përfundimisht middleware-t e përsëritjes, middleware-t e fushës së autentikimit, `get`/`post` lokal të korrikut dhe `into_buf`.

```rust
//! Një demonstrim HTTP/1.1 që ekzekutohet në një back-end simulativ deterministik.
//!
//! Programi fillimisht nis një shërbyes keep-alive brenda procesit, duke prerë në mënyrë të qëllimshme përgjigjen e parë që middleware-ja e përsëritjes të ketë çfarë të bëjë,
//! dhe më pas dërgon kërkesat përkatësisht përmes klientit të tipizuar dhe funksioneve të përshtatshme lokale të korrikut.
//! Nuk prek asnjë socket real gjatë gjithë kohës, prandaj përfundon menjëherë në çdo platformë.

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

/// Numri maksimal i bajtëve që shërbyesit demonstrues lexon në një lexim të vetëm.
const READ_CHUNK: usize = 4096;

/// Trupi i përgjigjes që shërbyesit kthen pasi ndërlidhja të jetë në gjendje normale.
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

    // Kërkesa e parë has në një përgjigje të prerë, dhe middleware-ja e përsëritjes gjeneron një ndërlidhje të re dhe succeedon.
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

    // Middleware-ja e kutishme injekton një fushë në kërkesat e thjeshta.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Rruga e përshtatshme përdor klientin default lokal të korrikut.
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

    // Funksioni konstruktor i middleware-së është thjesht një vlerë e zakonshme; ky rresht demonstron që mund të ndërtohet një vlerë ndihmëse e kutishme pa mbajtur një klient.
    let _mid = header_mid("x-example", "value");
  });
}

/// Vazhdon të lexoi më shumë bajta dhe i shkruan në `buf`, duke kthyer `false` kur përfundon hyrja.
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

/// Lexon një fushë kërkesa dhe kthen gjatësinë e saj.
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

/// Shërben kërkesën keep-alive; përgjigja e parë prerë në mënyrë të qëllimshme.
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

## Kontrolli i veçorive

Asnjë varësi opsionale nuk aktivizohet në rregullin e zakonshëm.

- `json`: Aktivizon kodifikimin/dekodifikimin `sonic-rs`, duke shtuar `.json_body()`, `Response::json()` dhe `DefaultResponse::json()`.
- `tls`: Aktivizon `hio_tls`, `rustls` dhe `webpki-roots`, duke shtuar HTTPS, certifikatat rrënjë të integruara të Mozilla-s, negociimin ALPN, `ClientBuilder::with_tls_cfg` dhe `with_root_cert`.

kTLS nuk ka një veçori të veçantë `hio_req`: ajo përcaktohet nga `hio_tls/ktls` në grafikun e varësive. `Client::ktls_conn_cnt()` dhe `user_tls_size()` raportojnë shkarkimin e lidhjeve të papërdorura.

Aktivizoni sipas nevojës në varësitë e `Cargo.toml`, për shembull duke aktivizuar njëkohësisht JSON dhe TLS: `features = ["json", "tls"]`.

## Klienti

`ClientBuilder::new(driver)` merr një driver, dhe pas ndërtimit merr një `Client` që mund të klonuhet. Klonimi rrit vetëm një herë numrin e referencave; të gjitha ihandlet ndajnë puelin e ndërlidhjeve, analizuesin dhe konfigurimin TLS.

Orët e `Client<D, C = SystemClock>` dhe `ClientBuilder<D, C = SystemClock>` janë parametra të përgjithshëm; si parazgjedhje përdoret ora e sistemit.

Konfigurimet e përdorura shpesh:

- `with_timeout(Duration)`: afatin kohës default për të gjithë kërkesën, dhe `.timeout()` mund të mbivendosët për çdo kërkesë.
- `with_read_timeout(Duration)`: koha e pritjes për pafundësi gjatë një leximi të vetëm; parazgjedhja është `None`. Mbivendos lidhjen TLS, kokat e përgjigjes dhe marrjen me blloqe të trupit të përgjigjes; çdo të dhënë e pranuar e rrishton automatikisht kohën, lidhjet e vdekura në heshtje të HTTP/2 mbyllen dhe largohen automatikisht, ndërsa `.read_timeout()` mund ta mbivendosë sipas kërkesës.
- `with_pool_cfg(PoolCfg)`: kufirin maksimal të ndërlidhjeve të papërdorura dhe kohën e jetës së papërdorjes për secilin sit dhe globalisht.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` ose `H2PriorKnowledge`.
- `with_max_redirect(u32)`: default 5; kur vendoset në 0, nuk ndjek drejtimin.
- `with_resolver(Resolver)`: zëvendëson analizuesin parazgjedhor DNS (parazgjedhje ngarkon konfigurimin DNS të sistemit përmes `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: zëvendëson orën që përdoret për vulat kohore të pafundësisë dhe e ndryshon parametrin e orës së ndërtuesit në `C2`; në testet e përcaktuara përcakton një shofer simulues.
- `with_tls_cfg(ClientConfig)`: përdor konfigurimin e plotë rustls të krijuar nga thirrësi (duke zëvendësuar certifikatat rrënjë të integruara); gjatë ndërtimit prapëseprapë mbivendos `alpn_protocols` dhe aktivizon nxjerrjen e çelësave të trafikut.
- `with_root_cert(der)`: shton një ankorim besimi në format DER mbi certifikatat rrënjë të integruara të Mozilla-s (`webpki-roots`).

Si parazgjedhje aktivizohen certifikatat rrënjë të integruara të Mozilla-s (`webpki-roots`), ndaj faqet e zakonshme HTTPS mund të kërkohen drejtpërdrejt pa konfigurim shtesë; nëse nevojiten certifikata të nënshkruara vetë ose CA private, mund të thirret `.with_root_cert(der)` për të shtuar një ankorim besimi, ose `.with_tls_cfg(cfg)` për të personalizuar plotësisht konfigurimin.

```rust
// Përdorni drejtpërdrejt certifikatat rrënjë të integruara për të hyrë në HTTPS publik; për CA private thirrni më pas .with_root_cert(der) për të shtuar një ankorim besimi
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

`Client` ofron `get`, `post`, `put`, `delete`, `head`, `patch`, `options` dhe `request(method, url)`. Metodat e `RequestBuilder<'a, D, C>` janë të gjitha zinxhirizuese; URL-ja dhe fushat përdorin `Cow` për të huazuar hyrjen e thirrësit:

- `header(name, value)`: shton një fushë; emri konvertohet gjithmonë në shkronja të vogla. Emri dhe vlera mund të jenë `&str` të huazuar; kur ka jo më shumë se 8 fusha, ato ruhen në mënyrë të integruar.
- `body_buf(impl IoBuf)`: kopjon parafjalin e dukshëm si trup memorie.
- `body_local(LocalBuf)`: dorëzon drejtpërdrejt trupin e memorisë, pa kopjuar më.
- `body_file(file, offset, len)`: përdor intervalin e dokumentit si trup kërkesë.
- `timeout(Duration)`: mbivendosur afatin kohës për këtë kërkesë.
- `read_timeout(Duration)`: mbivendos kohën e pritjes për pafundësi gjatë leximit për këtë kërkesë.
- `json_body(&T)`: sekuencimon në trup JSON dhe vendos tipon e përmbajtjes.
- `send()`: dërgon përmes kanalit default.
- `send_with(mid)`: mbështjell një shtresë tjetër middleware jashtë `Client::execute`.
- `into_request()`: analizon vetëm URL-në dhe kthen `Request`, për të përshtatur kombinimet e shërbimeve të personalizuara.

`Response` ekspozon:

- `status()`: `StatusCode`; mund të lexohet me `as_u16()` dhe `reason()`, ndërsa `is_success()` / `is_bodyless()` përcaktojnë kategorinë.
- `header(name)`: gjener të parën fushë sipas emrit, pa ndjeshmëri për madhësinë e shkronjave.
- `header_li()`: kthen një iterues pa alokim që përshkon të gjitha fushat sipas rendit të tyre në linjë.
- `chunk_managed()`: kthen fragmentin e ardhshëm `LocalBuf`, duke kthyer `None` në fund.
- `into_buf()`: bashkon pjesën e mbetur të trupit të përgjigjes në një `LocalBuf`. Klienti parazgjedhor e mban tashmë të plotë trupin e përgjigjes; `into_buf()` i tij e kthen tamponin menjëherë, pa e mbështjellë më në `Result`.
- `json::<T>()`: dekodifikon trupin e mbetur të përgjigjes në JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: lexon ose rregullon dinamikisht kohën e pritjes për pafundësi gjatë marrjes së pjesës së mbetur të trupit të përgjigjes.

Llojet e trupit të kërkesës, metodës dhe kodit të statusit janë përkatësisht `Body`, `Method`, `StatusCode` dhe `HeaderPair`; `Method` dhe `StatusCode` vijnë nga `hio_http_base::vocab` dhe përdoren së bashku me serverin. Metodat e zgjeruara verifikohen sipas sintaksës token të RFC 9110 me `custom_method(name)`, duke kthyer variantin e metodës dhe tokenin fillestar; `method(name)` i ndërtuesit e zëvendëson drejtpërdrejt metodën.

## Middleware

Middleware-t bazohen në `AsyncFn`: shërbimi është çdo `AsyncFn(Request) -> Result<Response>`, dhe middleware është `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` kombinon të dyja, `Middleware` vazhdon të mbështjellë rezultatin e kombinuar, dhe e gjithë zinxhiri nuk ka shpërndarje dinamike.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware që duhet të mbajë konfigurimin e implementuar përmes `Mid`: metodo e saj `run` merr shërbimin e brendshëm si parametrin gjenerik, prandaj funksionet ndihmëse nuk kanë për të emërtuar tipo konkret të shëmbimit, dhe ende janë plotësisht monomorfike.

- `retry_mid(RetryCfg)`: ripërsërit vetëm metodat idempotente; parazgjedhja është dy përpjekje. `RetryCfg` mbështet `with_max_retry`, `with_delay` dhe `with_backoff`; përfshin vlerësime të integruara për `UnexpectedEof`, rishikimin e lidhjes, ndërprerjen e tubit dhe skadimin e kohës. Kërkesat me trup përgjigjeje që nuk mund të ripërsëritet (si skedarët e hapur) nuk ripërsëriten.
- `timeout_mid(Duration)`: afatin kohës për një përpiqje të vetme, duke kthyer `ReqError::Timeout` në kohëzgjatje.
- `header_mid(name, value)`: injekton kur kjo fushë mungon.
- `bearer_auth_mid(token)`: injekton `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` lidh middleware-në origjinale `AsyncFn`, `Middleware::with_mid` lidh funksionin konstruktor të `Mid`, dhe të dyja mund të kombinohen në mënyrë zinxhire alternative.

## Klienti default lokal i korrikut

`install_default_client(client)` installon një klient konkret në korrikun aktual, `clear_default_client()` pastron. Më pas mund të thirren drejtpërdrejt funksionet e lira, pa pas nevojë të mbani një klient në mënyrë të qartë:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Funksionet e lira përfshijnë `get`, `post`, `put`, `delete`, `head`, `patch`, `options` dhe `request(method, url)`; ato kthejnë `DefaultRequestBuilder` dhe, pas dërgimit, prodhojnë `DefaultResponse`. Buzëkalimi parazgjedhor përdor `thread_local! { LazyCell<RefCell<Option<...>>> }` për t'i ruajtur; kur nuk përdoret, nuk alokon burime.

Kjo rrugë e përshtatshme kërkon fshirjen e tipoit konkret të driverit, prandaj çdo thirrje vredhet një future lokal; `Client` i tipizuar dhe e gjithë kanalit e middleware-ve mbështesin zero vredheje. Kur nuk është installuar klient, dërgimi kthen `ReqError::NoDefaultClient`.

## Ripoimi i ndërlidhjeve dhe negociatimi i protokollit

Lidhjet HTTP/1.1 vendosen në `ConnPool` sipas faqes. Kur trupi i përgjigjes është zbrazur plotësisht dhe `keep-alive` është i vlefshëm, lidhja e marrë me qira kthehet në pishinë me `mark_reusable`; kur koka e kërkesës përmban `Connection: close`, ajo nuk kthehet në pishinë edhe nëse përgjigja deklaron një lidhje të qëndrueshme, por hidhet paraprakisht; lidhjet që pësojnë gabime protokollit ose skadim mbyllen drejtpërdrejt. Një varkë riciklimi 1 Hz në ekzekutues pastron lidhjet e papërdorura të skaduara; `Client::idle_conn_cnt()` dhe `idle_site_cnt()` mund të përdoren për të vëzhguar gjendjen e pishinës; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` dhe `driver` janë pikat e tjera të vëzhgimit.

Lidhjet HTTP/2 ruhen sipas faqes në një hartëzim me një bërthamë; kërkesat e shumta mbi të njëjtën lidhje mbajnë secila një `H2Stream` të pavarur. Pas marrjes së `GOAWAY`, dështimit të transmetimit ose mbylljes së lidhjes, kërkimi i radhës e heq lidhjen dhe krijon një të re sipas nevojës; hartëzimi ka një kufi për numrin e faqeve dhe, kur tejkalohet, hiqen fillimisht lidhjet e padisponueshme. Numri i rrjedhave paralele numërohet sipas rrjedhave të regjistruara në RFC 9113 §5.1.2: rrjedhat lokale që kanë dërguar tashmë `END_STREAM` vazhdojnë të llogariten si half-closed dhe zënë një slot te ana e kundërt derisa përgjigjja përfundon edhe nga ajo anë. Përgjigjet ndërmjetëse `1xx` hidhen dhe nuk llogariten në kufirin e rrjedhave paralele; si `1xx` me `END_STREAM`, ashtu edhe më shumë se 8 përgjigje `1xx` trajtohen si gabim i rrjedhës dhe rrjedha e ristartohet; `te` përcillet vetëm kur vlera është `trailers`, ndërsa fushat e tjera që lidhen me lidhjen nuk dërgohen. `DATA` e vonuar mbi rrjedha të mbyllur vazhdon të llogaritet në dritaren e lidhjes; kuota e saj kthehet në grupe sipas gjysmës së dritares, njësoj si në rrugën normale të marrjes, pa e rritur `WINDOW_UPDATE` kuadër pas kuadri.

Kur zgjidhet protokolli:

- Tekst i qartë me `H2PriorKnowledge`: ndahet drejtpërdrejt `TcpStream`, duke dërguar njohuri e mëparshme HTTP/2.
- Tekst i qartë me politika të tjera: përdor HTTP/1.1.
- TLS: pas dorëzimit lexohet ALPN; nëse negociohet `h2`, rrjedha TLS ndahet dhe kalon në HTTP/2; kur `H2PriorKnowledge` nuk negociohet `h2`, kthehet drejtpërdrejt një gabim protokollimi, ndërsa strategjitë e tjera kthehen te HTTP/1.1.

Kur hosti i URL-së është një literal IPv4 ose IPv6, ndërlidhja bëhet drejtpërdrejt, pa nisë asnjë kërkesë DNS; hostët e tjerë trajtohen sipas Happy Eyeballs v2 të RFC 8305: lehtësirat AAAA dhe A kërkohen në mënyrë paralele, renditen në mënyrë të alternuar sipas familjes, dhe çdo 250 milisekondë nis ndërlidhja e ardhshme, duke i lënë fitoren përparimit të parë që succeedon dhe duke anulluar përpjekjet e tjera. Dështimi ose zbrazëtia e një familje kërkesash nuk pengon familjen tjetër.

Drejtimet max 5 hapa në rregullin e zakonshëm, duke mbështetur 301, 302, 303, 307, 308. Kërkesat jo idempotente të 303 dhe 301/302 shndërrohen në `GET` dhe hidhen trupi i kërkesës, duke hequr njëkohësisht fushat që e përshkruajnë atë trup; 307/308 mbajnë metodën dhe trupin e kërkesës që mund të përsëritet, dhe kur nuk mund të përsëritet kthehet përgjigja ashtu siç është. `Location` relative kombinohet sipas RFC 3986, referimet vetëm fragmenti si `#fragment` mbajnë rrugën aktuale dhe vargjen e pyetjes, dhe ndërrimet ndërmjet burimeve heqin fushat `authorization`, `cookie`, `proxy-authorization` dhe `host` të vjetër. Kur shpenzohen hapat, kthehet `ReqError::TooManyRedirect`; kur `with_max_redirect` vendoset në 0, nuk ndiqet, dhe kthehet drejtpërdrejt përgjigja `3xx`.

## Rregullimi i skedarëve

- `src/client/`: klienti, ndërtuesi, kërkesat dhe përgjigjet, klienti parazgjedhor dhe shpërndarja e protokolleve. Sipas përgjegjësive, ndahet në `mod.rs` (bërthama e klientit dhe shpërndarja e protokolleve), `builder.rs` (politikat e klientit dhe konfigurimi TLS), `h2_pool.rs` (tabelën e lidhjeve të multipleksuara dhe pastrimin e lidhjeve të papërdorura), `request.rs` (modeli i kërkesës dhe ndërtuesi), `response.rs` (kokat e përgjigjes dhe trupi i përgjigjes në rrjedhë), `conn.rs` (transmetimi dhe marrja me qira e lidhjeve), `redirect.rs` (riplimi i ridrejtimeve), `default.rs` (klienti parazgjedhor lokal për thread).
- `src/mid.rs`: middleware-t `AsyncFn`, `Next`, `pipe`, `Middleware` dhe përsëritjet, afatet kohore, injektimi i kutishme.
- `src/auth.rs`: analizimi i URL dhe autoriteti i brendshëm me 24 bajta.
- `src/pool/`: rezervuari i lidhjeve të papërdorura me kontroll sipas sitit dhe të numrit total, si dhe kryqet e rikuperimit; ndahet në `mod.rs` (politikat), `inner.rs` (tabelën e sitëve dhe grumbullin LRU), `lease.rs` (dorëzuesit e rezervuarit dhe marrja me qira), `reclaim.rs` (kryqet e rikuperimit).
- `src/h1/`: pamja e kokave HTTP/1.1, leximi me copa dhe kodimi i kërkesave; ndahet në `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; gramatika e përgjithshme dhe dritarja e leximit vijnë nga `hio_http1`, ndërsa `scan.rs` mban vetëm një mbështjellës të hollë të specializuar për HTTP/1.1.
- `src/h2/`: multipleksimi i klientit HTTP/2, kontrolli i dydrejtimshëm i rrjedhjes, makina e gjendjes së rrjedhjeve dhe hyrjet e lidhjes; ndahet në `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; enkodimi dhe dekodimi i kuadrove si dhe konstantet vijnë nga `hio_h2::frame`.
- `src/error.rs`: `ReqError` e unifikuar, duke përparuar gabimet e varësisë në mënyrë transparente.
- `tests/client.rs`: raste përfundimtare HTTP/1.1, HTTP/2, ngarkimi i dokumenteve, drejtime, JSON, middleware, klienti default dhe TLS.
- `tests/read_timeout.rs`: raste testimi për kohëkufizimin e përkushtimit gjatë leximit, rivendosjen e rrjedhjeve të ngadalta, prerjen e trupave të mëdhenj, trashëgimin e ridrejtimeve dhe largimin e lidhjeve të vdekura nga multipleksimi HTTP/2.
- `tests/h1.rs`: raste testimi për skanimin e mesazheve dhe analizimin e kokave të protokollit HTTP/1.1.
- `tests/h2.rs`: raste kthimi për kodifikimin/dekodifikimin e HPACK, makinën e gjendjeve të frame-ve, kontrollin e trafikut, anulimin dhe zgjimin.
- `tests/pool.rs`: raste testimi për marrjen me qira të lidhjeve në rezervuar, kufizimin sipas sajtit dhe rikuperimin e tyre.
- `tests/miri_mem.rs`: anulime, përsëritje të paketimeve të përparëdhën, anulime të qindrë rrjedhëshe, zero rikthim i rikuperimit dhe auditim i dendësisë së mijëra ndërlidhjeve.

## Teste

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Pjesa simulative e `tests/miri_mem.rs` ekzekutohet nën Tree Borrows dhe kontrollin e rreptë të origjinës të Miri; pjesa reale e loopback krijon një mijë ndërlidhje keep-alive në Linux dhe macOS, duke shfaqur `ktls_cnt`, `user_tls_size`, `rss_delta_kb` dhe `kb_per_conn`, dhe verifikon që numri i deskriptorëve të kthehet në pikën fillestare. Kur në Linux është aktivizuar `ktls` dhe kerneli ka ngarkuar modulin `tls`, `ktls_cnt` duhet të jetë 1000 dhe `user_tls_size` duhet të jetë 0; ndryshe kthehet në TLS të hapësirës së përdoruesit, me një zbatim nën 2 KB për ndërlidhje.

## Detajet e vlerësimit të performancës

${ ./bench/detail.md }
