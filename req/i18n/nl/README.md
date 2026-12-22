# hio_req

De thread-lokale HTTP-client van hio.

Het plaatst URL's en verbindingpools, HTTP/1.1-berichten, HTTP/2-multiplexing, HPACK, DNS, TLS en JSON op hetzelfde niveau, maar elk onderdeel is van de andere onafhankelijk: elke verbinding hoort bij één core, de staat wordt beheerd door `Rc`, `RefCell` en `Cell`, en op de hot path zijn er geen sloten of atomaire operaties.

Op hoger niveau kun je `get`, `post` en `.await` schrijven zoals bij gangbare clients; onderliggend worden nog steeds enkelkernverbindingpools en gemultiplexte verbindingen hergebruikt; middleware wordt gecombineerd met `AsyncFn` uit Rust 2024, de hele keten is op compileertijd gemonomorpiseerd en er ontstaat geen `Box<dyn ...>`.

## Prestatie-evaluatie

${ ./bench.md }

## Kernkenmerken

- Enkelkern zonder sloten: verbindingpool, stroomtabellen en datavloei-vensters worden allemaal gemodelleerd op draadeigenheid en niet over cores gedeeld.
- Verbindinghergebruik: HTTP/1.1-verbindingen in standby worden per station hergebruikt; na het leeglezen van een `keep-alive`-antwoord gaan ze automatisch terug in de pool; HTTP/2-verbindingen blijven per station aanwezig en worden hergebruikt.
- Automatische protocolonderhandeling: TLS biedt per `AlpnPolicy` `h2` en `http/1.1` aan; na de handshak wordt op basis van `alpn_protocol` gekozen tussen multiplexing of berichtverbindingen; in de plaintextmodus kan HTTP/2 prior knowledge rechtstreeks worden toegepast.
- Zero-copy upload: `.body_file(file, offset, len)` gebruikt `send_file` op plaintext- of kernel-offload-verbindingen; bij user-space TLS wordt automatisch terugggevallen op versleutelde lees/schrijf, met nooit omzeiling van recordbeveiliging.
- Zero-copy ontvangst: `chunk_managed` van HTTP/2 geeft gepoolde frameblokjes rechtstreeks terug; HTTP/1.1 kopieert één exemplaar uit het leesvenster van de verbinding en geeft het venster direct terug.
- Gemonomorpiseerde middleware: `AsyncFn`, `Next`, `pipe` en `Middleware` vormen een zero-boxing-pijplijn; retries, time-outs en authenticatieheaders worden allemaal op compileertijd inline geplaatst.
- Strikte berichtbeveiliging: contradictoire `Content-Length`-headers, gelijktijdig gebruik van `Transfer-Encoding` en `Content-Length`, obs-fold en andere request-smuggling-risico's worden allemaal afgewezen.
- Optionele JSON: `sonic-rs` wordt alleen geïntroduceerd wanneer de `json`-feature is ingeschakeld; de standaardbuild heeft geen JSON-afhankelijkheid.
- Standaard inhoudsonderhandeling en gestreamde decompressie: wanneer de aanroeper niet expliciet `accept-encoding` declareert en geen `Range`/`HEAD` gebruikt, wordt automatisch `zstd, br, gzip` verzonden; de responsebody wordt incrementeel gedecodeerd in `chunk_managed`, `into_buf` en `json`; `auto_decompress(false)` behoudt de oorspronkelijke gecomprimeerde bytes en een mislukte decompressie vergiftigt de verbinding zonder deze terug te sturen naar de pool. De `compress`-feature is standaard ingeschakeld.

## Gebruik en interfaces

Het onderstaande voorbeeld komt overeen met `examples/req_basic.rs` en start een keep-alive-server op een deterministische gesimuleerde backend; achtereenvolgens worden de retry-middleware, de auth-header-middleware, thread-lokale `get`/`post` en `into_buf` geïllustreerd.

