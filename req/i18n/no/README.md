# hio_req

Trådlokal HTTP-klient for hio.

Den plasserer URL, tilkoblingspulje, HTTP/1.1-meldinger, HTTP/2-multiplexing, HPACK, DNS, TLS og JSON i samme lag, men hver komponent er uavhengig av de øvrige: hver tilkobling tilhører bare én kjerne, tilstanden administreres med `Rc`, `RefCell` og `Cell`, og den varme stien inneholder ingen lås eller atomare operasjoner.

Øvre lag kan skrive `get`, `post` og `.await` som for vanlige klienter, mens bunnlaget fortsatt gjenbruker enkeltkjernetilkoblingspuljen og multiplexed tilkoblinger; mellomvare samles med Rust 2024 sin `AsyncFn`, hele kjeden monomorfiseres ved kompilerings tid, og det genereres ingen `Box<dyn ...>`.

## Ytelsesvurdering

${ ./bench.md }

## Kjernetrekk

- Enkelkjernelåsfris: tilkoblingspulje, strømmetabell og trafikkvindu modelleres etter trådeieskap og deles ikke over kjerner.
- Tilkoblingsgjenbruk: HTTP/1.1 ledige tilkoblinger gjenvinnes per sted; når en `keep-alive`-respons er helt tømmt, returneres tilkoblingen automatisk til puljen; HTTP/2-tilkoblinger holdes vedlikeholdt per sted og gjenbrukes.
- Automatisk protokollforhandling: TLS tilbyr `h2` og `http/1.1` i henhold til `AlpnPolicy`; etter håndtrykk velges multiplexing eller meldingstilkobling basert på `alpn_protocol`; i klartekst kan HTTP/2 for-kunnskap brukes direkte.
- Nullkopiering ved opplasting: `.body_file(file, offset, len)` bruker `send_file` på klartekst- eller kjerneavlastede tilkoblinger; med TLS i brukertilstand tilbakes automatisk til kryptert lese/skrive, og rekningsbeskyttelsen omgås aldri.
- Nullkopiering ved mottak: HTTP/2 sin `chunk_managed` returnerer puljerte rammestykker direkte; HTTP/1.1 kopierer én gang fra tilkoblingslesesvindu og leverer vinduet tilbake umiddelbart.
- Monomorfisert mellomvare: `AsyncFn`, `Next`, `pipe` og `Middleware` danner en boksingsfri kanal; nyprøving, tidsfrister og autentiseringsheaders blir alle inlinet ved kompilerings tid.
- Streng meldingsbeskyttelse: konflikt mellom `Content-Length`, samtilstedeværelse av `Transfer-Encoding` og `Content-Length`, obs-fold og andre risikoer for forespørselslurking blir alle avvist.
- Valgfri JSON: `sonic-rs` introduseres bare når `json`-funksjonen er aktivert; standardbygget inneholder ingen JSON-avhengighet.
- Standardinnholdsforhandling og strømavpakking: Dersom kalleren ikke uttrykkelig angir `accept-encoding` og ikke bruker `Range`/`HEAD`, sendes `zstd, br, gzip` automatisk. Svarinnholdet dekodes inkrementelt i `chunk_managed`, `into_buf` og `json`. `auto_decompress(false)` bevarer de originale komprimerte byteene, og ved mislykket avpakking forgiftes forbindelsen uten at den returneres til puljen. `compress`-featuren er aktivert som standard.

## Bruk og grensesnitt

Følgende eksempel samsvarer med `examples/req_basic.rs`, starter en keep-alive-server på en deterministisk simuleringsbakk og demonstrerer trinnvis nyprøving mellomvare, autentiseringsheader-mellomvare, trådslokal `get`/`post` og `into_buf`.

