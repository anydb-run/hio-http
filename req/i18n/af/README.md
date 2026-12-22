# hio_req

hio se draadlokale HTTP-kliënt.

Dit plaas URL's en verbindingspoele, HTTP/1.1-boodskappe, HTTP/2-multipleksing, HPACK, DNS, TLS en JSON op dieselfde vlak, maar elke komponent is onafhanklik: elke verbinding behoort aan een kern, en staat word bestuur deur `Rc`, `RefCell` en `Cell`; die warmbaan bevat geen sluite of atomêre operasies nie.

Op die boonse vlak kan jy `get`, `post` en `.await` skryf soos by gewone kliënte; onderaan word die enkele-kern-verbindingspoel en gemultiplekseerde verbindings steeds hergebruik; middleware word saamgevoeg met Rust 2024 se `AsyncFn`, en die hele ketting word op kompiltydstip monomorfiseer sonder om `Box<dyn ...>` te genereer.

## Prestasie-evaluering

${ ./bench.md }

## Kernkenmerke

- Enkel-kern sonder sluite: verbindingspoel, stroomtabelle en stroombeheervensters word volgens draadeienaarskap gemodelleer en word nie oor kerne gedeel nie.
- Verbindingshergebruik: HTTP/1.1-vrye verbindings word per webwerf herwin; na `keep-alive`-respons geleedheid word hulle outomaties terug na die poel gestuur; HTTP/2-verbindings bly permanent per webwerf en word hergebruik.
- Outomatiese protokolonderhandelings: TLS verskaf `h2` en `http/1.1` volgens `AlpnPolicy`; na die handdruk word of multipleksing of boodskapverbinding gekies volgens `alpn_protocol`; in-the-clear kan HTTP/2-voorafkennis direk gebruik word.
- Nul-kopie-oplaai: `.body_file(file, offset, len)` gebruik `send_file` op in-the-clear of kern-ontlaaide verbindings; op gebruikersruimte-TLS word outomaties teruggevra na versleutelde lees/skryf, en reeksbeskerming word nooit omseil nie.
- Nul-kopie-ontvanger: HTTP/2 se `chunk_managed` retourneer direk gepoolde raamblokke; HTTP/1.1 kopieer een keer uit die verbinding-leesvenster en gee die venster onmiddellik terug.
- Monomorfiseerde middleware: `AsyncFn`, `Next`, `pipe` en `Middleware` vorm 'n nul-box-pyp; herpoging, oorloop en outentisering-koppe word almal op kompiltydstip ingebou.
- Streng boodskapbeskerming: konflikte in `Content-Length`, gelyktydige `Transfer-Encoding` en `Content-Length`, obs-fold en ander versoek-smokkeler-risiko's word geweier.
- Opsionele JSON: `sonic-rs` word slegs ingevat wanneer die `json`-eieenskap geaktiveer is; die standaardopbou het geen JSON-afhanklikhede nie.
- Standaardinhoudsonderhandeling en gestroomde dekompresie: wanneer die aanroeper nie `accept-encoding` uitdruklik verklaar nie en ook nie `Range`/`HEAD` gebruik nie, word `zstd, br, gzip` outomaties gestuur; die responsliggaam word inkrementeel ontsluit in `chunk_managed`, `into_buf` en `json`. `auto_decompress(false)` behou die oorspronklike gekompresseerde grepe, en 'n dekompresiefout sal die verbinding besmet eerder as om dit terug te plaas in die poel. Die `compress`-kenmerk is standaard ingeskakel.

## Gebruik en koppelvlak

Die volgende voorbeeld, soos in `examples/req_basic.rs`, begin 'n keep-alive-dienaar op 'n deterministiese gesimuleerde agterkant en wys herpoging-middleware, outentisering-kop-middleware, draad-lokale `get`/`post` en `into_buf` in volgorde.