```rust
//! Een HTTP/1.1-demo die draait op een deterministische gesimuleerde backend.
//!
//! Het programma start eerst in het proces een keep-alive-server en knipt het eerste antwoord opzettelijk af zodat de retry-middleware iets te doen heeft,
//! en stuurt vervolgens respectievelijk via een getypeerde client en thread-lokale handige functies verzoeken.
//! Er wordt geen enkel echt socket aangetikt, dus de demo draait op elk platform onmiddellijk tot het einde.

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

/// Het maximale aantal bytes dat de demo-server per leesoperatie leest.
const READ_CHUNK: usize = 4096;

/// Het antwoordlichaam dat de server na een normale verbinding teruggeeft.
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

    // Het eerste verzoek stuitt op een afgeknipt antwoord; de retry-middleware opent een nieuwe verbinding en slaagt.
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

    // De header-middleware injecteert een veld in een gewoon verzoek.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Het handige pad gebruikt de thread-lokale standaardclient.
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

    // De middleware-constructor is gewoon een waarde; deze regel demonstreert alleen dat je een helperwaarde voor headers kunt construeren zonder een client aan te houden.
    let _mid = header_mid("x-example", "value");
  });
}

/// Lees verder en schrijf extra bytes naar `buf`; geeft `false` terug bij einde van invoer.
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

/// Lees een verzoekheader in en geef de lengte terug.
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

/// Diens keep-alive-verzoeken af; het eerste antwoord is opzettelijk afgeknipt.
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

## Feature-gating

Standaard is geen enkele optionele afhankelijkheid ingeschakeld.

- `json`: schakelt codering/decodering met `sonic-rs` in en voegt `.json_body()`, `Response::json()` en `DefaultResponse::json()` toe.
- `tls`: activeert `hio_tls`, `rustls` en `webpki-roots`, en voegt HTTPS, ingebouwde Mozilla-roots, ALPN-onderhandeling, `ClientBuilder::with_tls_cfg` en `with_root_cert` toe.

kTLS heeft geen afzonderlijke `hio_req`-feature: dit wordt bepaald door `hio_tls/ktls` in de afhankelijkheidsgraaf. `Client::ktls_conn_cnt()` en `user_tls_size()` rapporteren de offloading van inactieve verbindingen.

Schakel in de afhankelijkheid in `Cargo.toml` naar behoefte in, bijvoorbeeld JSON en TLS tegelijk: `features = ["json", "tls"]`.

## Client

`ClientBuilder::new(driver)` accepteert een driver en levert na bouwen een klonbare `Client`; klonen verhoogt alleen de referentietelling en alle handvatten delen de verbindingpool, de resolver en de TLS-configuratie.

De klok van `Client<D, C = SystemClock>` en `ClientBuilder<D, C = SystemClock>` is een generieke parameter; standaard wordt de systeemklok gebruikt.

Veelgebruikte configuratie:

- `with_timeout(Duration)`: de standaardtermijn voor het hele verzoek; `.timeout()` kan dit per verzoek overschrijven.
- `with_read_timeout(Duration)`: time-out voor inactiviteit bij een enkele leesactie, standaard `None`; omvat TLS-handshakes, responsheaders en de chunked ontvangst van responslichamen. Bij elke ontvangen datapakket wordt de timer automatisch gereset. Stille, dode HTTP/2-verbindingen worden automatisch gesloten en verwijderd. `.read_timeout()` kan dit per verzoek overschrijven.
- `with_pool_cfg(PoolCfg)`: het aantal verbindingen in standby per station en globaal, plus de standby-tijd.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` of `H2PriorKnowledge`.
- `with_max_redirect(u32)`: standaard 5; op 0 ingesteld worden redirects niet gevolgd.
- `with_resolver(Resolver)`: vervangt de standaard DNS-resolver (die standaard via `load_system_cfg` de DNS-configuratie van het systeem laadt).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: vervangt de klok die voor inactiviteits-timestamps wordt gebruikt en wijzigt de klokparameter van de builder naar `C2`; in deterministische tests wordt een gesimuleerde driver meegegeven.
- `with_tls_cfg(ClientConfig)`: gebruikt een door de aanroeper volledig geconfigureerde rustls-configuratie (en vervangt daarmee de ingebouwde roots); tijdens het bouwen worden `alpn_protocols` nog steeds overschreven en wordt sleutel-extractie voor verkeer ingeschakeld.
- `with_root_cert(der)`: voegt een DER-vertrouwensanker toe bovenop de ingebouwde Mozilla-roots (`webpki-roots`).

Standaard zijn de ingebouwde Mozilla-roots (`webpki-roots`) ingeschakeld, zodat veelvoorkomende HTTPS-sites direct kunnen worden aangevraagd zonder extra configuratie. Voor zelfondertekende of privé-CA's kunt u `.with_root_cert(der)` aanroepen om een vertrouwensanker toe te voegen, of `.with_tls_cfg(cfg)` gebruiken voor een volledig aangepaste configuratie.