```rust
//! HTTP/1.1-demo som kjøres på en deterministisk simuleringsbakk.
//!
//! Programmet starter først en keep-alive-server i prosessen, kutter det første svaret bevisst for å gi nyprøving mellomvare noe å gjøre,
//! deretter sender forespørsler via både typet klient og trådslokale hjelpefunksjoner.
//! Berører aldri ekte sokler, derfor fullføres på hvilket som helst platform øyeblikkelig.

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

/// Maks antall bytes tjeneren leser per gang.
const READ_CHUNK: usize = 4096;

/// Responskroppen tjeneren returnerer ved korrekt tilkobling.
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

    // Den første forespørselen møter et kutt svar; nyprøving mellomvaren åpner en ny tilkobling og lykkes.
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

    // Header-mellomvaren injiserer et felt i vanlige forespørsler.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Hjelpeveien bruker den trådslokale standardklienten.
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

    // Mellomvare-konstruktøren er bare en vanlig verdi; denne linjen demonstrerer at en headerhjelpverdi kan bygges uten å holde en klient.
    let _mid = header_mid("x-example", "value");
  });
}

/// Fortsett å lese flere bytes til `buf`, returner `false` ved inngangsslutt.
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

/// Les en forespørselshode og returner dens lengde.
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

/// Tjen keep-alive-forespørsler; det første svaret er bevisst kuttet.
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

## Egenskapporting

Standard: ingen valgfrie avhengigheter aktiveres.

- `json`: aktiverer `sonic-rs` koding/avkoding, legger til `.json_body()`, `Response::json()` og `DefaultResponse::json()`.
- `tls`: aktiverer `hio_tls`, `rustls` og `webpki-roots`, legger til HTTPS, innebygde Mozilla rot-sertifikater, ALPN-forhandling, `ClientBuilder::with_tls_cfg` og `with_root_cert`.

kTLS har ingen egen `hio_req`-egenskap: den bestemmes av `hio_tls/ktls` i avhengighetsdiagrammet. `Client::ktls_conn_cnt()` og `user_tls_size()` rapporterer offload-status for inaktive tilkoblinger.

Slå på i avhengighetene i `Cargo.toml` etter behov, f.eks. aktivere både JSON og TLS: `features = ["json", "tls"]`.

## Klient

`ClientBuilder::new(driver)` mottar en driver; etter bygging fås en klonbar `Client`. Kloning øker bare referanse tellingen med én; alle handler deler tilkoblingspulje, parser og TLS-konfigurasjon.

Urparametret i `Client<D, C = SystemClock>` og `ClientBuilder<D, C = SystemClock>` er et generisk parameter som standard bruker systemuret.

Vanlige konfigurasjoner:

- `with_timeout(Duration)`: standard frist for hele forespørselen; `.timeout()` kan overridden per forespørsel.
- `with_read_timeout(Duration)`: inaktivitetstidsgrense for enkeltlesing, standard `None`; dekker TLS-forhandling, mottak av responsheader og responslegem i segmenter, nullstilles automatisk ved hver datainngang, HTTP/2 tause døde tilkoblinger lukkes og evakueres automatisk, `.read_timeout()` kan overskrives pr. forespørsel.
- `with_pool_cfg(PoolCfg)`: maks ledige tilkoblinger per sted og globalt, levetid for ledige tilkoblinger.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` eller `H2PriorKnowledge`.
- `with_max_redirect(u32)`: standard 5; satt til 0 følger ikke omdirigeringer.
- `with_resolver(Resolver)`: erstatter standard DNS-oppløser (standardet lastes systemets DNS-konfigurasjon via `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: erstatter uret som brukes for inaktive tidsstemplar, og endre byggerens urparameter til `C2`; i deterministiske tester kan en simulert kjører sendes inn.
- `with_tls_cfg(ClientConfig)`: bruker den fullstendige rustls-konfigurasjonen som kalleren har bygd (erstatter innebygde rot-sertifikater); ved bygging overskrives likevel `alpn_protocols` og trafikknøkkeldistillasjon aktiveres.
- `with_root_cert(der)`: legger til en DER-tillitsankr ovenfor de innebygde Mozilla rot-sertifikater (`webpki-roots`).

Innebygde Mozilla rot-sertifikater (`webpki-roots`) er aktivert som standard, slik at vanlige HTTPS-nettsteder kan forespørres uten ekstra konfigurasjon; for selvsignerte eller private CA'er kan `.with_root_cert(der)` brukes for å legge til en tillitsankr, eller `.with_tls_cfg(cfg)` for fullstendig tilpasset konfigurasjon.

```rust
// Bruk innebygde rot-sertifikater direkte for offentlig HTTPS; for private CA'er kan .with_root_cert(der) kalle for å legge til en tillitsankr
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

`Client` tilbyr `get`, `post`, `put`, `delete`, `head`, `patch`, `options` og `request(method, url)`. Metodene i `RequestBuilder<'a, D, C>` er alle kjede­bare, og URL og felt bruker `Cow` for å låne innndata fra kalleren:

- `header(name, value)`: legger til et felt, navnet normaliseres til små bokstaver; navn og verdi kan lånes som `&str`, og lagres inline når antall felt er på 8 eller færre.
- `body_buf(impl IoBuf)`: kopierer synlig prefiks til minnekropp.
- `body_local(LocalBuf)`: overleverer minnekropp direkte, uten kopiering.
- `body_file(file, offset, len)`: bruker filintervall som forespørselskropp.
- `timeout(Duration)`: overridden frist for denne forespørselen.
- `read_timeout(Duration)`: overskriver inaktivitetstidsgrensen for lesing for denne forespørselen.
- `json_body(&T)`: serieliserer til JSON-kropp og setter innehaldstype.
- `send()`: sender via standardkanal.
- `send_with(mid)`: legger en ytterligere mellomvare utenfor `Client::execute`.
- `into_request()`: parser bare URL og returnerer `Request`, nyttig for egen tjenestesammensetning.

`Response` eksponerer:

- `status()`: `StatusCode`, kan leses via `as_u16()` og `reason()`, og kategoriseres med `is_success()` / `is_bodyless()`.
- `header(name)`: finner det første feltet etter navn, uavhengig av store/små.
- `header_li()`: returnerer en iteratør med null allokering som går gjennom alle felt i trådrekkfølge.
- `chunk_managed()`: returnerer neste `LocalBuf`-stykke, `None` ved slutt.
- `into_buf()`: samler det gjenværende responslegemet i en `LocalBuf`. Standardklientens respons inneholder allerede det fullstendige responslegemet, og dens `into_buf()` returnerer bufferen synkront uten å pakke den i en `Result`.
- `json::<T>()`: avkoder gjenværende responskropp som JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: leser eller justerer dynamisk inaktivitetstidsgrensen for mottak av påfølgende responslegemer.

Forespørselslegeme, metode- og statuskodetyper er henholdsvis `Body`, `Method`, `StatusCode` og `HeaderPair`; `Method` og `StatusCode` kommer fra `hio_http_base::vocab` og deles med tjeneren. Utvidede metoder valideres med `custom_method(name)` etter RFC 9110 sin token-syntaks og returnerer metodevarianten og det opprinnelige token-et; byggerens `method(name)` erstatter metoden direkte.

## Mellomvare

Mellomvare baserer seg på `AsyncFn`: tjeneste er vilkårlig `AsyncFn(Request) -> Result<Response>`, mellomvare er `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` kombinerer de to, `Middleware` pakker videre kombinasjonsresultatet; hele kjeden inneholder ingen dynamisk distribusjon.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Mellomvare som trenger å lagre konfigurasjon bruker `Mid`: dens `run`-metode tar intern tjeneste som generisk parameter, slik at hjelpefunksjoner ikke trenger å navngi spesifikke tjenestetyper, fortsatt fullstendig monomorf.

- `retry_mid(RetryCfg)`: gjenforsører kun idempotente metoder; standard er to gjenforsøk. `RetryCfg` støtter `with_max_retry`, `with_delay` og `with_backoff`, innebygd vurdering dekker `UnexpectedEof`, tilkoblingsreset, brutt rør og tidsutløp. Forespørsler med ikke-gjenbrukebart responslegeme (som åpne filer) gjenforsøkes ikke.
- `timeout_mid(Duration)`: frist per enkelt forsøk; timeout returnerer `ReqError::Timeout`.
- `header_mid(name, value)`: injiseres når feltet mangler.
- `bearer_auth_mid(token)`: injiserer `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` kobler til rå `AsyncFn`-mellomvare, `Middleware::with_mid` kobler til `Mid`-konstruktør; de to kan kombineres kjedebutte vekselsvis.

## Trådslokal standardklient

`install_default_client(client)` installerer en konkret klient til gjeldende tråd, `clear_default_client()` fjerner den. Deretter kan frie funksjoner kales direkte uten å holde klienten eksplisitt:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Frie funksjoner inkluderer `get`, `post`, `put`, `delete`, `head`, `patch`, `options` og `request(method, url)`, returnerer `DefaultRequestBuilder`, og gir `DefaultResponse` etter sending. Standard-plassen lagres med `thread_local! { LazyCell<RefCell<Option<...>>> }` og allokeres ikke når den ikke brukes.

Denne hjelpeveien krever at den konkrete drivertypen er utmatt; derfor pakkes et lokal fremtid i boks ved hvert kall; den typede `Client` og hele mellomvarekanalen forblir boksingsfri. Ved sending uten installert klient returneres `ReqError::NoDefaultClient`.

## Tilkoblingsgjenbruk og protokollforhandling

HTTP/1.1-tilkoblinger plasseres i `ConnPool` per nettsted. Når responslegemet er fullstendig tom og `keep-alive` er gyldig, returneres leietilgangen med `mark_reusable` til poolen; når forespørselshodet inneholder `Connection: close` returneres tilkoblingen ikke til poolen selv om responsen deklarerer vedvarende tilkobling, tilkoblinger som forkastes i forkant, har protokollfeil eller tidsutløp lukkes direkte. En 1 Hz-ryddehook på kjøreren renser utgåtte inaktive tilkoblinger; `Client::idle_conn_cnt()` og `idle_site_cnt()` kan benyttes til å observere poolstatus; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` og `driver` er øvrige observasjonspunkter.

HTTP/2-forbindelser lagres per nettsted i en enkeltkernede avbildning. Flere forespørsler over samme forbindelse har hver sin uavhengige `H2Stream`. Når forbindelsen mottar `GOAWAY`, overføringen mislykkes, eller forbindelsen lukkes, fjernes den ved neste oppslag og opprettes på nytt ved behov. Avbildningen har en øvre grense for antall nettsteder; overskrides denne, fjernes først utilgjengelige forbindelser. Antallet samtidige strømmer telles i samsvar med RFC 9113 §5.1.2: Strømmer der lokal side allerede har sendt `END_STREAM` regnes fortsatt som half-closed og opptar en plass på motpartens side inntil svarretningen også avsluttes. Mellomliggende `1xx`-svar forkastes og teller ikke med i grensen for samtidige strømmer. `1xx`-svar med `END_STREAM` og mer enn 8 `1xx`-svar fører begge til at strømmen tilbakestilles pga. strømfeil. `te` videresendes bare når verdien er `trailers`; øvrige forbindelsesrelaterte felt sendes ikke. Sen `DATA` på lukkede strømmer regnes fortsatt inn i forbindelsens vindu, og kvoten deres frigis i partier på halv vindusstørrelse på samme måte som ved normal mottakssti, uten at `WINDOW_UPDATE`-meldingene økes ramme for ramme.

Ved protokollvalg:

- Klartekst med `H2PriorKnowledge`: deler direkte `TcpStream`, sender HTTP/2 for-kunnskap.
- Klartekst med andre strategier: bruker HTTP/1.1.
- TLS: Etter håndtrykket leses ALPN. Dersom `h2` avtales, deles TLS-strømmen opp og overgår til HTTP/2. Dersom `H2PriorKnowledge` ikke avtaler `h2`, returneres en protokollfeil direkte; andre strategier går tilbake til HTTP/1.1.

Når URL-verten er et IPv4- eller IPv6-literal koples direkte uten DNS-oppslag; andre vertene behandles med RFC 8305 Happy Eyeballs v2: parallelle AAAA- og A-oppslag, familievekslingsortering, nytt tilkoblingsforsøk hver 250. millisekund, første suksess vinner og resten avbruttes. En familiens oppslagssvikt eller tomme resultater holder ikke opp den andre familien.

Omdirigeringer følger standard maks 5 hopp, støtter 301, 302, 303, 307, 308. 303 og 301/302 for ikke-idempotente forespørsler konverteres til `GET` og forespørselskroppen kastes, samtidig som feltene som beskriver kroppen slettes; 307/308 bevarer metode og gjenopptakelig kropp, og ved ikke-gjenopptakelig returneres responsen uendret. Relative `Location` samles etter RFC 3986, `#fragment`-referanser bevarer gjeldende sti og spørringsstreng; tverrgående hopp sletter `authorization`, `cookie`, `proxy-authorization` og gammelt `host`-felt. Ved uttømte hopp returneres `ReqError::TooManyRedirect`; med `with_max_redirect` satt til 0 følger ikke, og `3xx`-responsen returneres direkte.

## Filstruktur

- `src/client/`: klient, bygger, forespørsler og respons, standardklient og protokollutvelgelse. Oppdelt etter ansvarsområde: `mod.rs` (klientkjerne og protokollutvelgelse), `builder.rs` (klientstrategier og TLS-konfigurasjon), `h2_pool.rs` (multiplexing-mappe og rydding av inaktive), `request.rs` (forespørselsmodell og bygger), `response.rs` (responsheaders og stremping responskropp), `conn.rs` (overføring og tilkobningslån), `redirect.rs` (omdirigering og gjenopprettelse), `default.rs` (trådlokal standardklient).
- `src/mid.rs`: `AsyncFn`-mellomvare, `Next`, `pipe`, `Middleware` og nyprøving, timeout, header-injeksjon.
- `src/auth.rs`: URL-parsing og 24-bytes inline authority.
- `src/pool/`: inaktiv tilkoblingspool med kontroll per nettsted og total mengde, samt ryddingskroker. Delt inn i `mod.rs` (strategi), `inner.rs` (nettstedstabell og LRU-stakk), `lease.rs` (pool-håndtak og lån), `reclaim.rs` (ryddingskroker).
- `src/h1/`: HTTP/1.1-header-visning, chunked-lesing og forespørselkoding. Delt inn i `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; generisk grammatikk og lesing av vinduet fra `hio_http1`, `scan.rs` inneholder kun et tynt HTTP/1.1-spesifikt omslag.
- `src/h2/`: HTTP/2-klient med multiplexing, toveis trafikkontroll, strømstatismaskin og tilkoblingsinngang. Delt inn i `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; rammekode/dekoding og konstanter fra `hio_h2::frame`.
- `src/error.rs`: samlet `ReqError`, avhengighetsfeil videresendes gjennomsiktig.
- `tests/client.rs`: HTTP/1.1, HTTP/2, filopplastning, omdirigering, JSON, mellomvare, standardklient og TLS ende-til-ende tilfeller.
- `tests/read_timeout.rs`: Tilfeller for inaktivt lestidsavbrudd, treg strømgrunning, store pakker som klippes, omredigering arve og HTTP/2-multiplexing-zombietilkoblinger som fjernes.
- `tests/h1.rs`: Tilfeller for HTTP/1.1-meldingsscan og headerparsing.
- `tests/h2.rs`: HPACK koding/avkoding, rammestatsmaskin, trafikk kontroll, avbrytelse og vekking regresjonstilfeller.
- `tests/pool.rs`: Tilfeller for tilkoblingspoollån, nettstedsøvre grense og resirkulering.
- `tests/miri_mem.rs`: avbrytelse, halv pakke nyprøving, hundredstrømmer avbrytelse, gjenvinn til null og tusen tilkoblings tetthets revisjon.

## Tester

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Simuleringsdelen i `tests/miri_mem.rs` kjøres under Miri sine Tree Borrows og streng kildeinspeksjon; den ekte loopback-delen etablerer tusen keep-alive-tilkoblinger på Linux og macOS, skriver ut `ktls_cnt`, `user_tls_size`, `rss_delta_kb` og `kb_per_conn`, og validerer at deskriptorantallet returnerer til startpunktet. På Linux med `ktls` aktivert og `tls`-modulen lastet i kjernen, bør `ktls_cnt` være 1000 og `user_tls_size` være 0; ellers tilbakes til brukertilstand TLS, med mindre enn 2 KB per tilkobling.

## Prestandabenchmark detaljer

${ ./bench/detail.md }
