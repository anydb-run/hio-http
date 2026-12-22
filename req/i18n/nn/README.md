# hio_req

Den trådlokale HTTP-klienten til hio.

Den set URL og tilkoplingspulje, HTTP/1.1-meldingar, HTTP/2-multiplexing, HPACK, DNS, TLS og JSON i same lag, men kvar komponent er uavhengig: kvar tilkopling tilhøyrer berre ein kjerne, tilstanden handterast med `Rc`, `RefCell` og `Cell`, og dei varmpassane er frie for lås og atomare operasjonar.

Øvlegget kan skrive `get`, `post` og `.await` som ein vanleg klient, medan underlaget likevel gjenbrukar enkjerntilkoplingspuljen og multiplexa tilkoplingar; middleware samansettast med Rust 2024 sin `AsyncFn`, heile kjeda monomorfiserast på kompiltid, og det oppstår ingen `Box<dyn ...>`.

## Ytelsesprøvande

${ ./bench.md }

## Kjerna eigenskapar

- Enkjerne utan lås: tilkoplingspulje, strømliste og trafikkvindu er modellerte etter trådeigedom og delast ikkje mellom kjernar.
- Tilkoplingsgjenbruk: HTTP/1.1-ledige tilkoplingar hentast attende per stad, `keep-alive`-responsar sendast automatisk tilbake i puljen etter at dei er leste ut; HTTP/2-tilkoplingar er permanente per stad og gjenbrukast.
- Automatisk protokollforhandling: TLS gjer `h2` og `http/1.1` tilgjengelege via `AlpnPolicy`, og etter handsake vel ein multiplexing eller meldingsbasert tilkopling basert på `alpn_protocol`; i klar tekst kan ein bruke HTTP/2-prioritetviss kunnskap direkte.
- Nullkopieringsoversending: `.body_file(file, offset, len)` går gjennom `send_file` på klare eller kjerneavlasta tilkoplingar; på brukarside TLS fell det automatisk attende til kryptert lesing og skriving, og går aldri forbi postbeskyttelse.
- Nullkopieringstak: HTTP/2 sin `chunk_managed` leverer puljerte rammestykke direkte; HTTP/1.1 kopierer éin gong frå lesevinduet i tilkoplinga og gjev vindaet att umiddelbart.
- Monomorfisert middleware: `AsyncFn`, `Next`, `pipe` og `Middleware` dannar eit nullboksingsrøyr; gjentaking, tidsavbrot og autentiseringshovud er alle innligna på kompiltid.
- Streng meldingssverje: stridande `Content-Length`, `Transfer-Encoding` med samtidige `Content-Length`, obs-fold og andre førespurningsforsmuglingsrisikoar blir avviste.
- Valfrå JSON: `sonic-rs` blir berre introdusert når `json`-egenskapen er slått på; standard bygd har ingen JSON-avhengigheit.
- Standard innhaldsforhandling og strøyma dekompresjon: Når kallaren ikkje uttrykkelig oppgjev `accept-encoding` og ikkje nyttar `Range`/`HEAD`, blir `zstd, br, gzip` automatisk sendt; svarlegamen blir inkrementelt dekomprimert i `chunk_managed`, `into_buf` og `json`. `auto_decompress(false)` bevarer dei opphavlege komprimerte bytea, og ved dekompresjonsfeil blir tilkoplinga forgifta utan å bli sendt tilbake til potten. Funksjonaliteten `compress` er standardaktiv.

## Bruk og grensesnitt

Følgjande døme samsvarer med `examples/req_basic.rs`, startar ein keep-alive-tenar på ein deterministisk simuleringsbackend og viser i rekkefølge gjentakingsmiddleware, autentiseringshovud-middleware, trådlokale `get`/`post` og `into_buf`.

