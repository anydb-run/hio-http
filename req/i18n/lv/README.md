# hio_req

hio pavediena lokālais HTTP klients.

Tā apvieno URL, savienojumu pulku, HTTP/1.1 ziņojumus, HTTP/2 multiplexing, HPACK, DNS, TLS un JSON vienā slānī, bet katrs komponents ir savstarpēji neatkarīgs: katrs savienojums pieder tikai vienam kodolam, stāvokli pārvalda `Rc`, `RefCell` un `Cell`, un kritiskajā ceļā nav nekādu bloķu vai atomāru darbību.

Augšējā līmenī var rakstīt `get`, `post` un `.await` tāpat kā parastā klientā; pamatā joprojām tiek izmantots viena kodola savienojumu pulks un multiplexed savienojumi; starp.slāņi tiek kombinēti, izmantojot Rust 2024 `AsyncFn`, un visa ķēde tiek monomorfizēta kompilācijas laikā, neizveidojot `Box<dyn ...>`.

## Veiktspējas novērtējums

${ ./bench.md }

## Galvenās īpašības

- Viena kodola bez bloķēm: savienojumu pulks, plūsmu tabula un plūsmas logi tiek modelēti pēc šķirnes īpašumtiesām, tie netiek dalīti starp kodoliem.
- Savienojumu atkārtota izmantošana: HTTP/1.1 bezdarbīgie savienojumi pēc vietas tiek atgriezti; `keep-alive` atbildei, kad tā ir iztukšota, automātiski atgriežas pulkā; HTTP/2 savienojumi pēc vietas tiek saglabāti pastāvīgi un atkārtoti izmantoti.
- Automātiska protokola saskaņošana: TLS pēc `AlpnPolicy` piedāvā `h2` un `http/1.1`, pēc sūknēšanas pēc `alpn_protocol` izvēlas vai nu multiplexed, vai ziņojumu savienojumu; nešifrēts var tieši izmantot HTTP/2 priekšzināšanu.
- Nulles kopēšanas augšupielāde: `.body_file(file, offset, len)` uz nešifrēta vai kodola atbrīvota savienojuma izmanto `send_file`; lietotāja režīma TLS automatiski atgriežas uz šifrēto lasīšanu/rakstīšanu, nekad neapšaubot ierakstu aizsardzību.
- Nulles kopēšanas saņemšana: HTTP/2 `chunk_managed` tieši atgriež pulkā esošos rāmju blokus; HTTP/1.1 no savienojuma lasīšanas loga kopē vienu reizi un nekavējoties atgriež logu.
- Monomorfizēti starp.slāņi: `AsyncFn`, `Next`, `pipe` un `Middleware` veido nulles iepakojuma cauruli; atkārtošana, laika ierobežojumi un autentifikācijas virsraksti tiek iekļauti kompilācijas laikā.
- Stroga ziņojumu aizsardzība: konfliktojoši `Content-Length`, vienlaicīgi esoši `Transfer-Encoding` un `Content-Length`, obs-fold utt. pieprasījuma glabāšanas riski tiek noraidīti.
- Neobligāts JSON: `sonic-rs` tiek iekļauts tikai tad, kad ir aktivizēta `json` funkcija; noklusējuma kompilācijā nav JSON atkarību.
- Noklusējumā pieņemamā satura saskaņošana un straumes dekompresija: ja izsaukējs nav skaidri norādījis `accept-encoding` un neizmanto `Range`/`HEAD`, automātiski tiek nosūtīts `zstd, br, gzip`; atbildes saturs tiek pakāpeniski dekodēts `chunk_managed`, `into_buf` un `json` kontekstos; `auto_decompress(false)` saglabā sākotnējos kompresētos baitus, bet dekompresijas kļūda sabojā savienojumu, un tas netiek atgriezts pulkā. `compress` funkcionalitāte pēc noklusējuma ir ieslēgta.

## Izmantošana un saskarne

Tālāk redzamais piemērs atbilst `examples/req_basic.rs`; uz deterministiska simulētā aizmugurējā gala palaiž noturīgā savienojuma serveri, secīgi demonstrējot atkārtošanas starp.slāni, autentifikācijas virsraksta starp.slāni, šķirnes lokālo `get`/`post` un `into_buf`.