```rust
//! 'n HTTP/1.1-demonstrasie wat op 'n deterministiese gesimuleerde agterkant loop.
//!
//! Die program begin eers 'n keep-alive-dienaar binne die proses en snip die eerste respons opdoelmatig af sodat die herpoging-middleware werk het,
//! en stuur dan versoeke onderskeidelik deur die getipeerde kliënt en die draad-lokale gemakfunksies.
//! Werklikke sokkels word nie aangeraak nie, dus kan dit op enige platform onmiddellik voltooi word.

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

/// Maksimale aantal byte wat die demo-dienaar in 'n enkele lees kan.
const READ_CHUNK: usize = 4096;

/// Die responslyf wat die dienaar na 'n geslaagde verbinding terugkeer.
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

    // Die eerste versoek loop in 'n afgesnyde respons; die herpoging-middleware open 'n nuwe verbinding en slaag.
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

    // Die kop-middleware spuit 'n veld in 'n gewone versoek in.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Die gemakpad gebruik die draad-lokale verstek-kliënt.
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

    // Middleware-konstruktors is net gewone waardes; hierdie lyn wys slegs dat kop-hulpswaardes geskep kan word sonder 'n kliënt te hou.
    let _mid = header_mid("x-example", "value");
  });
}

/// Gaan voort om meer byte na `buf` te skryf; retourneer `false` by einde van invoer.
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

/// Lees 'n versoekkop en retourneer sy lengte.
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

/// Bedien keep-alive-versoeke; die eerste respons word opdoelmatig afgesny.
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

## Kenmerkbeheer

Geen opsionele afhanklikhede is nie standaard geaktiveer nie.

- `json`: aktiveer `sonic-rs` kodeer/ontkodeer, voeg `.json_body()`, `Response::json()` en `DefaultResponse::json()` by.
- `tls`: Aktiveer `hio_tls`, `rustls` en `webpki-roots` en voeg HTTPS, ingeboude Mozilla-woorteken sertifikate, ALPN-onderhandeling, `ClientBuilder::with_tls_cfg` en `with_root_cert` by.

kTLS het nie 'n afsonderlike `hio_req`-kenmerk nie: dit word deur `hio_tls/ktls` in die afhanklikheidsgraaf bepaal. `Client::ktls_conn_cnt()` en `user_tls_size()` rapporteer die aflaai van ledige verbindings.

Aktiveer in `Cargo.toml` se afhanklikhede na versoek, byvoorbeeld JSON en TLS gelyktydig: `features = ["json", "tls"]`.

## Kliënt

`ClientBuilder::new(driver)` neem 'n drywer aan; na opbou word 'n kloonbare `Client` verkry. Klonering verhoog slegs die verwysingsgetellike een keer, en alle handvatsels deel die verbindingspoel, ontleder en TLS-konfigurasie.

Die klok van `Client<D, C = SystemClock>` en `ClientBuilder<D, C = SystemClock>` is 'n generiese parameter; die stelselklok word standaard gebruik.

Gewone konfigurasie:

- `with_timeout(Duration)`: die verstektermyn vir 'n volledige versoek; `.timeout()` kan per versoek oorreg word.
- `with_read_timeout(Duration)`: Die ledigheidstydperk waarna 'n enkele leesoperasie misluk, met `None` as standaard; dit dek TLS-onderhandeling, responskoppe en die stukkende ontvangs van responsliggaamsdata. Dit word outomaties gereset elke keer wanneer data ontvang word, en stil HTTP/2-dooie skakels word outomaties gesluit en verwyder. `.read_timeout()` kan dit per versoek oorskry.
- `with_pool_cfg(PoolCfg)`: per-webwerf en globale vry-verbindingslimite en vry-bestaanstyd.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` of `H2PriorKnowledge`.
- `with_max_redirect(u32)`: verstek 5; as op 0 gestel, word nie aan herstuurings gevolg nie.
- `with_resolver(Resolver)`: Vervang die standaard-DNS-oplosser (wat standaard die stelsel se DNS-konfigurasie deur `load_system_cfg` laai).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: Vervang die klok wat vir ledigheidstydmerke gebruik word en verander die bouer se klokparameter na `C2`; in toetsbepalings word 'n gesimuleerde drywer oorgedra.
- `with_tls_cfg(ClientConfig)`: Gebruik die volledige rustls-konfigurasie wat deur die oproeper gebou is (en vervang die ingeboude woorteken sertifikate); tydens die bouproses word `alpn_protocols` steeds oorskry en word datak sleutelonttrekking aangeskakel.
- `with_root_cert(der)`: Voeg 'n DER-vertrouensanker by die ingeboude Mozilla-woorteken sertifikate (`webpki-roots`).

Die ingeboude Mozilla-woorteken sertifikate (`webpki-roots`) word standaard geaktiveer, sodat algemene HTTPS-webwerwe direk sonder bykomende konfigurasie aangespreek kan word. Indien selfgeteken of private CA's benodig word, kan `.with_root_cert(der)` aangeroep word om 'n vertrouensanker by te voeg, of `.with_tls_cfg(cfg)` om die konfigurasie volledig aan te pas.

