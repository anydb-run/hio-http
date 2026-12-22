# hio_req

hios trådlokala HTTP-klient.

Den sätter URL:er och anslutningspoolar, HTTP/1.1-meddelanden, HTTP/2-multiplexering, HPACK, DNS, TLS och JSON i samma lager, men varje komponent är oberoende: varje anslutning tillhör endast en kärna, tillstånd hanteras av `Rc`, `RefCell` och `Cell`, och den heta sökvägen saknar lås och atomära operationer.

Övre lager kan skriva `get`, `post` och `.await` på samma sätt som vanliga klienter, medan grunden fortfarande återanvänder enskärna anslutningspoolar och multiplexerade anslutningar; mellanskikt kombineras med Rust 2024s `AsyncFn`, och hela kedjan monomorfiseras vid kompileringstid utan att generera `Box<dyn ...>`.

## Prestandamätning

${ ./bench.md }

## Huvudkaraktäristiska

- Enskärnig och låsfri: anslutningspool, strömtabeller och flödesfönster modelleras efter trådäganderätt och delas inte mellan kärnor.
- Anslutningsåteranvändning: HTTP/1.1-inaktiva anslutningar återvinns per site; när ett `keep-alive`-svar är dränerat återgår det automatiskt till poolen; HTTP/2-anslutningar hålls permanenta per site och återanvänds.
- Automatisk protokollförhandling: TLS erbjuder `h2` och `http/1.1` enligt `AlpnPolicy`; efter handskakning väljs multiplexering eller meddelandebaserad anslutning utifrån `alpn_protocol`; i klartext kan HTTP/2-prior knowledge användas direkt.
- Nollkopieringsuppladdning: `.body_file(file, offset, len)` använder `send_file` på anslutningar i klartext eller med kärnaoffload; med användarstatus-TLS återgår automatiskt till krypterad läsning/skrivning och kringgår aldrig skyddet av TLS-postar.
- Nollkopieringsmottagning: HTTP/2s `chunk_managed` returnerar poolade ramblock direkt; HTTP/1.1 kopierar en del från anslutningens läsfönster och återger fönstret omedelbart.
- Monomorfiserade mellanskikt: `AsyncFn`, `Next`, `pipe` och `Middleware` utgör en paketeringsfri pipeline; återsökning, tidsgräns och autentiseringshuvuden inlinas alla vid kompileringstid.
- Strikt meddelandeskydd: konfliktande `Content-Length`, samexisterande `Transfer-Encoding` och `Content-Length`, obs-fold samt andra risker för request smuggling avvisas.
- Valfritt JSON: `sonic-rs` integreras endast när `json`-funktionen är aktiverad; standardbygget har inga JSON-beroenden.
- Standardinnehållsval och strömmad dekomprimering: Om anroparen inte uttryckligen anger `accept-encoding` och inte använder `Range`/`HEAD`, skickas automatiskt `zstd, br, gzip`; svarsinnehållet avkodas inkrementellt i `chunk_managed`, `into_buf` och `json`. `auto_decompress(false)` bevarar de komprimerade bytena i sin ursprungliga form; om dekomprimeringen misslyckas förstörs anslutningen istället för att återföras till poolen. Funktionen `compress` är aktiverad som standard.

## Användning och gränssnitt

Följande exempel motsvarar `examples/req_basic.rs`; den startar en keep-alive-server på en deterministisk simulerad backend och demonstrerar stegvis återförsöksmellanskikt, autentiseringshuvudmellanskikt, trådspecifika `get`/`post` samt `into_buf`.

