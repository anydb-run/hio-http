# hio_req

hio's trådlokale HTTP-klient.

Den samler URL'er, forbindelsespuljer, HTTP/1.1-meddelelser, HTTP/2-multiplexing, HPACK, DNS, TLS og JSON i samme lag, men hver komponent er uafhængig: hver forbindelse tilhører kun én kerne, tilstanden administreres med `Rc`, `RefCell` og `Cell`, og de mest belastede stier er uden låse og atomare operationer.

De overliggende lag kan skrive `get`, `post` og `.await` som med en almindelig klient, mens de underliggende lag stadig genbruger forbindelsespuljen på én kerne og multiplexede forbindelser; middleware komponeres med Rust 2024's `AsyncFn`, hele kæden monomorfiseres ved kompilering, og der opstår ingen `Box<dyn ...>`.

## Ydeevneevaluering

${ ./bench.md }

## Centrale egenskaber

- Én kerne uden låse: Forbindelsespuljer, strømtabeller og trafikvinduer er alle modelleret efter trådejerskab og deles ikke på tværs af kerner.
- Genbrug af forbindelser: Ledige HTTP/1.1-forbindelser genindsamles pr. websted, og `keep-alive`-svar returneres automatisk til puljen, når de er tømt; HTTP/2-forbindelser forbliver aktive pr. websted og genbruges.
- Automatisk protokolforhandling: TLS tilbyder `h2` og `http/1.1` i henhold til `AlpnPolicy`, og efter handshaket vælges multiplexing eller en meddelelsesforbindelse ud fra `alpn_protocol`; klartekst kan bruge HTTP/2 prior knowledge direkte.
- Upload uden kopiering: `.body_file(file, offset, len)` bruger `send_file` på klartekstforbindelser eller forbindelser med kerneloffload; ved TLS i brugerlandet skiftes der automatisk til krypterede læsninger og skrivninger, og record-beskyttelsen omgås aldrig.
- Modtagelse uden kopiering: HTTP/2's `chunk_managed` returnerer direkte puljebaserede frame-blokke; HTTP/1.1 kopierer én gang fra forbindelsens læsevindue og returnerer straks vinduet.
- Monomorfiseret middleware: `AsyncFn`, `Next`, `pipe` og `Middleware` danner en pipeline uden boxing, og genforsøg, timeouts og godkendelsesheadere inlines ved kompilering.
- Streng meddelelsesbeskyttelse: Modstridende `Content-Length`-værdier, samtidig forekomst af `Transfer-Encoding` og `Content-Length` samt obs-fold og andre risici for request smuggling afvises.
- Valgfri JSON: `sonic-rs` introduceres kun, når funktionen `json` er aktiveret, og standardbuildet har ingen JSON-afhængighed.
- Standardindholdsnegotiation og streamingdekryptering: Når anmodningsparten ikke eksplicit angiver `accept-encoding` og ikke bruger `Range`/`HEAD`, sendes `zstd, br, gzip` automatisk. Svarbrødlen dekrypteres inkrementelt i `chunk_managed`, `into_buf` og `json`; `auto_decompress(false)` bevarer de oprindelige komprimerede bytes, og en fejl under dekryptering forgifter forbindelsen, som derefter ikke returneres til puljen. Funktionen `compress` er aktiveret som standard.

## Brug og grænseflader

Eksemplet nedenfor svarer til `examples/req_basic.rs` og starter en keep-alive-server på en deterministisk simuleret backend. Det demonstrerer i rækkefølge genforsøgsmiddleware, middleware til godkendelsesheadere samt trådlokale `get`/`post` og `into_buf`.