```rust
// Gebruik die ingeboude woorteken sertifikate direk om openbare HTTPS-webwerwe toe te gaan; vir private CA's kan .with_root_cert(der) aangeroep word om 'n vertrouensanker by te voeg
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

`Client` bied `get`, `post`, `put`, `delete`, `head`, `patch`, `options` en `request(method, url)`. Die metodes van `RequestBuilder<'a, D, C>` is almal kettingbaar; die URL en velde gebruik `Cow` om die oproeper se invoer te leen:

- `header(name, value)`: Voeg 'n veld by; name word almal na kleinletters omskep. Name en waardes kan as `&str` geleen word, en wanneer daar hoogstens agt velde is, word hulle ingelyns geplaas.
- `body_buf(impl IoBuf)`: kopieer die sigbare vooraf as geheue-liggaam.
- `body_local(LocalBuf)`: oorhandig die geheue-liggaam direk sonder verdere kopie.
- `body_file(file, offset, len)`: gebruik 'n lêer-intervalliggaam as versoekliggaam.
- `timeout(Duration)`: oorreg die versoek se termyn.
- `read_timeout(Duration)`: Oorskry die lees- en ledigheidstydperk vir hierdie versoek.
- `json_body(&T)`: kodeer na 'n JSON-liggaam en stel die inhoudtipe.
- `send()`: stuur deur die verstek-pyp.
- `send_with(mid)`: pak 'n verdere middleware-laag om `Client::execute`.
- `into_request()`: ontleed slegs die URL en retourneer 'n `Request`, gebruik vir aangepasde dienarsamestelling.

`Response` bloot:

- `status()`: `StatusCode`; `as_u16()` en `reason()` kan gelees word, en `is_success()` / `is_bodyless()` kan gebruik word om die kategorie te bepaal.
- `header(name)`: soek die eerste veld volgens naam, hoof-/kleinletter-insensitief.
- `header_li()`: Gee 'n nul-toewysings-iterator terug wat al die velde in lynvolgorde deurloop.
- `chunk_managed()`: retourneer die volgende `LocalBuf`-stuk; `None` by einde.
- `into_buf()`: Versamel die oorblywende responsliggaam in een `LocalBuf`. Die standaardkliënt se respons bevat reeds die volledige responsliggaam; sy `into_buf()` gee die buffer sinchronies terug en omsluit dit nie meer in `Result` nie.
- `json::<T>()`: onkodeer die res van die responslyf as JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: Lees of pas dinamies die ledigheidstydperk vir die ontvangs van daaropvolgende responsliggaamsdata aan.

Die tipes vir die versoekliggaam, metode en statuskode is onderskeidelik `Body`, `Method`, `StatusCode` en `HeaderPair`. `Method` en `StatusCode` kom uit `hio_http_base::vocab` en word saam met die bediener gedeel. Gebruik `custom_method(name)` om aangepaste metodes volgens die token-grammatika van RFC 9110 te valideer; dit gee die metodevariant en die oorspronklike token terug. Die bouer se `method(name)` vervang die metode direk.

## Middleware

Middleware is gebaseer op `AsyncFn`: die diens is enige `AsyncFn(Request) -> Result<Response>`, middleware is `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` kombineer die twee, `Middleware` pak die kombinasie-uitslag verder, en die hele ketting het geen dinamiese verspreiding nie.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware wat konfigurasie moet stoor, implementeer `Mid`: sy `run`-metode neem die interne diens as 'n generiese parameter, sodat hulpsfunksies die spesifieke dienstipe nie benoem hoef nie, en tog volledig monomorfiseer bly.