```rust
//! HTTP/1.1-demonstration som körs på en deterministisk simulerad backend.
//!
//! Programmet startar först en keep-alive-server in-process, avskär med flit det första svaret så att återförsöksmellanskiktet har att göra,
//! och skickar sedan request via respektive typad klient och trådspecifika bekvämhetsfunktioner.
//! Ingen faktisk socket röras under hela körningen, så den kan slutföras omedelbart på vilken plattform som helst.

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

/// Maximalt antal byte som demonstrationsservern läser per läsning.
const READ_CHUNK: usize = 4096;

/// Svarskroppen som servern returnerar när anslutningen fungerar korrekt.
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

    // Första request stöter på ett avskuret svar; återförsöksmellanskiktet öppnar en ny anslutning och lyckas.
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

    // Huvudmellanskiktet injicerar ett fält i en vanlig request.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Bekvämhetsvägen använder den trådspecifika standardklienten.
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

    // Mellanskiktskonstruktorn är bara ett vanligt värde; denna rad visar att man kan konstruera en hjälpsvärde för huvuden utan att hålla en klient.
    let _mid = header_mid("x-example", "value");
  });
}

/// Läser in fler byte till `buf`; returnerar `false` när inmatningen är slut.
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

/// Läser en requesthuvud och returnerar dess längd.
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

/// Hanterar keep-alive-request; det första svaret avskärs med flit.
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

## Funktionsportar

Inga valfria beroenden är aktiverade som standard.

- `json`: aktiverar `sonic-rs`-koder/däkoder, lägger till `.json_body()`, `Response::json()` och `DefaultResponse::json()`.
- `tls`: Aktiverar `hio_tls`, `rustls` och `webpki-roots`; lägger till HTTPS, inbakade Mozilla-rotcertifikat, ALPN-förhandling, `ClientBuilder::with_tls_cfg` och `with_root_cert`.

kTLS har ingen egen `hio_req`-funktion: den bestäms av `hio_tls/ktls` i beroendegraphen. `Client::ktls_conn_cnt()` och `user_tls_size()` rapporterar offload-status för inaktiva anslutningar.

Slå på i beroendefältet i `Cargo.toml` efter behov, t.ex. aktivera JSON och TLS samtidigt: `features = ["json", "tls"]`.

## Klient

`ClientBuilder::new(driver)` tar emot en drivrutin; efter bygget fås en klonbar `Client`. En klon ökar bara referensräknaren en gång; alla handtag delar anslutningspool, parser och TLS-konfiguration.

Klockan i `Client<D, C = SystemClock>` och `ClientBuilder<D, C = SystemClock>` är en generisk parameter; standard är systemklockan.

Vanliga konfigurationer:

- `with_timeout(Duration)`: standardtidsgräns för hela request; `.timeout()` kan åsidosätta per request.
- `with_read_timeout(Duration)`: Inaktivitetstidslimit för enskilt läs, standard `None`; täcker TLS-handskak, responshuvuden och mottagning av svarskropp i block, återställs automatiskt vid varje mottagen data, HTTP/2 tysta döda anslutningar stängs och rensas automatiskt, `.read_timeout()` kan åsidosättas per begäran.
- `with_pool_cfg(PoolCfg)`: max antal inaktiva anslutningar per site och globalt, samt inaktiv leverantid.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` eller `H2PriorKnowledge`.
- `with_max_redirect(u32)`: standard 5; vid 0 följs inga omdirigeringar.
- `with_resolver(Resolver)`: Ersätter standard-DNS-resolvern (som som standard laddar systemets DNS-konfiguration via `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: Ersätter klockan som används för inaktivitetstidsstämplar och ändrar byggarens klockparameter till `C2`; i deterministiska tester skickas en simulerad drivrutin.
- `with_tls_cfg(ClientConfig)`: Använder den fullständiga rustls-konfiguration som anroparen bygger (ersätter inbakade rotcertifikat); vid byggtid åsidosätts dock fortfarande `alpn_protocols` och extraktion av trafikscknyttel aktiveras.
- `with_root_cert(der)`: Lägger till en DER-förtroendeankare ovanpå de inbakade Mozilla-rotcertifikaten (`webpki-roots`).

Inbakade Mozilla-rotcertifikat (`webpki-roots`) är aktiverade som standard, så vanliga HTTPS-sajter kan anropas utan extra konfiguration; för självsignerade eller privata CAs kan man anropa `.with_root_cert(der)` för att lägga till en förtroendeankare, eller `.with_tls_cfg(cfg)` för helt anpassad konfiguration.

```rust
// Använder inbakade rotcertifikat direkt för publika HTTPS; för privata CAs kan .with_root_cert(der) anropas för att lägga till en förtroendeankare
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

`Client` tillhandahåller `get`, `post`, `put`, `delete`, `head`, `patch`, `options` och `request(method, url)`. Metoderna i `RequestBuilder<'a, D, C>` är alla kedjningsbara; URL:er och fält lanas via `Cow` från anroparens indata:

- `header(name, value)`: Lägger till ett fält; namnet konverteras alltid till gemener, namn och värde kan lanas som `&str`, och fält lagras inline om antalet inte överskrider 8.
- `body_buf(impl IoBuf)`: kopierar det synliga prefixet till en minneskropp.
- `body_local(LocalBuf)`: överlåter minneskroppen direkt utan ytterligare kopiering.
- `body_file(file, offset, len)`: använder en filintervall som requestkropp.
- `timeout(Duration)`: åsidosätter tidsgränsen för denna request.
- `read_timeout(Duration)`: Åsidosätter inaktivitetstidslimiten för läsning i denna begäran.
- `json_body(&T)`: serialiserar till JSON-kropp och sätter innehållstypen.
- `send()`: skickar via standardpipen.
- `send_with(mid)`: lager ytterligare ett mellanskikt utanför `Client::execute`.
- `into_request()`: parser endast URL:en och returnerar `Request`, underlättar anpassade tjänstekombinationer.

`Response` exponerar:

- `status()`: Returnerar `StatusCode`, där `as_u16()` och `reason()` kan läsas samt `is_success()` / `is_bodyless()` avgör kategorin.
- `header(name)`: hittar första fältet efter namn, skiftlägesokänsligt.
- `header_li()`: Returnerar en nollallokerande iterator som itererar över alla fält i linjär ordning.
- `chunk_managed()`: returnerar nästa `LocalBuf`-bit; returnerar `None` vid slut.
- `into_buf()`: Samlar kvarvarande svarskropp i en `LocalBuf`. Standardklientens svar innehåller redan den fullständiga svarskroppen; dess `into_buf()` returnerar buffern synkront utan att linda i `Result`.
- `json::<T>()`: avkodar den kvarvarande svarskroppen till JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: Läs eller justera dynamiskt inaktivitetstidslimiten för mottagning av följande svarskropp.

Typerna för begärankropp, metod och statuskod är `Body`, `Method`, `StatusCode` och `HeaderPair` respektive; `Method` och `StatusCode` kommer från `hio_http_base::vocab` och delas med servern. Utökade metoder valideras med `custom_method(name)` enligt RFC 9110s token-syntax och returnerar metodvarianten samt den ursprungliga token:n; byggarens `method(name)` ersätter metoden direkt.

## Mellanskikt

Mellanskikt baseras på `AsyncFn`: tjänsten är godtycklig `AsyncFn(Request) -> Result<Response>`, mellanskikt är `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` kombinerar dem, `Middleware` packar in kombinationen ytterligare; hela kedjan saknar dynamisk dispatch.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Mellanskikt som behöver lagra konfiguration implementeras via `Mid`: dess `run`-metod tar den inre tjänsten som generisk parameter, så hjälpfunktioner behöver inte namnge den specifika tjänstetypen och förblir helt monomorfiserade.

- `retry_mid(RetryCfg)`: Försöker endast idempotenta metoder; standard är två försök. `RetryCfg` stödjer `with_max_retry`, `with_delay` och `with_backoff`; inbyggd bedömning täcker `UnexpectedEof`, återställd anslutning, stängd rör och tidslimit. Begäran med oåteranvändbar svarskropp (t.ex. en öppen fil) försöks ej.
- `timeout_mid(Duration)`: tidsgräns per enskilt försök; vid tidsgränsoverskridning returneras `ReqError::Timeout`.
- `header_mid(name, value)`: injiceras om fältet saknas.
- `bearer_auth_mid(token)`: injicerar `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` ansluter ett rakt `AsyncFn`-mellanskikt, `Middleware::with_mid` ansluter en `Mid`-konstruktorn; de kan växla kedjbart.

## Trådspecifik standardklient

`install_default_client(client)` installerar en specifik klient på den aktuella tråden, `clear_default_client()` tar bort den. Därefter kan fria funktioner anropas direkt utan att explicit hålla en klient:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Fria funktioner inkluderar `get`, `post`, `put`, `delete`, `head`, `patch`, `options` och `request(method, url)`, som returnerar `DefaultRequestBuilder` och ger `DefaultResponse` vid sändning. Standardplåsen lagras med `thread_local! { LazyCell<RefCell<Option<...>>> }` och allokeras ej när den inte används.

Denna bekvämhetssväg kräver typavlägsnande av den specifika drivrutinens typ, så varje anrop paketerar en lokal future; den typade `Client` och hela mellanskiktspipen förblir paketeringsfria. Vid skick utan installerad klient returneras `ReqError::NoDefaultClient`.

## Anslutningsåteranvändning och protokollförhandling

HTTP/1.1-anslutningar placeras i `ConnPool` per sajt. När svarskroppen är helt tömd och `keep-alive` gäller, returneras anslutningen till poolen via `mark_reusable`; om begäran har `Connection: close` i huvudet returneras den ej till poolen även om svaret deklarerar en persistent anslutning. Anslutningar som späts, har protokollfel eller överskridit tidslimit stängs direkt. En 1 Hz-återvinningskrok på exekveraren rensar utgående inaktiva anslutningar; `Client::idle_conn_cnt()` och `idle_site_cnt()` ger insyn i poolstatusen; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` och `driver` är de övriga observationsingångarna.

HTTP/2-anslutningar sparas per webbplats i en enkl kärnmappning, och flera anrop på samma anslutning har varsin oberoende `H2Stream`. När anslutningen tar emot `GOAWAY`, misslyckas under överföring eller stängs, tas den bort vid nästa sökning och en ny skapas vid behov; mappningen har en övre gräns för antalet webbplatser, och om gränsen överskrids tas först de oanvändbara anslutningarna bort. Antalet samtidiga strömmar räknas enligt RFC 9113 §5.1.2: lokalt har `END_STREAM` skickats för strömmar som fortfarande räknas som half-closed och upptar mottagarens platser tills även svarsändan avslutas. Mellanliggande `1xx`-svar kasseras och räknas inte mot gränsen för samtidiga anrop; `1xx`-svar med `END_STREAM` samt fler än 8 `1xx`-svar återställs som strömfel. `te` vidarebefordras endast om värdet är `trailers`; övriga anslutningsrelaterade fält tas inte med. Försenade `DATA`-meddelanden på en redan stängd ström räknas fortfarande mot anslutningens fönster, och deras kvot återlämnas i omgångar enligt samma halva fönster som den normala mottagningsvägen, utan att `WINDOW_UPDATE`-meddelandena ökar för varje enskild ram.

Vid protokollval:

- Klartext med `H2PriorKnowledge`: splittar `TcpStream` direkt och skickar HTTP/2-prior knowledge.
- Klartext med andra policyer: använder HTTP/1.1.
- TLS: Efter handskakningen läses ALPN. Om `h2` förhandlas fram delas TLS-strömmen upp och går över till HTTP/2; om `H2PriorKnowledge` inte förhandlar fram `h2` returneras direkt ett protokollfel, och andra policyer faller tillbaka till HTTP/1.1.

När URL-värden är ett IPv4- eller IPv6-literal, ansluts direkt utan DNS-query; övriga värden hanteras enligt RFC 8305s Happy Eyeballs v2: parallella AAAA- och A-queries, växelvis ordnade per familj, nästa anslutning initieras var 250:e millisekund; den första som lyckas vinner och de övriga försöken avbryts. En familjens queryfel eller tomt resultat dröjer inte den andra familjen.

Omdirigeringar följs som standard maximalt 5 hoppel; 301, 302, 303, 307 och 308 stödjs. Vid 303 samt 301/302 konverteras icke-idempotenta request till `GET` och requestkroppen kasseras, medan fält som beskriver kroppen tas bort; 307/308 bevarar metoden och återspeglarbar kropp, vid ej återspeglarbar returneras svaret oförändrat. Relativa `Location`-värden sammanfogas enligt RFC 3986; fragmentreferenser som `#fragment` behåller aktuell sökväg och frågesträng, källöverskridande hopp raderar `authorization`, `cookie`, `proxy-authorization` och den tidigare `host`. När max antal hoppel nås returneras `ReqError::TooManyRedirect`; med `with_max_redirect` satt till 0 följs inga omdirigeringar och `3xx`-svaret returneras direkt.

## Filstruktur

- `src/client/`: klient, byggare, anrop och svar, standardklient samt protokollfördelning. Indelad efter ansvar i `mod.rs` (klientkärna och protokollfördelning), `builder.rs` (klientpolicyer och TLS-konfiguration), `h2_pool.rs` (multiplexerad anslutningstabell och rensning av inaktiva anslutningar), `request.rs` (anropsmodell och byggare), `response.rs` (svarsheadrar och strömmade svarskroppar), `conn.rs` (överföring och anslutningsuthyrning), `redirect.rs` (omdirigering och omkörning), `default.rs` (trådlokal standardklient).
- `src/mid.rs`: `AsyncFn`-mellanskikt, `Next`, `pipe`, `Middleware` samt återförsök, tidsgräns och huvudinjicering.
- `src/auth.rs`: URL-parsning och 24 bytes inline authority.
- `src/pool/`: inaktiv anslutningspool med begränsning per webbplats och totalt samt återvinningshooks, indelad i `mod.rs` (policy), `inner.rs` (webbplatstabell och LRU-hög), `lease.rs` (poolhandtag och uthyrning), `reclaim.rs` (återvinningshooks).
- `src/h1/`: HTTP/1.1-headervy, chunkad läsning och anropskodning, indelad i `scan.rs`, `head.rs`, `conn.rs` och `encode.rs`; allmän grammatik och läsfönster kommer från `hio_http1`, och `scan.rs` innehåller enbart en tunn inneslutning specialanpassad för HTTP/1.1.
- `src/h2/`: HTTP/2-klientens multiplexering, dubbelriktad flödeskontroll, flödestillståndsmaskin och anslutningsingång, indelad i `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs` och `stream.rs`; ramkodning/-avkodning samt konstanter kommer från `hio_h2::frame`.
- `src/error.rs`: enhetlig `ReqError`, beroendefel forwarderas transparent.
- `tests/client.rs`: HTTP/1.1, HTTP/2, filuppladdning, omdirigeringar, JSON, mellanskikt, standardklient och TLS end-to-end-testfall.
- `tests/read_timeout.rs`: testfall för läsning med inaktiv timeout, återställning av långsamma flöden, trunkering av stora kroppar, arv vid omdirigering samt borttagning av zombieanslutningar i HTTP/2-multiplexering.
- `tests/h1.rs`: testfall för skanning av HTTP/1.1-meddelanden och parsning av headrar.
- `tests/h2.rs`: HPACK-kodning/avkodning, rammaskin, flödeskontroll, avbrott och väckning – regressionstestfall.
- `tests/pool.rs`: testfall för uthyrning i anslutningspoolen, övre gräns per webbplats och återvinning.
- `tests/miri_mem.rs`: avbrott, delvispaket-återförsök, hundraströms-avbrott, återvinningsnollställning och tusenanslutningstäthetsrevision.

## Test

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Den simulerade delen av `tests/miri_mem.rs` körs under Miris Tree Borrows och strikt provenienskontroll; den faktiska loopback-delen etablerar tusen keep-alive-anslutningar på Linux och macOS, skriver ut `ktls_cnt`, `user_tls_size`, `rss_delta_kb` och `kb_per_conn`, samt verifierar att deskriptorantalet återgår till startvärdet. På Linux med `ktls` aktiverat och kärnan med modulen `tls` inladdad, ska `ktls_cnt` vara 1000 och `user_tls_size` vara 0; annars återgår till användarstatus-TLS med under 2 KB per anslutning.

## Detaljerad prestandautvärdering

${ ./bench/detail.md }