```rust
// Gebruik de ingebouwde roots rechtstreeks om openbare HTTPS-sites te bereiken; voor privé-CA's kunt u .with_root_cert(der) aanroepen om een vertrouwensanker toe te voegen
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

`Client` biedt `get`, `post`, `put`, `delete`, `head`, `patch`, `options` en `request(method, url)`. De methoden van `RequestBuilder<'a, D, C>` zijn allemaal chainable. URL's en velden gebruiken `Cow` om invoer van de aanroeper te lenen:

- `header(name, value)`: voegt een veld toe; de naam wordt standaard naar kleine letters omgezet. Zowel de naam als de waarde kunnen als `&str` worden geleend. Bij maximaal 8 velden worden deze inline opgeslagen.
- `body_buf(impl IoBuf)`: kopieert het zichtbare voorschot als geheugenlichaam.
- `body_local(LocalBuf)`: overdraagt het geheugenlichaam direct, zonder kopiëren.
- `body_file(file, offset, len)`: gebruikt een bestandsinterval als verzoeklichaam.
- `timeout(Duration)`: overschrijft de termijn voor dit verzoek.
- `read_timeout(Duration)`: overschrijft de time-out voor inactiviteit bij het lezen voor dit verzoek.
- `json_body(&T)`: serialiseert naar een JSON-lichaam en stelt het content-type in.
- `send()`: verzendt via de standaardpijplijn.
- `send_with(mid)`: wrapt een extra middleware-laag rond `Client::execute`.
- `into_request()`: parseert alleen de URL en geeft een `Request` terug, handig voor eigen servicesamenstellingen.

`Response` exposeert:

- `status()`: een `StatusCode` waarvan u `as_u16()` en `reason()` kunt lezen, en die met `is_success()` / `is_bodyless()` op categorie kan worden gecontroleerd.
- `header(name)`: zoekt het eerste veld per naam, onafhankelijk van hoofd- en kleine letters.
- `header_li()`: geeft een zero-allocation-iterator terug die alle velden in de volgorde van de lijn doorloopt.
- `chunk_managed()`: geeft het volgende `LocalBuf`-fragment terug; bij het einde `None`.
- `into_buf()`: verzamelt het resterende responslichaam in één `LocalBuf`. Standaard bevat de respons van de client al het volledige responslichaam; `into_buf()` geeft de buffer synchroon terug en omhult deze niet langer in een `Result`.
- `json::<T>()`: decodeert het restant van het antwoordlichaam als JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: leest of past dynamisch de time-out voor inactiviteit aan bij het ontvangen van het resterende responslichaam.

De typen voor het verzoeklichaam, de methode, de statuscode en de headerparen zijn respectievelijk `Body`, `Method`, `StatusCode` en `HeaderPair`. `Method` en `StatusCode` komen uit `hio_http_base::vocab` en worden gedeeld met de server. Voor aangepaste methoden gebruikt u `custom_method(name)`; deze valideert volgens de token-syntaxis van RFC 9110 en geeft een methodevariant en het oorspronkelijke token terug. `method(name)` in de builder vervangt de methode direct.

## Middleware

Middleware is gebaseerd op `AsyncFn`: een service is een willekeurige `AsyncFn(Request) -> Result<Response>`, een middleware is `AsyncFn(Request, Next<&S>) -> Result<Response>`; `pipe` combineert de twee, `Middleware` verpakt het gecombineerde resultaat verder; de hele keten heeft geen dynamische dispatch.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware die configuratie moet opslaan, implementeert `Mid`: de `run`-methode gebruikt de interne service als generische parameter, zodat helperfuncties geen concrete servicetype hoeven te noemen en volledig gemonomorpiseerd blijven.

- `retry_mid(RetryCfg)`: probeert alleen idempotente methoden opnieuw; standaard worden twee herpogingen gedaan. `RetryCfg` ondersteunt `with_max_retry`, `with_delay` en `with_backoff`. De ingebouwde logica dekt `UnexpectedEof`, verbindingsreset, afgebroken verbindingen en time-outs. Verzoeken met een niet-opnieuw-af te spelen responslichaam (zoals een geopend bestand) worden niet opnieuw geprobeerd.
- `timeout_mid(Duration)`: de termijn per poging; bij time-out wordt `ReqError::Timeout` teruggegeven.
- `header_mid(name, value)`: injecteert het veld als het ontbreekt.
- `bearer_auth_mid(token)`: injecteert `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` sluit een ruwe `AsyncFn`-middleware aan; `Middleware::with_mid` sluit een `Mid`-constructor aan; beide kunnen om de beurt in ketting worden gecombineerd.