- `retry_mid(RetryCfg)`: Herprobeer slegs idempotente metodes; die standaard is om twee keer te herprobeer. `RetryCfg` ondersteun `with_max_retry`, `with_delay` en `with_backoff`, en bevat ingeboude bepalings wat `UnexpectedEof`, verbindingsherstel, afgekapte verbindings en tydperke dek. Versoeke met responsliggame wat nie herspeel kan word nie (soos oop lêers) word nie herprobeer nie.
- `timeout_mid(Duration)`: termyn vir 'n enkele poging; oorloop retourneer `ReqError::Timeout`.
- `header_mid(name, value)`: spuit in as die veld ontbreek.
- `bearer_auth_mid(token)`: spuit `authorization: Bearer <token>` in.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` sluit 'n ruwe `AsyncFn`-middleware aan; `Middleware::with_mid` sluit 'n `Mid`-konstruktor aan; die twee kan omganglik ketting word.

## Draad-lokale verstek-kliënt

`install_default_client(client)` installeer 'n spesifieke kliënt op die huidige draad; `clear_default_client()` maak dit skoon. Daarna kan vrye funksies direk aangeroep word sonder om 'n kliënt eksplisiet te hou:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Die vrye funksies sluit `get`, `post`, `put`, `delete`, `head`, `patch`, `options` en `request(method, url)` in. Hulle gee `DefaultRequestBuilder` terug, en ná versending lewer dit `DefaultResponse`. Die standaardgleuf word met `thread_local! { LazyCell<RefCell<Option<...>>> }` bewaar; wanneer dit nie gebruik word nie, word geen geheue toegewys nie.

Hierdie gemakpad moet die spesifieke drywertype wysmaak, dus word 'n plaaslike future per roeping ingebak; die getipeerde `Client` en die hele middleware-pyp bly nul-box. As geen kliënt geïnstalleer is nie, retourneer stuur `ReqError::NoDefaultClient`.

## Verbindingshergebruik en protokolonderhandelings

HTTP/1.1-verbindings word volgens webwerf in `ConnPool` geplaas. Wanneer die responsliggaam volledig uitgelees is en `keep-alive` geldig is, word die huur met `mark_reusable` na die poel terugbesorg. Wanneer die versoekkop `Connection: close` bevat, word die verbinding nie na die poel terugbesorg nie, selfs al verklaar die respons dat die verbinding persistent is; dit word vroeg verwerp. Verbindings wat weens protokolfoute of tydperke misluk, word direk gesluit. 'n 1 Hz-terugwinninghaak op die uitvoerder skoon oud en ledige verbindings op. `Client::idle_conn_cnt()` en `idle_site_cnt()` kan die poel se toestand waarneem; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` en `driver` is die ander waarnemingspunte.

HTTP/2-verbindinge word per webwerf in 'n enkelspoor-toewysing bewaar, en verskeie versoeke op dieselfde verbinding hou elk 'n onafhanklike `H2Stream`. Nadat die verbinding `GOAWAY` ontvang, 'n oordrag misluk of gesluit word, word dit by die volgende soektog verwyder en, indien nodig, nuut geskep. Die toewysing het 'n limiet vir webwerwe; wanneer dié oorskry word, word onbeskikbare verbindings eerste uitgeskakel. Die aantal gelyktydige strome word volgens RFC 9113 §5.1.2 aangeteken: plaaslik gestuurde strome wat reeds `END_STREAM` ontvang het, word steeds as halfgesluit beskou en beset die teenpartij se kwota totdat die responskant ook voltooi is. Tussentydse `1xx`-antwoorde word weggegooi en tel nie vir die gelyktydigheidslimiet nie; `1xx`-antwoorde met `END_STREAM` en meer as agt `1xx`-antwoorde veroorsaak almal 'n herstel weens 'n stroomfout. `te` word slegs deurgegee wanneer die waarde `trailers` is; ander verbindingsverwante velde word nie aanlyn geplaas nie. Laat `DATA`-pakkette op reeds geslote strome word steeds by die verbindingsvenster ingesluit, en hul kwota word, net soos met die normale ontvangspad, in porsies van die helfte van die venster terugbesorg sonder om `WINDOW_UPDATE`-boodskappe raam vir raam te vermeerder.

Protokolkeuse:

- In-the-clear met `H2PriorKnowledge`: breek `TcpStream` direk op en stuur HTTP/2-voorafkennis.
- In-the-clear met ander beleid: gebruik HTTP/1.1.
- TLS: Ná die handskaking word ALPN gelees. Indien `h2` onderhandel word, word die TLS-stroom opgesplits en na HTTP/2 oorgeplaas. Wanneer `H2PriorKnowledge` nie `h2` onderhandel nie, word 'n protokolfout direk terugbesorg; ander strategieë val terug op HTTP/1.1.

As die URL-houer 'n IPv4- of IPv6-letterlik is, word direk verbind sonder DNS-opvrag; ander houers word per RFC 8305 se Happy Eyeballs v2 behandel: AAAA en A-opvragte word parallel gedoen, per familie omganglik gesorteer, elke 250 ms word die volgende verbinding gepog; die eerste sukses wen en die res word gekanselleer. 'n Mislukte of leë familiereeks hou die ander nie op nie.