```rust
//! HTTP/1.1 demonstrācija, kas strādā uz deterministiska simulētā aizmugurējā gala。
//!
//! Programmas sākumā procesī palaiž noturīgā savienojuma serveri, apzināti nogriežot pirmo atbildi, lai atkārtošanas starp.slānim būtu darbs，
//! Tad secīgi nosūta pieprasījumus ar tipizētu klientu un šķirnes lokālām ērtības funkcijām。
//! Visa ceļa garumā netiek skarti reāli ligzdas, tāpēc jebkurā platformā to var nekavējoties izpildīt。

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

/// Maksimālais baītu skaits, ko demonstrācijas serveris var nolasīt vienā reizē.
const READ_CHUNK: usize = 4096;

/// Atbildes korpuss, ko serveris atgriež pēc veiksmīgas savienojuma uzstādīšanas.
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

    // Pirmo pieprasījumu sagaida nogriezta atbilde; atkārtošanas starp.slānis izveido jaunu savienojumu un panāk veiksmi.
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

    // Virsraksta starp.slāns parastā pieprasījumā ievieto vienu lauku.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Ērtības ceļš izmanto šķirnes lokālo noklusējuma klientu。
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

    // Starp.slāņu konstruktors ir parasta vērtība; šī rinda tikai demonstrē, ka virsraksta palīgvērtību var izveidot, neturot klientu。
    let _mid = header_mid("x-example", "value");
  });
}

/// Turpina lasīt papildu baitus un rakstīt tos `buf`; ievades beigās atgriež `false`。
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

/// Nolasī pieprasījuma virsrakstu un atgriež tā garumu。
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

/// Apkalpo noturīgā savienojuma pieprasījumus; pirmo atbildi apzināti nogriež。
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

## Iespēju pārvaldība

Noklusējumā nav aktivi nevieni neobligātie atkarības.

- `json`: aktivizē `sonic-rs` kodēšanu un atkodēšanu, pievieno `.json_body()`, `Response::json()` un `DefaultResponse::json()`.
- `tls`: iespējo `hio_tls`, `rustls` un `webpki-roots`, pievienojot HTTPS, iebūvētos Mozilla saknes sertifikātus, ALPN saskaņošanu, `ClientBuilder::with_tls_cfg` un `with_root_cert`.

kTLS nav atsevišķas `hio_req` iespējas: to nosaka atkarību diagrammā norādītā `hio_tls/ktls`. `Client::ktls_conn_cnt()` un `user_tls_size()` atspoguļo neaktīvo savienojumu stāvokli.

`Cargo.toml` atkarībās ieslēgiet pēc vajadzības, piem., vienlaicīgi aktivizējot JSON un TLS: `features = ["json", "tls"]`.

## Klients

`ClientBuilder::new(driver)` pieņem vadītāju; pēc izveidošanas tiek iegūts klonējams `Client`. Klonēšana vien reizi palielina atsauces skaitītāju; visi rokturi koplieto savienojumu pulku, rezolutoru un TLS konfigurāciju.

`Client<D, C = SystemClock>` un `ClientBuilder<D, C = SystemClock>` pulkstenis ir ģeneriskais parametrs; pēc noklusējuma tiek izmantots sistēmas pulkstenis.

Bieži izmantota konfigurācija:

- `with_timeout(Duration)`: noklusētais laika ierobežojums visam pieprasījumam; `.timeout()` to var pārakstīt katram pieprasījumam.
- `with_read_timeout(Duration)`: vienas lasīšanas darbības neaktivitātes laiks; pēc noklusējuma `None`. Tas pārraksta TLS saskaņošanu, atbildes galvenes un atbildes ķermeņa bloku saņemšanu; dati tiek automātiski atiestatīti ikreiz, kad tiek saņemti, bet HTTP/2 klusie neaktīvie savienojumi tiek automātiski aizvērti un izmesti. `.read_timeout()` var pārrakstīt katram pieprasījumam.
- `with_pool_cfg(PoolCfg)`: katras vietas un globāls bezdarbīgo savienojumu limiti, bezdarbības eksistences laiks.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` vai `H2PriorKnowledge`.
- `with_max_redirect(u32)`: noklusētais ir 5; iestatot 0, pārvirzīšana netiek sekota.
- `with_resolver(Resolver)`: aizstāj noklusējuma DNS atšifrētāju (pēc noklusējuma DNS konfigurācija tiek ielādēta, izmantojot `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: aizstāj pulksteni, ko izmanto neaktivitātes laika zīmju noteikšanai, un maina uzbūvētāja pulksteņa parametru uz `C2`; noteiktos testos norāda simulētu dzinēju.
- `with_tls_cfg(ClientConfig)`: izmanto izsaukuma veicēja izveidotu pilnu `rustls` konfigurāciju (aizstājot iebūvētos saknes sertifikātus); uzbūvēšanas laikā tik un tā tiek pārrakstīti `alpn_protocols` un iespējota datplūsmas atslēgu ekstrakcija.
- `with_root_cert(der)`: pievieno vienu DER uzticamības enkuru iebūvētajiem Mozilla saknes sertifikātiem (`webpki-roots`).

Pēc noklusējuma ir iespējoti iebūvētie Mozilla saknes sertifikāti (`webpki-roots`), tāpēc, piekļūstot izplatītiem HTTPS vietņu resursiem, papildu konfigurācija nav nepieciešama. Ja nepieciešami pašparakstīti vai privāti CA sertifikāti, var izmantot `.with_root_cert(der)`, lai pievienotu uzticamības enkuru, vai arī `.with_tls_cfg(cfg)`, lai konfigurāciju pielāgotu pilnībā.

```rust
// Izmantojiet iebūvētos saknes sertifikātus, lai piekļūtu publiskiem HTTPS resursiem; privātam CA varat pievienot uzticamības enkuru, izmantojot .with_root_cert(der)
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

`Client` nodrošina `get`, `post`, `put`, `delete`, `head`, `patch`, `options` un `request(method, url)`. Visas `RequestBuilder<'a, D, C>` metodes ir ķēdējamās, un URL un lauki tiek izmantoti, aizņemot izsaukuma veicēja datus ar `Cow`:

- `header(name, value)`: pievieno lauku; nosaukums tiek vienmērīgi pārveidots par mazajiem burtiem. Nosaukumu un vērtību var norādīt kā `&str`; ja lauku nav vairāk par astoņiem, tie tiek glabāti tiešā veidā.
- `body_buf(impl IoBuf)`: kopē redzamo prefeksu par atmiņas korpusu.
- `body_local(LocalBuf)`: tieši nodod atmiņas korpusu, vairs nekopē.
- `body_file(file, offset, len)`: izmanto faila intervālu kā pieprasījuma korpusu.
- `timeout(Duration)`: pāraksta šī pieprasījuma laika ierobežojumu.
- `read_timeout(Duration)`: pārraksta šā pieprasījuma lasīšanas neaktivitātes laiku.
- `json_body(&T)`: serializē JSON korpusā un iestatī saturu tipu.
- `send()`: nosūta caur noklusēto cauruli.
- `send_with(mid)`: apviļo vēl vienu starp.slāņa kārtu ārpus `Client::execute`.
- `into_request()`: tikai parsē URL un atgriež `Request`, kas atvieglo pielāgotu pakalpojumu kombinēšanu.

`Response` atklāj:

- `status()`: `StatusCode`; to var nolasīt, izmantojot `as_u16()` un `reason()`, bet kategoriju var noteikt ar `is_success()` / `is_bodyless()`.
- `header(name)`: meklē pirmo lauku pēc nosaukuma, nešķiro lielos un mazos burtus.
- `header_li()`: atgriež iterātoru bez papildu atmiņas atlokošanas, kas iziet visus laukus secībā, kādā tie parādās.
- `chunk_managed()`: atgriež nākamo `LocalBuf` fragmentu; beigās atgriež `None`.
- `into_buf()`: apkopo atlikušo atbildes ķermeni vienā `LocalBuf`. Tā kā noklusējuma klients jau glabā pilnu atbildes ķermeni, tā `into_buf()` sinhroni atgriež buferi, vairs neiesaiņojot to `Result`.
- `json::<T>()`: atkodē atlikušo atbildes korpusu no JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: nolasīšana vai dinamiska turpmākās atbildes ķermeņa saņemšanas neaktivitātes laika pielāgošana.

Pieprasījuma ķermeņa, metodes un statusa koda tipi ir attiecīgi `Body`, `Method`, `StatusCode` un `HeaderPair`; `Method` un `StatusCode` nāk no `hio_http_base::vocab` un ir kopīgi ar serveri. Paplašinātas metodes tiek validētas ar `custom_method(name)` saskaņā ar RFC 9110 tokenu sintaksi; tās atgriež metodes variantu un sākotnējo tokenu. Uzbūvētāja `method(name)` aizstāj metodi tieši.

## Starp.slāņi

Starp.slāņi balstās uz `AsyncFn`: pakalpojums ir jebkura `AsyncFn(Request) -> Result<Response>`, starp.slānis ir `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` kombinē abus, `Middleware` turpina iesaiņot kombinācijas rezultātu; visā ķēdē nav dinamiskas dispersijas.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Starp.slāņi, kuriem jāglabā konfigurācija, tiek implementēti ar `Mid`: tā `run` metode iekšējo pakalpojumu pārnēsā kā ģenerisku parametru, tāpēc palīgfoncijām nav jānorāda konkrēts pakalpojuma tips, un viss paliek pilnībā monomorfizēts.

- `retry_mid(RetryCfg)`: mēģina atkārtot tikai idempotentas metodes; pēc noklusējuma tiek veiktas divas atkārtošanas. `RetryCfg` atbalsta `with_max_retry`, `with_delay` un `with_backoff`; iebūvēts noteikšanas mehānisms pārklāj `UnexpectedEof`, savienojuma atiestatīšanu, caurules pārtraukumu un laika limitu. Pieprasījumus, kuru atbildes ķermeni nevar atkārtot (piemēram, atvērtas datnes), atkārtot netiek mēģināts.
- `timeout_mid(Duration)`: viena mēģinājuma laika ierobežojums; pārsniedzot to, atgriež `ReqError::Timeout`.
- `header_mid(name, value)`: ievieto lauku, ja tas nav norādīts.
- `bearer_auth_mid(token)`: ievieto `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` pieslēg sākotnējo `AsyncFn` starp.slāni, `Middleware::with_mid` pieslēg `Mid` konstruktors; abus var maiņā kombinēt ķēdē.

## Šķirnes lokālais noklusējuma klients

`install_default_client(client)` instalē konkrētu klientu pašreizējā šķirnē; `clear_default_client()` to notīra. Tālāk var tieši izsaukt brīvas funkcijas, nevis skaidri turēt klientu:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Brīvās funkcijas ietver `get`, `post`, `put`, `delete`, `head`, `patch`, `options` un `request(method, url)`; tās atgriež `DefaultRequestBuilder`, un pēc nosūtīšanas tiek iegūts `DefaultResponse`. Noklusējuma slots tiek glabāts ar `thread_local! { LazyCell<RefCell<Option<...>>> }`; ja tas netiek izmantots, atmiņa netiek alloķēta.

Šai ērtības ceļam ir jāizdzēš konkrētais vadītāja tips, tāpēc katrs izsaukums iesaiņo vienu lokālo nākotni; tipizētais `Client` un visa starp.slāņu caurule paliek bez iepakojuma. Ja klients nav instalēts, nosūtīšana atgriež `ReqError::NoDefaultClient`.

## Savienojumu atkārtota izmantošana un protokola saskaņošana

HTTP/1.1 savienojumi tiek ievietoti `ConnPool` atbilstoši vietnei. Kad atbildes ķermenis ir pilnībā izlasīts un `keep-alive` ir spēkā, nomas tiesības tiek atgrieztas pulkā ar `mark_reusable`; ja pieprasījuma galvenē ir `Connection: close`, savienojums netiek atgriezts pulkā pat tad, ja atbilde norāda uz ilgstošu savienojumu, un tas tiek izmests iepriekš; savienojumi, kas izbeigušies sakarā ar protokola kļūdu vai laika limitu, tiek nekavējoties aizvērti. Izpildītājā esošais 1 Hz tīrīšanas uzdevums noņem novecojušus neaktīvus savienojumus. `Client::idle_conn_cnt()` un `idle_site_cnt()` ļauj novērot pulka stāvokli; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` un `driver` ir pārējie novērošanas punkti.

HTTP/2 savienojumi tiek glabāti vienkodola kartē, iedaļoti pēc vietnes; vairākiem pieprasījumiem tajā pašā savienojumā katram ir neatkarīgs `H2Stream`. Kad savienojums saņem `GOAWAY`, pārraide neizdodas vai savienojums tiek aizvērts, nākamajā meklēšanā tas tiek noņemts un vajadzības gadījumā izveidots jauns; kartē ir noteikts vietņu skaits, un, to pārsniedzot, vispirms tiek izmesti neizmantojamie savienojumi. Vienlaicīgo straumju skaits tiek uzskaitīts saskaņā ar RFC 9113 §5.1.2 — lokāli pabeigtas straumes, kurām nosūtīts `END_STREAM`, joprojām tiek uzskatītas par daļēji slēgtām (half-closed) un aizņem pretējās puses vietu, līdz arī atbildes puse pabeidz darbu. Starpības atbildes `1xx` tiek atmestas un neietekmē vienlaicīgo straumju limitu; `1xx` ar `END_STREAM` un vairāk nekā 8 `1xx` tiek uzskatītas par straumes kļūdām un izraisa straumes pārstartēšanu; `te` tiek pārsūtīts tikai tad, ja tā vērtība ir `trailers`, pārējie ar savienojumu saistītie lauki netiek pārraidīti. Vēlīni `DATA` bloki, kas saņemti aizvērtā straumē, joprojām tiek ieskaitīti savienojuma logā; to apjoms, tāpat kā parastajā saņemšanas ceļā, tiek atgriezts pa daļām atbilstoši pusalogam, nepalielinot `WINDOW_UPDATE` ik katrai rāmim.

Izvēloties protokolu:

- Nešifrēts kopā ar `H2PriorKnowledge`: tieši sadala `TcpStream` un nosūta HTTP/2 priekšzināšanu.
- Nešifrēts ar citu stratēģiju: izmanto HTTP/1.1.
- TLS: pēc sasaistes izveides tiek nolasīts ALPN; ja tiek sarunāts `h2`, TLS straume tiek sadalīta un pāriet uz HTTP/2, bet ja `H2PriorKnowledge` nesarunā `h2`, nekavējoties tiek atgriezta protokola kļūda, pārējie iestatījumi atkāpjas uz HTTP/1.1.

Ja URL saimniekotājs ir IPv4 vai IPv6 literāls, savienojums tiek izveidots tieši, DNS vaicājums netiek izpildīts; pārējie saimniekotāji tiek apstrādāti pēc RFC 8305 Happy Eyeballs v2: paralēli tiek vaicāti AAAA un A, kārtoti ģimenes maiņā, ik pēc 250 milisekundēm tiek izveidots nākamais savienojums; pirmais veiksmīgais uzvar un atceļ pārējās mēģinājumus. Viena ģimenes kļūda vai tukšs rezultāts neaizkavē otru.

Pārvirzīšana noklusēti seko līdz 5 lēcieniem, atbalstot 301, 302, 303, 307 un 308. Neidempenti pieprasījumi 303 un 301/302 tiek pārvērsti par `GET` un pieprasījuma korpuss tiek izmests, vienlaikus dzēšot laukus, kas apraksta šo korpusu; 307/308 saglabā metodi un atkārtojamo pieprasījuma korpusu, ja atkārtot nevar, atbilde tiek atgriezta nemainīta. Relatīvais `Location` tiek apvienots pēc RFC 3986; `#fragment` šāda tikai fragmenta atsauce saglabā pašreizējo ceļu un vaicājuma virkni; starp avotiem pārvirzot, tiek dzēsti `authorization`, `cookie`, `proxy-authorization` un vecais `host` lauks. Lēcieniem izsīkot, atgriež `ReqError::TooManyRedirect`; iestatot `with_max_redirect` uz 0, pārvirzīšana netiek sekota un tieši atgriež `3xx` atbildi.

## Failu izkārtojums

- `src/client/`: klients, veidotājs, pieprasījumi un atbildes, noklusējuma klients un protokolu izplatītājs. Sadaļas atbilstoši atbildības jomām: `mod.rs` (klienta kodols un protokolu izplatīšana), `builder.rs` (klienta politika un TLS konfigurācija), `h2_pool.rs` (daudzkanālošanas savienojumu tabula un neizmantoto savienojumu tīrīšana), `request.rs` (pieprasījuma modelis un veidotājs), `response.rs` (atbildes galvenes un straumēts atbildes ķermenis), `conn.rs` (pārraide un savienojuma noma), `redirect.rs` (pāradresācijas atkārtota nosūtīšana), `default.rs` (vietējā pavedienam pieejamais noklusējuma klients).
- `src/mid.rs`: `AsyncFn` starp.slāņi, `Next`, `pipe`, `Middleware` un atkārtošana, laika ierobežojums, virsraksta ievietošana.
- `src/auth.rs`: URL parsēšana un 24 baītu ieplānota authority.
- `src/pool/`: pēc vietnes un kopējā skaita kontrolēts neizmantoto savienojumu pulks ar atgūšanas āķiem, sadalīts: `mod.rs` (politika), `inner.rs` (vietņu tabula un LRU kaudze), `lease.rs` (pulkša rokturis un noma), `reclaim.rs` (atgūšanas āķi).
- `src/h1/`: HTTP/1.1 galvju skats, bloku lasīšana un pieprasījumu kodēšana, sadalīts: `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; vispārīgā gramatika un lasīšanas logs ir no `hio_http1`, `scan.rs` satur tikai HTTP/1.1 specifikā plānu apvalku.
- `src/h2/`: HTTP/2 klienta daudzkanālu pārraide, divvirzienu plūsmas kontrole, plūsmu stāvokļu mašīna un savienojuma ieeja, sadalīts: `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; kadru kodēšana un dekodēšana kā arī konstantes ir no `hio_h2::frame`.
- `src/error.rs`: vienots `ReqError`, atkarības kļūdas caurlaistos pārsūtītas.
- `tests/client.rs`: HTTP/1.1, HTTP/2, faila augšupielāde, pārvirzīšana, JSON, starp.slāņi, noklusējuma klients un TLS galu no gala lietojumvietas.
- `tests/read_timeout.rs`: lasīšanas neaktivitātes laika pārsniegšana, lēnu plūsmu pārstartēšana, lielu ķermeņu apgriešana, pāradresācijas mantotā konfigurācija un HTTP/2 daudzkanālu pārraides neaktīvo savienojumu izraidīšanas testu gadījumi.
- `tests/h1.rs`: HTTP/1.1 ziņojumu skenēšanas un galvju parsēšanas testu gadījumi.
- `tests/h2.rs`: HPACK kodēšana un atkodēšana, rāmju stāvokļa mašīna, plūsmas kontrole, atcelšana un atdzīvināšana — regresijas lietojumvietas.
- `tests/pool.rs`: savienojumu pulka nomas, vietņu skaita limita un atgūšanas testu gadījumi.
- `tests/miri_mem.rs`: atcelšana, daļējo paketu atkārtošana, simt plūsmu atcelšana, atkārtotas izmantošanas nulles saskaitīšana un tūkstoša savienojumu blīvuma audīts.

## Testi

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` simulētā daļa darbojas Miri Tree Borrows un stingrās avota pārbaudes režīmā; reālajā atpakaļgaitas daļā uz Linux un macOS tiek izveidots tūkstošs noturīgā savienojuma savienojumi, izdrukājot `ktls_cnt`, `user_tls_size`, `rss_delta_kb` un `kb_per_conn`, un pārbaudot, vai deskriptoru skaits atgriežas uz sākuma līmeni. Ja Linux ir aktivizēts `ktls` un kodolā ir ielādēts `tls` modulis, `ktls_cnt` jābūt 1000, bet `user_tls_size` jābūt 0; citādi atgriežas lietotāja režīma TLS, un katrs savienojums izmanto mazāk par 2 KB.

## Veiktspējas novērtējuma detaļas

${ ./bench/detail.md }