## Thread-lokale standaardclient

`install_default_client(client)` installeert een concrete client in de huidige draad; `clear_default_client()` verwijdert die. Vervolgens kun je vrijstaande functies rechtstreeks aanroepen zonder expliciet een client aan te houden:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

De vrije functies omvatten `get`, `post`, `put`, `delete`, `head`, `patch`, `options` en `request(method, url)`. Ze retourneren een `DefaultRequestBuilder`, die na verzending een `DefaultResponse` oplevert. De standaardsloten worden opgeslagen met `thread_local! { LazyCell<RefCell<Option<...>>> }` en alloceren geen geheugen wanneer ze niet worden gebruikt.

Dit handige pad vereist typeverwijdering van de concrete driver, dus er wordt per aanroep een lokale future ingebakt; de getypeerde `Client` en de hele middlewarepijplijn blijven zero-boxing. Als er geen client geïnstalleerd is, geeft verzending `ReqError::NoDefaultClient` terug.

## Verbindinghergebruik en protocolonderhandeling

HTTP/1.1-verbindingen worden per site in een `ConnPool` geplaatst. Wanneer het responslichaam volledig is gelezen en `keep-alive` actief is, wordt de huur met `mark_reusable` teruggegeven aan de pool. Als de requestheader `Connection: close` bevat, wordt de verbinding niet teruggegeven aan de pool, zelfs als de respons een persistente verbinding aangeeft; deze wordt dan vervroegd weggegooid. Verbindingen die door een protocolfout of time-out vervroegd worden gesloten, worden direct gesloten. Een 1 Hz-terugwinningstimer op de executor verwijdert verlopen inactieve verbindingen. `Client::idle_conn_cnt()` en `idle_site_cnt()` geven inzicht in de status van de pool; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` en `driver` zijn de overige observatiepunten.

HTTP/2-verbindingen worden per site opgeslagen in een single-core map. Meerdere verzoeken op dezelfde verbinding bezitten elk een onafhankelijke `H2Stream`. Nadat een verbinding een `GOAWAY` ontvangt, een transmissiefout ondervindt of wordt gesloten, wordt deze bij de volgende lookup verwijderd en indien nodig opnieuw aangemaakt; de map kent een site-limiet en bij overschrijding worden eerst onbeschikbare verbindingen afgewezen. Het aantal gelijktijdige streams wordt bijgehouden volgens RFC 9113 §5.1.2: lokaal reeds verzonden streams met `END_STREAM` worden nog als half-closed beschouwd en bezetten een slot aan de tegenpartij totdat ook de responsekant is afgesloten. Tussentijdse `1xx`-responses worden gedropt en niet meegerekend in de gelijktijdigheidslimiet; `1xx` met `END_STREAM` en meer dan 8 `1xx`-responses worden beide als streamfout gereset. `te` wordt alleen doorgestuurd als de waarde `trailers` is; overige verbindingsspecifieke velden worden niet online verzonden. Late `DATA` op reeds gesloten streams tellen nog mee voor het verbindingsvenster; de toewijzing wordt, net als op het normale ontvangstpad, in batches van een half venster teruggave, zonder `WINDOW_UPDATE` per frame te vergroten.

Bij het kiezen van het protocol:

- Plaintext met `H2PriorKnowledge`: de `TcpStream` rechtstreeks splitsen en HTTP/2 prior knowledge zenden.
- Plaintext met een ander beleid: HTTP/1.1 gebruiken.
- TLS: na de handshake wordt ALPN gelezen. Als `h2` wordt onderhandeld, wordt de TLS-stream opgesplitst en overgeschakeld naar HTTP/2; wanneer `H2PriorKnowledge` geen `h2` onderhandelt, wordt direct een protocolfout geretourneerd, en andere strategieën vallen terug op HTTP/1.1.

Als de URL-host een IPv4- of IPv6-literal is, wordt rechtstreeks verbonden zonder DNS-opvraag; andere hosts worden behandeld met Happy Eyeballs v2 conform RFC 8305: gelijktijdige AAAA- en A-opvragen, per familie geïnterleave gesorteerd, elke 250 ms een nieuwe poging; de eerste geslaagde wint en de overige pogingen worden geannuleerd. Een mislukte of lege opvraag van één familie houdt de andere niet op.

Redirects worden standaard maximaal 5 hopen gevolgd, met ondersteuning voor 301, 302, 303, 307 en 308. Niet-idempotente verzoeken bij 303 en 301/302 worden naar `GET` omgezet en het verzoeklichaam wordt verworpen, inclusief de velden die dat lichaam beschrijven; 307/308 behoudt de methode en een herhaalbaar verzoeklichaam; als het niet herhaald kan worden, wordt het antwoord zo teruggestuurd. Relatieve `Location`-waarden worden gecombineerd conform RFC 3986; `#fragment`-verwijzingen alleen behouden de huidige pad en query; bij een overbrugging over oorsprong worden `authorization`, `cookie`, `proxy-authorization` en het oude `host`-veld verwijderd. Bij opgebruikte hoppen wordt `ReqError::TooManyRedirect` teruggegeven; `with_max_redirect` op 0 ingesteld houdt redirectvolging uit en geeft rechtstreeks een `3xx`-antwoord.