Herstuurings word verstek tot 5 hoppe gevolg, met ondersteuning vir 301, 302, 303, 307 en 308. 303 en 301/302 se nie-idempotente versoeke word na `GET` omgeskakel en die versoekliggaam word verwerp, saam met die veld wat daardie liggaam beskryf; 307/308 behou die metode en her-speelbare liggaam, en as nie-her-speelbaar word die respons ongewysig teruggegee. Relatiewe `Location` word per RFC 3986 saamgesmelt; `#fragment`-slegs-fragmentverwysings behou die huidige pad en soekreeks; kruis-bron-opspronge verwyder `authorization`, `cookie`, `proxy-authorization` en ou `host`-velder. As die hoppe op is, retourneer `ReqError::TooManyRedirect`; as `with_max_redirect` op 0 gestel word, word nie gevolg nie en die `3xx`-respons word direk teruggegee.

## Lêerindeling

- `src/client/`: kliënt, bouer, versoeke en antwoorde, verstekkliënt en protokolverdeling. Verdeel volgens verantwoordelikheid in `mod.rs` (kliëntkern en protokolverdeling), `builder.rs` (kliëntbeleid en TLS-konfigurasie), `h2_pool.rs` (multiplexing-verbindingstabel en leë-tyd-opruiming), `request.rs` (versoekmodel en bouer), `response.rs` (antwoordkoppe en gestroomde antwoordliggaam), `conn.rs` (oordrag en verbindingshuur), `redirect.rs` (herplasing van herleidings), `default.rs` (draadlokale verstekkliënt).
- `src/mid.rs`: `AsyncFn`-middleware, `Next`, `pipe`, `Middleware` en herpoging, oorloop, kop-inspuiting.
- `src/auth.rs`: URL-ontleed en 24-byte-inlyn outoriteit.
- `src/pool/`: leë-tyd-verbindingpoel en herwinningshake wat per stasie en totale aantal beheer word, verdeel in `mod.rs` (beleid), `inner.rs` (stasietabel en LRU-heuwel), `lease.rs` (poelhandvat en huureenhede), `reclaim.rs` (herwinningshake).
- `src/h1/`: HTTP/1.1-kopbeskouing, geblokkeerde leeswerk en versoekenkodering, verdeel in `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; die algemene grammatika en leesvenster kom van `hio_http1`, terwyl `scan.rs` slegs die dun omslag behou wat spesifiek vir HTTP/1.1 aangepas is.
- `src/h2/`: HTTP/2-kliëntmultiplexing, tweerigtings-vloei-beheer, stroomtoestandmasjien en verbindingingang, verdeel in `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; raamkodeer- en -ontkodeerwerk en konstantes kom van `hio_h2::frame`.
- `src/error.rs`: verenigde `ReqError`; afhanklikheidsfoute word deurskikkend vervoer.
- `tests/client.rs`: HTTP/1.1, HTTP/2, lêeroplaai, herstuurings, JSON, middleware, verstek-kliënt en TLS-end-na-end-gevalle.
- `tests/read_timeout.rs`: toetsgevalle vir leesleëtyd-oortyd, herstel van stadige strome, afkapting van groot liggame, oorerwing van herleidings en verwydering van Zombie HTTP/2-multiplexing-verbindinge.
- `tests/h1.rs`: toetsgevalle vir HTTP/1.1-boodskapontleding en kopontleding.
- `tests/h2.rs`: HPACK kodeer/ontkodeer, raam-staatmasien, stroombeheer, kansellasie en wakker-regressiegevalle.
- `tests/pool.rs`: toetsgevalle vir verbindingspoelhuur, stasielimiete en herwinning.
- `tests/miri_mem.rs`: kansellasie, halfpak-herpoging, honderd-stroom-kansellasie, herwin-na-nul en duisend-verbinding-digtheidaudit.

## Toetse

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` se gesimuleerde deel word onder Miri se Tree Borrows en streng oorsprongkontroles uitgevoer; die werklike lusbaandeel bou duisend keep-alive-verbindings op Linux en macOS op, druk `ktls_cnt`, `user_tls_size`, `rss_delta_kb` en `kb_per_conn` uit, en kontroleer dat die beskriveraantekenaal terug na die begin is. Op Linux met `ktls` geaktiveer en die kern het `tls`-modul gelaai, moet `ktls_cnt` 1000 wees en `user_tls_size` 0; anders word teruggeval na gebruikersruimte-TLS, per-verbinding beslag minder as 2 KB.

## Prestasie-evaluasie besonderhede

${ ./bench/detail.md }