```rust
//! HTTP/1.1-demo som køyrast på ein deterministisk simuleringsbackend.
//!
//! Programmet startar først ein in-prosess keep-alive-tenar og kuttar med vilje det første svaret slik at gjentakingsmiddleware har noko å gjere,
//! og sender deretter førespurningar via både den typede klienten og trådlokale hjaltefunksjonar.
//! Røyrar aldri sanne sokkalar, og kan difor fullførast umiddelbart på noka som plattform.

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

/// Maksimalt tal på byte ved éin enkelt lesing på demotenaren.
const READ_CHUNK: usize = 4096;

/// Responslegemet som tenaren returnerer etter at tilkoplinga er i orden.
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

    // Første førespurning treffer ein avkorta respons; gjentakingsmiddleware opnar ein annan tilkopling og klarar det.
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

    // Hovudmiddleware innsprutar eit felt i vanlege førespurningar.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Praktispassen brukar den trådlokale standardklienten.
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

    // Middleware-konstruktøren er berre ein vanleg verdi; denne linja viser berre at ein kan konstruere ein hovudhjelparverdi utan å halde ein klient.
    let _mid = header_mid("x-example", "value");
  });
}

/// Halde med å lese fleire byte inn i `buf`; returnerer `false` ved slutten av inndata.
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

/// Lese eit førespurningshovud og returnere lengda.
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

/// Tenest keep-alive-førespurningar; første respons er med vilje avkorta.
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

## Funksjonsport

Ingen valfrå avhengigheit er slått på som standard.

- `json`: Slår på `sonic-rs`-koddekoding og legg til `.json_body()`, `Response::json()` og `DefaultResponse::json()`.
- `tls`: Aktiverer `hio_tls`, `rustls` og `webpki-roots`, og legg til HTTPS, innebygde Mozilla-rotsertifikat, ALPN-forhandling, `ClientBuilder::with_tls_cfg` og `with_root_cert`.

kTLS har ingen eigen `hio_req`-funksjon: Han blir avgjord av `hio_tls/ktls` i avhengigheitsgrafen. `Client::ktls_conn_cnt()` og `user_tls_size()` rapporterer avlastinga av ledige samband.

Slå på i avhengigheitsdelene i `Cargo.toml` etter behov, til dømes JSON og TLS samstundes: `features = ["json", "tls"]`.

## Klient

`ClientBuilder::new(driver)` tek i mot ein drivar, og etter bygging får ein ein kopierbar `Client`. Kopiering aukar berre referansetalet éin gong; alle handtak deler tilkoplingspulje, parser og TLS-konfigurasjon.

Klokka til `Client<D, C = SystemClock>` og `ClientBuilder<D, C = SystemClock>` er ein generisk parameter; standard er systemklokka.

Brueleg konfigurasjon:

- `with_timeout(Duration)`: Standardfrist for heile førespurningen; `.timeout()` kan overstyre per førespurning.
- `with_read_timeout(Duration)`: Inaktiv tidsavgrensing per lesing, standard `None`; gjeld for TLS-handskjekking, respons-headers og delvis mottaking av responsbrudd. Nullstilles automatisk kvar gong data mottakes; stilde døde HTTP/2-samband blir automatisk lukka og fjerna. `.read_timeout()` kan overskrive per førespurnad.
- `with_pool_cfg(PoolCfg)`: Grent for ledige tilkoplingar per stad og globalt, samt ledig levetid.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` eller `H2PriorKnowledge`.
- `with_max_redirect(u32)`: Standard er 5; sett til 0 for ikkje å følgje omdirigeringar.
- `with_resolver(Resolver)`: Byter ut standard DNS-løysaren (standard lastar systemets DNS-konfigurasjon via `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: Byter ut klokka brukt for inaktive tidsstempel, og endrar klokkeparameteren i byggaren til `C2`; i deterministiske testar send ein simulert drivar.
- `with_tls_cfg(ClientConfig)`: Brukar ein fullstendig rustls-konfigurasjon byggt av kallaren (erstattar innebygde rotsertifikat); under bygging blir likevel `alpn_protocols` overskrive og trafikknykkeluttrekking slått på.
- `with_root_cert(der)`: Legg til eit DER-trust-anker utover dei innebygde Mozilla-rotsertifikata (`webpki-roots`).

Innebygde Mozilla-rotsertifikat (`webpki-roots`) er standardaktive; vanlege HTTPS-nettstader kan kontaktast utan ekstra konfigurasjon. For sjølvsignerte eller private C-ar kan ein kalle `.with_root_cert(der)` for å leggje til eit trust-anker, eller `.with_tls_cfg(cfg)` for fullstendig egendefinert konfigurasjon.

```rust
// Bruk dei innebygde rotsertifikata direkte for offentlege HTTPS-nett; for private C-ar kan ein kalle .with_root_cert(der) for å leggje til eit trust-anker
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

`Client` tilbyr `get`, `post`, `put`, `delete`, `head`, `patch`, `options` og `request(method, url)`. Metodane i `RequestBuilder<'a, D, C>` er alle kjedelege; URL og felt lener input frå kallaren via `Cow`:

- `header(name, value)`: Legg til eit felt; namnet blir alltid skriven med små bokstavar. Både namn og verdi kan lenerast som `&str`; med inntil åtte felt blir dei lagra internt.
- `body_buf(impl IoBuf)`: Kopierer det synlege prefikset til minnelag.
- `body_local(LocalBuf)`: Overlever minnelaget direkte utan kopiering.
- `body_file(file, offset, len)`: Bruk ein filintervall som førespurningslegeme.
- `timeout(Duration)`: Overstyr fristen for denne førespurningen.
- `read_timeout(Duration)`: Overskriv tidsavgrensa inaktivitet for lesing på denne førespurnaden.
- `json_body(&T)`: Seriale til eit JSON-legeme og set innhaldsptype.
- `send()`: Sender via standardrøyret.
- `send_with(mid)`: Pakk ein ekstra middleware-lag utanfor `Client::execute`.
- `into_request()`: Parser berre URL-en og returnerer `Request`, nytt for å tilpasse eigne tenarkombinasjonar.

`Response` opnar:

- `status()`: `StatusCode`; kan lesast med `as_u16()` og `reason()`, og klassifiserast med `is_success()` / `is_bodyless()`.
- `header(name)`: Finn første felt etter namn; storleiksufølsom.
- `header_li()`: Returnerer ein nullallokering iterasjon som går gjennom alle felta i linjerekkjefølgje.
- `chunk_managed()`: Returnerer neste `LocalBuf`-stykkje; returnerer `None` ved slutten.
- `into_buf()`: Samlar resten av responsbruddet i ein `LocalBuf`. Standard klientrespons inneheld allereie fullt responsbrudd; `into_buf()` returnerer bufferten synkront utan `Result`.
- `json::<T>()`: Dekoder det attverande responslegemet til JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: Les eller juster dynamisk tidsavgrensa inaktivitet for mottaking av resten av responsbruddet.

Typane for førespurnadsbrudd, metode, statuskode og headerpar er høvesvis `Body`, `Method`, `StatusCode` og `HeaderPair`. `Method` og `StatusCode` kjem frå `hio_http_base::vocab` og er delte med tenarsida. Utvida metodar blir validerte med `custom_method(name)` etter token-syntaksen i RFC 9110, og returnerer metodevarianten og det opphavlege tokenet. `method(name)` i byggaren erstattar metoden direkte.

## Middleware

Middleware er basert på `AsyncFn`: tenesta er kva som helst `AsyncFn(Request) -> Result<Response>`, middleware er `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` samanreier desse to, og `Middleware` pakkast om det samanhengde resultatet; heile kjeda er fri for dynamisk diskriminering.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware som må lagre konfigurasjon implementerer `Mid`: `run`-metoden tek den indre tenesta som eit generisk parameter, slik at hjelpefunksjonar ikkje treng å nemne ei spesifikk tenestetype; alt heldst heilt monomorfisert.

- `retry_mid(RetryCfg)`: Berre idempotente metodar blir prøvde om; standard er to omforsøk. `RetryCfg` støttar `with_max_retry`, `with_delay` og `with_backoff`; innebygde sjekk dekkjer `UnexpectedEof`, sambandsreset, pipe-brøyting og tidsavgrensa feil. Førespurnader med responsbrudd som ikkje kan spelast om (til dømes opna filar) blir ikkje prøvde om.
- `timeout_mid(Duration)`: Frist for eitt enkelt forsøk; ved tidsavbrot returnerast `ReqError::Timeout`.
- `header_mid(name, value)`: Innsprutast når feltet manglar.
- `bearer_auth_mid(token)`: Innsprutar `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` koplar opprinnelige `AsyncFn`-middleware; `Middleware::with_mid` koplar `Mid`-konstruktørar; begge kan vekslast i kjedeform.

## Trådlokal standardklient

`install_default_client(client)` installerer ein spesifikk klient på gjeldande tråd; `clear_default_client()` raderar han. Deretter kan ein kalle frie funksjonar direkte utan å eksplisitt halde klienten:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Frie funksjonar omfatter `get`, `post`, `put`, `delete`, `head`, `patch`, `options` og `request(method, url)`. Dei returnerer `DefaultRequestBuilder`, og etter sending får ein `DefaultResponse`. Standardplassen blir halden i `thread_local! { LazyCell<RefCell<Option<...>>> }`; ingen allokering skjer når han ikkje er i bruk.

Denne praktispassen må fjerne den spesifikke drivartypen, og kvart kall boksar derfor ein lokal future; den typede `Client` og heile middleware-røyret heldst nullboksing. Ved sending utan installert klient returnerast `ReqError::NoDefaultClient`.

## Tilkoplingsgjenbruk og protokollforhandling

HTTP/1.1-samband blir lagde i `ConnPool` etter nettstad. Når responsbruddet er heilt tømt og `keep-alive` er gyldig, blir leigedalen sendt tilbake til puljen med `mark_reusable`. Dersom førespurnadshodet inneheld `Connection: close`, blir sambandet ikkje sendt tilbake til puljen sjølv om responsen opplyser om varig samband; samband som er for tidleg kasta, har protokollfeil eller har gått ut på tid, blir lukka direkte. Ein 1 Hz-ryddingskrok på køyraren fjernar utgåtte ledige samband. `Client::idle_conn_cnt()` og `idle_site_cnt()` kan brukast til å observere puljestatus; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` og `driver` er dei resterande observasjonspunktene.

HTTP/2-tilkoplingar blir lagra per nettstad i ei éinkjernekartlegging, og fleire førespurnader på same tilkopling har kvar sin eigen `H2Stream`. Når tilkoplinga mottar `GOAWAY`, mislykkast under overføring eller blir lukka, blir ho fjerna ved neste oppslag og oppretta på nytt ved behov; kartlegginga har ein øvre grense for nettstader, og når denne overskridast, blir utilgjengelege tilkoplingar først kasta. Talet på samtidige straumar blir rekna i samsvar med RFC 9113 §5.1.2 for registrerte straumar: straumar der den lokale sida allereie har sendt `END_STREAM`, tel framleis som half-closed og tek opp motpartens plass til svarrettinga òg er ferdig. `1xx`-mellomsvare blir kasta og tel ikkje mot den samtidige grensa; både `1xx` med `END_STREAM` og meir enn 8 `1xx`-svar fører til at straumen blir resett på grunn av straumfeil. `te` blir berre vidareformla når verdien er `trailers`; dei øvriga tilkoplingsrelaterte felta blir ikkje sende. Seinankome `DATA` på lukka straumar tel framleis mot tilkoplingsvindauget, og kapasiteten deira blir levert tilbake i parti på halv vindauge, på same måte som den vanlege mottaksvegen, utan at `WINDOW_UPDATE` blir auka for kvar enkelt ramme.

Når ein vel protokoll:

- Klar tekst og `H2PriorKnowledge`: Skil `TcpStream` direkte og send HTTP/2-prioritetviss kunnskap.
- Klar tekst og andre politikk: Bruk HTTP/1.1.
- TLS: Etter handskakinga blir ALPN lese. Dersom `h2` blir forhandla fram, blir TLS-strøyma delt og overgangen til HTTP/2 skjenast; viss `H2PriorKnowledge` ikkje klarar å forhandle fram `h2`, blir ein protokollfeil returnert direkte, og andre strategiar fell tilbake på HTTP/1.1.

Når URL-verten er eit IPv4- eller IPv6-literal, tilkoplar ein direkte utan DNS-søk; andre vertar handterast etter RFC 8305 sin Happy Eyeballs v2: parallelle AAAA- og A-søk, kryssa per familje, nytt tilkoplingsforsøk kvart 250. millisekund, fyrste vellykka vinn og andre forsøk blir avbrote. Svikt eller tomme resultat i éin familje held ikkje attende den andre.

Omdirigeringar følgjast som standard opp til 5 hopp, med støtte for 301, 302, 303, 307 og 308. 303 og ikkje-idempotente 301/302-førespurningar vert konverterte til `GET` og førespurningslegemet kastast, medan felta som skildrar legemet vert fjerna; 307/308 bevarer metode og gjenkjørbar førespurningslegeme, og ved uglegjenbruk returneres responsen som han er. Relativt `Location` samsjåast etter RFC 3986; `#fragment`-referansar berre beheldt gjeldande sløyfe og spørringstreng, og kryssande hopp fjernar `authorization`, `cookie`, `proxy-authorization` og gamal `host`. Når hopptala er utgått returnerast `ReqError::TooManyRedirect`; med `with_max_redirect` sett til 0 følgjer ein ikkje, og returnerer direkte `3xx`-responsen.

## Filoppbygging

- `src/client/`: Klient, byggjar, førespurnader og svar, standardklient og protokollfordeling. Delte etter ansvar i `mod.rs` (kjerne i klienten og protokollfordeling), `builder.rs` (klientstrategi og TLS-konfigurasjon), `h2_pool.rs` (multipleksa tilkoplingstabell og rydding av ledige tilkoplingar), `request.rs` (førespurnadsmodell og byggjar), `response.rs` (svarhovud og strøymd svarbody), `conn.rs` (transport og tilkoplingsleige), `redirect.rs` (omdirigering og gjeninnspeling), `default.rs` (trådlokal standardklient).
- `src/mid.rs`: `AsyncFn`-middleware, `Next`, `pipe`, `Middleware` og gjentaking, tidsavbrot, hovudinnsprutning.
- `src/auth.rs`: URL-parsing og 24 byte inline-authority.
- `src/pool/`: Ledig tilkoplingspool og gjeninnhentinghookar styrte per nettstad og i sum, delte i `mod.rs` (strategi), `inner.rs` (nettstadstabell og LRU-haug), `lease.rs` (poolhandtak og leige), `reclaim.rs` (gjeninnhentinghookar).
- `src/h1/`: HTTP/1.1-hovudvising, chunka lesing og koding av førespurnader, delte i `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; generell grammatikk og lesevindauge kjem frå `hio_http1`, medan `scan.rs` berre inneheld ei tynn innpakning spesialtilpassa HTTP/1.1.
- `src/h2/`: HTTP/2-klientmultipleksering, tovegs flytkontroll, straumtilstandsautomat og tilkoplingsinngang, delte i `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; rammeavkoding og -kodering samt konstantar kjem frå `hio_h2::frame`.
- `src/error.rs`: Samla `ReqError` med gjennomsiktig forwarding av avhengigsfeil.
- `tests/client.rs`: HTTP/1.1, HTTP/2, filopplasting, omdirigering, JSON, middleware, standardklient og TLS ende-til-ende tilfelle.
- `tests/read_timeout.rs`: Testtilfelle for leseledig tidsavbrot, tilbakestilling av trege straumar, avskåring av store bodyar, arving ved omdirigering og fjerning av zombie-tilkoplingar frå HTTP/2-multipleksering.
- `tests/h1.rs`: Testtilfelle for skanning av HTTP/1.1-meldingar og parsing av hovud.
- `tests/h2.rs`: HPACK-koddekoding, rammetilstandsautomat, strømkontroll, avbrot og våkne regresjonstilfelle.
- `tests/pool.rs`: Testtilfelle for leige i tilkoplingspoolen, øvre grense per nettstad og gjeninnhenting.
- `tests/miri_mem.rs`: Avbrot, halvpakkegjentaking, hundre-straumavbrot, rydding-til-null og tusen-tilkoplingstetthetsoversyn.

## Testar

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Simuleringsdelen i `tests/miri_mem.rs` køyrast under Miri sin Tree Borrows og streng kildekontroll; sanne løkkeporselenet på Linux og macOS oppretter tusen keep-alive-tilkoplingar, skriver ut `ktls_cnt`, `user_tls_size`, `rss_delta_kb` og `kb_per_conn`, og validerer at skriftemalet går attende til startverdien. Når Linux har `ktls` slått på og kjernen har lasta `tls`-modulen, skal `ktls_cnt` vere 1000 og `user_tls_size` vere 0; elles fell det attende til brukarside TLS, der kvar tilkopling opnar mindre enn 2 KB.

## Detaljar om ytelsesutprøving

${ ./bench/detail.md }