## Bestandsindeling

- `src/client/`: client, builder, request en response, standaardclient en protocoldispatch. Opgesplitst per verantwoordelijkheid in `mod.rs` (clientkern en protocoldispatch), `builder.rs` (clientstrategie en TLS-configuratie), `h2_pool.rs` (multiplexing-verbindingstabel en idle-opruiming), `request.rs` (requestmodel en builder), `response.rs` (responseheaders en streamende responsebody), `conn.rs` (transport en verbindingslease), `redirect.rs` (redirectreplay), `default.rs` (thread-locale standaardclient).
- `src/mid.rs`: `AsyncFn`-middleware, `Next`, `pipe`, `Middleware` en retry, time-out en headerinjectie.
- `src/auth.rs`: URL-parsing en inline authority van 24 bytes.
- `src/pool/`: idle-verbindingenpool met per-site en totaalbeheer en herstelhooks, onderverdeeld in `mod.rs` (strategie), `inner.rs` (sitetafel en LRU-stapel), `lease.rs` (poolhandvatten en leases), `reclaim.rs` (herstelhooks).
- `src/h1/`: HTTP/1.1 headerview, chunked-lezen en requestcodering, onderverdeeld in `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; de algemene syntaxis en leesvenster komen van `hio_http1`, `scan.rs` bevat alleen een dunne wrapper voor HTTP/1.1-specifieke functionaliteit.
- `src/h2/`: HTTP/2-clientmultiplexing, bidirectionele flow control, stream-statemachine en verbindingsingang, onderverdeeld in `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; frame-codering en -decodering en constanten komen van `hio_h2::frame`.
- `src/error.rs`: uniforme `ReqError` met transparante doorsturing van afhankelijkheidsfouten.
- `tests/client.rs`: HTTP/1.1, HTTP/2, bestandsupload, redirect, JSON, middleware, standaardclient en TLS eind-naar-eind-testen.
- `tests/read_timeout.rs`: testgevallen voor leesidle-timeout, slow-stream reset, payload-truncatie, redirect-erfenis en HTTP/2-multiplexing zombie-verbindingen verwijderen.
- `tests/h1.rs`: testgevallen voor HTTP/1.1-berichtscannen en headerparsing.
- `tests/h2.rs`: HPACK-codering/-decodering, frame-statusautomaten, datavloeibeheersing, annulering en wake-up regressionstests.
- `tests/pool.rs`: testgevallen voor verbindingspool-leases, siteslimiet en herstel.
- `tests/miri_mem.rs`: annulering, halfpakket-retry, honderd stroomannuleringen, recycling naar nul en dichtheidaudit bij duizend verbindingen.

## Tests

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Het gesimuleerde gedeelte van `tests/miri_mem.rs` draait onder Miri met Tree Borrows en strikte broncontrole; het echte loopback-gedeelte legt op Linux en macOS duizend keep-alive-verbindingen aan, print `ktls_cnt`, `user_tls_size`, `rss_delta_kb` en `kb_per_conn` en controleert of het aantal descriptors terug is naar het startpunt. Wanneer op Linux `ktls` is ingeschakeld en de kernel de `tls`-module heeft geladen, moet `ktls_cnt` 1000 zijn en `user_tls_size` 0; anders wordt terugggevallen op user-space TLS, met per verbinding minder dan 2 KB inname.

## Prestatiemeting-details

${ ./bench/detail.md }