```rust
//! HTTP/1.1-demonstration, der kører på en deterministisk simuleret backend.
//!
//! Programmet starter først en keep-alive-server i processen og afkorter bevidst det første svar, så genforsøgsmiddlewaren får noget at lave,
//! og sender derefter anmodninger via henholdsvis den typede klient og de trådlokale hjælpefunktioner.
//! Den rører aldrig ved rigtige sockets og kan derfor køres færdig med det samme på enhver platform.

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

/// Det maksimale antal byte, som demoserveren læser ad gangen.
const READ_CHUNK: usize = 4096;

/// Det svarlegeme, serveren returnerer, når forbindelsen fungerer normalt.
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

    // Den første anmodning møder et afkortet svar, og genforsøgsmiddlewaren lykkes efter at have åbnet en anden forbindelse.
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

    // Header-middlewaren indsætter et felt i en almindelig anmodning.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Genvejen bruger den trådlokale standardklient.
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

    // Konstruktørfunktionerne for middleware er blot almindelige værdier; denne linje viser kun, at en header-hjælpeværdi kan konstrueres uden at have en klient.
    let _mid = header_mid("x-example", "value");
  });
}

/// Fortsætter med at læse flere byte ind i `buf` og returnerer `false`, når input er slut.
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

/// Læser en anmodningsheader og returnerer dens længde.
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

/// Betjener keep-alive-anmodninger; det første svar afkortes bevidst.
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

## Funktionsgating

Ingen valgfrie afhængigheder er aktiveret som standard.

- `json`: Aktiverer kodning og afkodning med `sonic-rs` og tilføjer `.json_body()`, `Response::json()` og `DefaultResponse::json()`.
- `tls`: Aktiverer `hio_tls`, `rustls` og `webpki-roots` og tilføjer HTTPS, indbyggede Mozilla-rodcertifikater, ALPN-afstemning, `ClientBuilder::with_tls_cfg` og `with_root_cert`.

kTLS har ingen separat `hio_req`-funktion: Den bestemmes af `hio_tls/ktls` i afhængighedsgrafen. `Client::ktls_conn_cnt()` og `user_tls_size()` rapporterer om afbelastningen af ledige forbindelser.

Aktiver dem efter behov under afhængighederne i `Cargo.toml`, f.eks. for at aktivere både JSON og TLS: `features = ["json", "tls"]`.

## Klient

`ClientBuilder::new(driver)` modtager en driver, og build giver en klonbar `Client`. En kloning øger kun referenceantallet én gang, og alle handles deler forbindelsespulje, resolver og TLS-konfiguration.

Klokken i `Client<D, C = SystemClock>` og `ClientBuilder<D, C = SystemClock>` er en generisk parameter; standardklokken er systemklokken.

Almindelige konfigurationer:

- `with_timeout(Duration)`: Standardfrist for hele anmodningen; `.timeout()` kan tilsidesætte den pr. anmodning.
- `with_read_timeout(Duration)`: Tidsgrænsen for inaktivitet ved en enkelt læsning, standard `None`; den gælder for TLS-håndtryk, responshoveder og modtagelse af datastykker i responsbrinten. Tidsgrænsen nulstilles automatisk ved hver dataudveksling, og stillestående døde HTTP/2-forbindelser lukkes og fjernes automatisk. `.read_timeout()` kan overskrive den pr. anmodning.
- `with_pool_cfg(PoolCfg)`: Maksimalt antal ledige forbindelser pr. websted og globalt samt deres levetid i ledig tilstand.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` eller `H2PriorKnowledge`.
- `with_max_redirect(u32)`: Standard er 5; ved 0 følges omdirigeringer ikke.
- `with_resolver(Resolver)`: Udskifter standard-DNS-resolveren (som som standard indlæser systemets DNS-konfiguration via `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: Udskifter klokken, der bruges til inaktivitetstidsstempler, og ændrer byggestrukturens klokkeparameter til `C2`; i deterministiske tests indgives en simuleret driver.
- `with_tls_cfg(ClientConfig)`: Bruger en komplet rustls-konfiguration bygget af kalderen (og erstatter dermed de indbyggede rodcertifikater); under opbygningen overskrives `alpn_protocols` stadig, og ekstraktion af trafiknøgler aktiveres.
- `with_root_cert(der)`: Tilføjer et DER-tillidsanker oven på de indbyggede Mozilla-rodcertifikater (`webpki-roots`).

Som standard er de indbyggede Mozilla-rodcertifikater (`webpki-roots`) aktiveret, så almindelige HTTPS-websteder kan anmodes direkte uden yderligere konfiguration. Hvis der kræves selvsignerede eller private CA-certifikater, kan tillidsankret tilføjes med `.with_root_cert(der)`, eller konfigurationen kan tilpasses fuldt ud med `.with_tls_cfg(cfg)`.

```rust
// Få direkte adgang til HTTPS på det offentlige internet med de indbyggede rodcertifikater; til private CA kan tillidsankret tilføjes med .with_root_cert(der)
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

`Client` tilbyder `get`, `post`, `put`, `delete`, `head`, `patch`, `options` og `request(method, url)`. Metoderne i `RequestBuilder<'a, D, C>` er alle kædedygtige, og URL'er samt felter bruger `Cow` til at låne inputtet fra kalderen:

- `header(name, value)`: Tilføjer et felt; navnet konverteres til små bogstaver. Både navn og værdi kan lånes som `&str`, og op til 8 felter gemmes inline.
- `body_buf(impl IoBuf)`: Kopierer det synlige præfiks til et legeme i hukommelsen.
- `body_local(LocalBuf)`: Overdrager direkte legemet i hukommelsen uden yderligere kopiering.
- `body_file(file, offset, len)`: Bruger et filinterval som anmodningslegeme.
- `timeout(Duration)`: Tilsidesætter fristen for denne anmodning.
- `read_timeout(Duration)`: Overskriver tidsgrænsen for inaktivhed ved læsning for denne anmodning.
- `json_body(&T)`: Serialiserer til et JSON-legeme og angiver indholdstypen.
- `send()`: Sender via standardpipelinen.
- `send_with(mid)`: Lægger endnu et middlewarelag uden om `Client::execute`.
- `into_request()`: Parser kun URL'en og returnerer `Request`, så tilpassede tjenester nemt kan komponeres.

`Response` eksponerer:

- `status()`: En `StatusCode`, hvorfra man kan læse `as_u16()` og `reason()` samt afgøre kategorien med `is_success()` / `is_bodyless()`.
- `header(name)`: Finder det første felt efter navn uden hensyn til store og små bogstaver.
- `header_li()`: Returnerer en nul-allokerende iterator, der gennemløber alle felter i den rækkefølge, de blev modtaget i.
- `chunk_managed()`: Returnerer næste `LocalBuf`-fragment og `None` ved afslutning.
- `into_buf()`: Samler den resterende responsbrint i en `LocalBuf`. Standardklientens respons indeholder allerede hele responsbrinten, så `into_buf()` returnerer bufferten synkront uden at omslutte den i en `Result`.
- `json::<T>()`: Afkoder resten af svarlegemet som JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: Læser eller justerer dynamisk tidsgrænsen for inaktivhed ved modtagelse af den efterfølgende responsbrint.

Anmodningsbrint, metode og statuskode er henholdsvis af typerne `Body`, `Method`, `StatusCode` og `HeaderPair`; `Method` og `StatusCode` stammer fra `hio_http_base::vocab` og deles med serveren. Udvidede metoder valideres med `custom_method(name)` efter token-syntaksen i RFC 9110 og returnerer metodens variant samt det oprindelige token; byggestrukturens `method(name)` erstatter metoden direkte.

## Middleware

Middleware er baseret på `AsyncFn`: En tjeneste er en vilkårlig `AsyncFn(Request) -> Result<Response>`, og middleware er `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` komponerer de to, og `Middleware` omslutter det komponerede resultat yderligere, så hele kæden er uden dynamisk dispatch.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware, der skal gemme konfiguration, implementeres med `Mid`: Dens `run`-metode tager den interne tjeneste som en generisk parameter, så hjælpefunktioner ikke behøver at navngive den konkrete tjenestetype og stadig er fuldt monomorfiseret.

- `retry_mid(RetryCfg)`: Genforsøger kun idempotente metoder; standardantallet er to genforsøg. `RetryCfg` understøtter `with_max_retry`, `with_delay` og `with_backoff`, og de indbyggede betingelser omfatter `UnexpectedEof`, forbindelsesreset, brudte rør og tidsudløb. Anmodninger med en responsbrint, der ikke kan genafspilles (f.eks. en åben fil), genforsøges ikke.
- `timeout_mid(Duration)`: Frist for hvert enkelt forsøg; ved timeout returneres `ReqError::Timeout`.
- `header_mid(name, value)`: Indsætter feltet, når det mangler.
- `bearer_auth_mid(token)`: Indsætter `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` tilslutter rå `AsyncFn`-middleware, og `Middleware::with_mid` tilslutter en `Mid`-konstruktør; de to kan bruges skiftevis i kædede kompositioner.

## Trådlokal standardklient

`install_default_client(client)` installerer en konkret klient på den aktuelle tråd, og `clear_default_client()` fjerner den. Derefter kan frie funktioner kaldes direkte uden eksplicit at have en klient:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

De frie funktioner omfatter `get`, `post`, `put`, `delete`, `head`, `patch`, `options` og `request(method, url)`. De returnerer en `DefaultRequestBuilder`, og efter afsendelse modtages en `DefaultResponse`. Standardplaceringen gemmes med `thread_local! { LazyCell<RefCell<Option<...>>> }` og allokerer intet, når den ikke bruges.

Denne genvej kræver typeudviskning af den konkrete driver og boxer derfor en lokal future ved hvert kald; den typede `Client` og hele middlewarepipelinen forbliver uden boxing. Afsendelse uden en installeret klient returnerer `ReqError::NoDefaultClient`.

## Genbrug af forbindelser og protokolforhandling

HTTP/1.1-forbindelser placeres i `ConnPool` efter websted. Når responsbrinten er fuldstændig tømt, og `keep-alive` er aktivt, returneres forbindelsen til puljen med `mark_reusable`. Hvis anmodningshovedet indeholder `Connection: close`, returneres forbindelsen ikke til puljen, selv hvis responsen angiver en persistent forbindelse; den kasseres i stedet tidligt. Forbindelser, der fejler på grund af protokolfejl eller tidsudløb, lukkes direkte. En 1 Hz-rydningstimer på eksekutoren fjerner forældede ledige forbindelser. `Client::idle_conn_cnt()` og `idle_site_cnt()` kan bruges til at overvåge puljens tilstand; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` og `driver` er øvrige overvågningspunkter.

HTTP/2-forbindelser gemmes pr. websted i en enkeltkernemappning, og flere anmodninger på samme forbindelse har hver sin uafhængige `H2Stream`. Når forbindelsen modtager `GOAWAY`, fejler under overførsel eller lukkes, fjernes den ved næste opslag, og en ny oprettes efter behov. Mappningen har en øvre grænse for antallet af websteder; når grænsen overskrides, fjernes først de forbindelser, der ikke er tilgængelige. Antallet af samtidige strømme tælles i overensstemmelse med RFC 9113 §5.1.2: Lokalt sendte strømme med `END_STREAM` regnes fortsat som half-closed og optager en plads på modpartens side, indtil også svarsiden afsluttes. Interne `1xx`-svar kasseres og medregnes ikke i grænsen for samtidige strømme; `1xx`-svar med `END_STREAM` samt flere end 8 `1xx`-svar nulstilles som strømfejl. `te` videresendes kun, når værdien er `trailers`; øvrige forbindelsesrelaterede felter sendes ikke. Forsinkede `DATA`-meddelelser på lukkede strømme medregnes fortsat i forbindelsens vindue, og kvoten returneres i batcher af halv vinduestørrelse som ved normal modtagelse, uden at forstørre `WINDOW_UPDATE` pr. frame.

Ved valg af protokol:

- Klartekst med `H2PriorKnowledge`: `TcpStream` opdeles direkte, og HTTP/2 prior knowledge sendes.
- Klartekst med andre politikker: Der bruges HTTP/1.1.
- TLS: Efter håndtrykket aflæses ALPN. Hvis `h2` forhandles, overgives TLS-strømmen til HTTP/2. Hvis `H2PriorKnowledge` ikke forhandler `h2`, returneres straks en protokolfejl; øvrige strategier falder tilbage til HTTP/1.1.

Når URL-værten er en IPv4- eller IPv6-literal, oprettes der direkte forbindelse uden DNS-opslag; andre værter behandles med Happy Eyeballs v2 i henhold til RFC 8305: AAAA- og A-opslag køres parallelt, resultaterne flettes efter familie, og den næste forbindelse påbegyndes hvert 250. millisekund. Den første, der lykkes, vinder, og de øvrige forsøg annulleres. Hvis opslaget for én familie mislykkes eller er tomt, blokerer det ikke den anden familie.

Omdirigeringer følges som standard i højst 5 hop, og 301, 302, 303, 307 og 308 understøttes. 303 samt ikke-idempotente anmodninger ved 301/302 ændres til `GET`, og anmodningslegemet kasseres, samtidig med at felter, der beskriver legemet, fjernes; 307/308 bevarer metoden og et anmodningslegeme, der kan afspilles igen, og hvis det ikke kan afspilles igen, returneres svaret uændret. Relative `Location`-værdier sammenføjes i henhold til RFC 3986; rene fragmentreferencer som `#fragment` bevarer den aktuelle sti og forespørgselsstreng, og ved cross-origin-omdirigeringer fjernes felterne `authorization`, `cookie`, `proxy-authorization` og det gamle `host`-felt. Når hopene er opbrugt, returneres `ReqError::TooManyRedirect`; hvis `with_max_redirect` sættes til 0, følges omdirigeringer ikke, og `3xx`-svaret returneres direkte.

## Filstruktur

- `src/client/`: Klient, builder, anmodninger og svar, standardklient samt protokolfordeling. Opdelt efter ansvar i `mod.rs` (klientens kerne og protokolfordeling), `builder.rs` (klientpolitik og TLS-konfiguration), `h2_pool.rs` (multiplekseret forbindelsesskema og oprydning af ledige forbindelser), `request.rs` (anmodningsmodel og builder), `response.rs` (svarhoveder og strømningsbaserede svarlegemer), `conn.rs` (overførsel og forbindelsesleje), `redirect.rs` (genafspilning ved omdirigering) og `default.rs` (trådlokal standardklient).
- `src/mid.rs`: `AsyncFn`-middleware, `Next`, `pipe`, `Middleware` samt genforsøg, timeout og headerindsættelse.
- `src/auth.rs`: URL-parsing og en 24 byte stor inline-authority.
- `src/pool/`: Ledig forbindelsespulje med kontrol pr. vært og samlet antal samt genindvindingshooks. Opdelt i `mod.rs` (politik), `inner.rs` (værttabel og LRU-heap), `lease.rs` (puljehåndtag og leje) og `reclaim.rs` (genindvindingshooks).
- `src/h1/`: HTTP/1.1-hovedvisning, chunked-læsning og anmodningskodning. Opdelt i `scan.rs`, `head.rs`, `conn.rs` og `encode.rs`. Generel grammatik og læsevindue stammer fra `hio_http1`; `scan.rs` bevarer kun en let indpakning specifikt tilpasset HTTP/1.1.
- `src/h2/`: HTTP/2-klientens multipleksering, tovejs flowkontrol, strømtilstandsmaskine og forbindelsesindgang. Opdelt i `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs` og `stream.rs`. Ramme-af- og -inkodning samt konstanter stammer fra `hio_h2::frame`.
- `src/error.rs`: Samlet `ReqError` med transparent videresendelse af afhængighedsfejl.
- `tests/client.rs`: End-to-end-tests for HTTP/1.1, HTTP/2, filupload, omdirigering, JSON, middleware, standardklient og TLS.
- `tests/read_timeout.rs`: Testtilfælde for timeout ved inaktiv læsning, nulstilling af langsomme strømme, afkortning af store legemer, arvelighed ved omdirigering samt fjernelse af zombieforbindelser fra HTTP/2-multipleksering.
- `tests/h1.rs`: Testtilfælde for scanning af HTTP/1.1-meddelelser og fortolkning af hoveder.
- `tests/h2.rs`: HPACK-kodning og -afkodning, frame-tilstandsmaskine, flowkontrol samt regressionstests for annullering og opvågning.
- `tests/pool.rs`: Testtilfælde for forbindelsespuljens leje, øvre grænse pr. vært og genindvinding.
- `tests/miri_mem.rs`: Annullering, genforsøg ved delvise pakker, annullering af hundrede strømme, oprydning til nul og tæthedsanalyse af tusind forbindelser.

## Test

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Simuleringsdelen i `tests/miri_mem.rs` køres under Miris Tree Borrows og strenge proveniens-kontroller; den rigtige loopback-del opretter tusind keep-alive-forbindelser på Linux og macOS, udskriver `ktls_cnt`, `user_tls_size`, `rss_delta_kb` og `kb_per_conn` og kontrollerer, at antallet af deskriptorer er tilbage på udgangspunktet. Når `ktls` er aktiveret på Linux, og `tls`-modulet er indlæst i kernen, skal `ktls_cnt` være 1000 og `user_tls_size` være 0; ellers skiftes der tilbage til TLS i brugerlandet med et forbrug på under 2 KB pr. forbindelse.

## Detaljer om ydeevneevaluering

${ ./bench/detail.md }
