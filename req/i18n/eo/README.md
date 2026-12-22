# hio_req

La fad-loka HTTP-kliento de hio.

Ĝi metas URL-n, konektopuljon, HTTP/1.1-mesaĝojn, HTTP/2-multiplexadon, HPACK, DNS, TLS kaj JSON en la saman nivelon, sed ĉiu parto estas memstara: ĉiu konekto apartenas al nur unu kerno, stato estas administrata per `Rc`, `RefCell`, `Cell`, kaj sur la varma vojo ne estas nek blokoj nek atomaj operacioj.

La supra nivelo povas skribi `get`, `post` kaj `.await` kiel ĉe kutimaj klientoj; sube plu reuzas unukernan konektopuljon kaj multiplexadajn konektojn; meziprocesoj kombiniĝas per `AsyncFn` de Rust 2024, la tuta ĉeno monomorfiiĝas en kompil-epoko, ne produktante `Box<dyn ...>`.

## Rendimentaj testoj

${ ./bench.md }

## Kernaj trajtoj

- Unukerna senbloka: konektopuljo, flu-tabelo kaj trafika fenestro ĉiuj estas modeligitaj laŭ fadila propraĵo, ne dividataj trans kernoj.
- Konekto-reuzo: HTTP/1.1 liberaj konektoj estas rekupritaj laŭ stacio; post kiam `keep-alive`-respondo estas malplenigita, ĝi aŭtomate revenas al la puljo; HTTP/2 konektoj daŭre loĝas laŭ stacio kaj estas reuzitaj.
- Aŭtomata protokola interkonsento: TLS laŭ `AlpnPolicy` ofertas `h2` kaj `http/1.1`; post mansakoj, laŭ `alpn_protocol` oni elektas multiplexadon aŭ mesaĝan konekton; klara tekstuo povas rekte uzi HTTP/2-an antaŭscion.
- Nul-kopiea alsendo: `.body_file(file, offset, len)` uzas `send_file` sur klaraj aŭ nukle-elŝutitaj konektoj; sur uzanta TLS, ĝi aŭtomate reiras al ĉifrita lego- kaj skribo-vojo, neniam preterpasante la registro-protektadon.
- Nul-kopiea ricevo: HTTP/2 `chunk_managed` rekte rendimento puljanan kadran blokon; HTTP/1.1 kopias unu ekzempleron el la konekta legfenestro kaj tuj revenigas la fenestron.
- Monomorfismaj meziprocesoj: `AsyncFn`, `Next`, `pipe` kaj `Middleware` formas nul-ksigan tubon; ripeto, tempo-transiro kaj aŭtentikigaj ŝovoj ĉiuj estas enliniigitaj en kompil-epoko.
- Rigoraj mesaĝaj protektoj: konfliktaj `Content-Length`, konkure ekzistantaj `Transfer-Encoding` kaj `Content-Length`, obs-fold kaj aliaj peto-ŝmugadaj riskoj estas rifitaj.
- Elektata JSON: `sonic-rs` estas enkondukata nur kiam la `json` trajto estas aktivigita; la implicita konstruado ne havas JSON-dependecon.
- Defaŭlta enhava interkonsento kaj fluiga malkomprimado: kiam la alvokanto ne eksplicite deklaras `accept-encoding` kaj ne uzas `Range`/`HEAD`, aŭtomate estas sendata `zstd, br, gzip`; la responda korpo estas pliaĝe malkodata en `chunk_managed`, `into_buf` kaj `json`; `auto_decompress(false)` konservas la originalajn komprimajn bajtojn, kaj malkomprim-malsukceso venenas la konekton sen redoni ĝin al la poŝo. La trajto `compress` estas defaŭlte ŝaltita.

## Uzo kaj interfaĉo

La jena ekzemplo korespondas al `examples/req_basic.rs`; ĝi komencas keep-alive servilon sur determinisma simulacia malantaŭo kaj sekvence demonstras ripeto-meziproceson, aŭtentikiga-ŝovo-meziproceson, fadil-lokalan `get`/`post` kaj `into_buf`.

```rust
//! HTTP/1.1-demonstrado rulumanta sur determinisma simulacia malantaŭo.
//!
//! La programo unue en-proceso komencas keep-alive servilon, intence trankeas la unuan respondon por doni taskon al la ripeto-meziproceso,
//! poste sendas petojn tra la tipeigita kliento kaj la fadil-lokaj konvena funkcioj respektive.
//! Tra la tuta procezo ne tuŝas verajn ŝprucilojn, do ĝi tuj rulumas sur iu ajn platformo.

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

/// Maksimumaj bajtoj por unufoja legado de la demonstrada servilo.
const READ_CHUNK: usize = 4096;

/// Korpa respondo kiu la servilo revenas post sukcesa konekto.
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

    // La unua peto renkontas trankeitan respondon; la ripeto-meziproceso malfermas alian konekton kaj sukcesas.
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

    // La ŝova meziproceso enmetas unu kampaĵon en normalan peton.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // La konvena vojo uzas fadil-lokalan implicitan klienton.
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

    // La meziprocesa konstrufunkcio estas nur normala valoro; ĉi-tiu linio nur montras ke eblas konstrui ŝovan helpvaloron sen teni klienton.
    let _mid = header_mid("x-example", "value");
  });
}

/// Daŭrigas legi pliajn bajtojn en `buf`, revenas `false` kiam la enigo finiĝas.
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

/// Legas unu pet-ŝovon kaj revenas ĝian longon.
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

/// Servas keep-alive petojn; la unua respondo estas intence trankeita.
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

## Trajtoŝaltiloj

Implicitaj neniu elektata dependeco estas aktivigita.

- `json`: aktivigas `sonic-rs`-kodadon kaj -dekodadon, aldonante `.json_body()`, `Response::json()` kaj `DefaultResponse::json()`.
- `tls`: aktivigas `hio_tls`, `rustls` kaj `webpki-roots`, aldonante HTTPS, enkonstruitajn radikajn atestojn de Mozilla, ALPN-negocion, `ClientBuilder::with_tls_cfg` kaj `with_root_cert`.

kTLS ne havas apartan `hio_req`-trajton: ĝi estas determinata de `hio_tls/ktls` en la dependaĵa grafeo. `Client::ktls_conn_cnt()` kaj `user_tls_size()` raportas la elŝarĝan staton de senaktivaj konektoj.

En la dependeoj de `Cargo.toml`, aktivigu laŭ bezono, ekzemple samtempe JSON kaj TLS: `features = ["json", "tls"]`.

## Kliento

`ClientBuilder::new(driver)` ricevas driveron; post konstruado oni ricevas kloneblan `Client`. Klado aldonas nur unu referent-nombro, ĉiuj poŝtoj dividas konektopuljon, analiziston kaj TLS-agordon.

La horloĝo de `Client<D, C = SystemClock>` kaj `ClientBuilder<D, C = SystemClock>` estas ĝenerala parametro; defaŭlte oni uzas la sisteman horloĝon.

Kutimaj agordoj:

- `with_timeout(Duration)`: implicita tempo-limigo por la tuta peto; `.timeout()` povas ĝin superi laŭ peto.
- `with_read_timeout(Duration)`: senaktiva tempolimo por unuopa legado, defaŭlte `None`; kovras TLS-manospektadon, respondĉapitrojn kaj respondkorpo-ĉupecojn; ĉiu ricevita datumo aŭte resetas ĝin, HTTP/2-mutaj mortaj konektoj estas aŭte fermitaj kaj forigitaj; `.read_timeout()` povas anstataŭigi ĝin per peto.
- `with_pool_cfg(PoolCfg)`: maksimumo de liberaj konektoj per stacio kaj globala, kiel ankaŭ libera daŭro.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` aŭ `H2PriorKnowledge`.
- `with_max_redirect(u32)`: implicita 5; se metita al 0, ne sekvas direktojn.
- `with_resolver(Resolver)`: anstataŭas la defaŭltan DNS-solvilon (defaŭlte la sisteman DNS-agordon ŝargas per `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: anstataŭas la horloĝon uzatan por senaktivaj tempomarkoj kaj ŝanĝas la horloĝ-parametron de la konstruilo al `C2`; en determinismaj testoj enmetu simulacian ŝoforon.
- `with_tls_cfg(ClientConfig)`: uzas la plenan rustls-agordon konstruitan de la vokanto (anstataŭante la enkonstruitajn radikajn atestilojn); dum konstruo `alpn_protocols` ankoraŭ estas kovrita kaj la trafik-ŝlosilo-ekstrado ebligata.
- `with_root_cert(der)`: aldonas DER-trustan ankrilon super la enkonstruitaj Mozilla-radicaj atestiloj (`webpki-roots`).

La enkonstruitaj Mozilla-radicaj atestiloj (`webpki-roots`) estas defaŭlte ebligitaj; petoj al kutimaj HTTPS-stacioj bezonas neniom pliajn agordojn. Por memsignitaj aŭ privataj CA, voku `.with_root_cert(der)` por aldoni trusan ankrilon, aŭ uzu `.with_tls_cfg(cfg)` por tute propriaga agordo.

```rust
// Rektu al publika HTTPS per la enkonstruitaj radicaj atestiloj; por privata CA voku .with_root_cert(der) por aldoni trusan ankrilon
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

`Client` ofertas `get`, `post`, `put`, `delete`, `head`, `patch`, `options` kaj `request(method, url)`. La metodoj de `RequestBuilder<'a, D, C>` estas ĉajnaj; URL kaj kampoj uzas `Cow` por prunti la enligojn de la vokanto:

- `header(name, value)`: aldonas kampo; la nomo estas unue malgrandigita; nomo kaj valoro povas esti pruntataj kiel `&str`, kaj kampoj ne super 8 estas enlinaj.
- `body_buf(impl IoBuf)`: kopias la videblan antaŭsufikson kiel memori-korpon.
- `body_local(LocalBuf)`: transdonas memori-korpon rekte, sen plu kopii.
- `body_file(file, offset, len)`: uzas dosieran sekcian kiel petan korpon.
- `timeout(Duration)`: superas la limigon por ĉi tiu peto.
- `read_timeout(Duration)`: kovras la senaktivan leg-tempolimon por ĉi tiu peto.
- `json_body(&T)`: serialigas al JSON-korpo kaj metas la enhav-tipon.
- `send()`: sendas tra la implicita tubo.
- `send_with(mid)`: aldonas plian meziprocesan ŝronon ĉirkaŭ `Client::execute`.
- `into_request()`: nur analizis la URL-on kaj revenas `Request`, facile por propraj servaj kombinoj.

`Response` ekspozas:

- `status()`: `StatusCode`, legebla per `as_u16()` kaj `reason()`, kaj kategorie decidinda per `is_success()` / `is_bodyless()`.
- `header(name)`: serĉas la unuan kampaĵon laŭ nomo, grandec-malgrava.
- `header_li()`: revenigas senaldonigan iterilon, kiu travivas ĉiujn kampojn en linia ordo.
- `chunk_managed()`: revenas la sekvantan `LocalBuf`-pecon; je fino revenas `None`.
- `into_buf()`: kolektas la restan respondkorpon en unu `LocalBuf`. La defaŭta klienta respondo jam tenas la plenan respondkorpon; ĝia `into_buf()` sinkrone revenigas la buferon, ne plu enpaŝitan en `Result`.
- `json::<T>()`: dekodas la restan respondan korpon kiel JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: legas aŭ dinamike ajustas la senaktivan leg-tempolimon por sekva respondkorporecevo.

La tipoj por petkorpo, metodo kaj estadokodo estas respektive `Body`, `Method`, `StatusCode` kaj `HeaderPair`; `Method` kaj `StatusCode` venas de `hio_http_base::vocab` kaj komuniĝas kun la servila flanko. Etendmetodoj uzas `custom_method(name)` por validi laŭ la token-sintakso de RFC 9110, revenigante metovan varianton kaj la originalan tokenon; la konstruila `method(name)` rekte anstataŭas la metodon.

## Meziprocesoj

Meziprocesoj bazas sur `AsyncFn`: servo estas iu ajn `AsyncFn(Request) -> Result<Response>`, meziproceso estas `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` kombinas la du, `Middleware` plu envolvas la kombinitan rezulton; la tuta ĉeno ne havas dinamikan dissendon.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Meziprocesoj kiuj bezas konservi agordon estas faritaj per `Mid`: ĝia `run` metodo metas la internan servon kiel ĝeneralan parametron, do helpaj funkcioj ne devas nomi specifan servan tipon, restante tute monomorfismaj.

- `retry_mid(RetryCfg)`: nur riprovas idempotentajn metodojn; defaŭte duobla riprovo. `RetryCfg` subtenas `with_max_retry`, `with_delay` kaj `with_backoff`; la enkonstruita decido kovras `UnexpectedEof`, konektan reenigon, tubrompon kaj tempolimon. Petoj kun ne-ripovenda respondkorpo (kiel malfermita dosiero) ne estas reprovi.
- `timeout_mid(Duration)`: tempo-limigo por ununura provo; je tempo-transiro revenas `ReqError::Timeout`.
- `header_mid(name, value)`: enmetas kampaĵon kiam ĝi mankas.
- `bearer_auth_mid(token)`: enmetas `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` alprenas praman `AsyncFn`-meziproceson, `Middleware::with_mid` alprenas `Mid`-konstrufunkcion; la du povas alterni ĉenan kombinaĵon.

## Fadil-lokala implicita kliento

`install_default_client(client)` instalas konkretan klienton al la nuna fadilo; `clear_default_client()` forigas ĝin. Poste oni povas rekte voki liberajn funkciojn sen eksplicite teni klienton:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Liberaj funkcioj inkludas `get`, `post`, `put`, `delete`, `head`, `patch`, `options` kaj `request(method, url)`, revenigante `DefaultRequestBuilder`; post sendo oni ricevas `DefaultResponse`. La defaŭta slota uzas `thread_local! { LazyCell<RefCell<Option<...>>> }` por stoki, sen alokado kiam neuzata.

Ĉi tiu konvena vojo bezas forviŝi la konkretan driver-tipon, do ĉiu voko enkasigas lokalan estontan; la tipeigita `Client` kaj la tuta meziprocesa tubo restas sen-ksaj. Se kliento ne estas instalita, sendado revenas `ReqError::NoDefaultClient`.

## Konekto-reuzo kaj protokola interkonsento

HTTP/1.1-konektoj estas metataj en `ConnPool` laŭ stacio. Kiam la respondkorpo estas tute malplenigita kaj `keep-alive` valida, la leaso uzas `mark_reusable` por reveni al la poŝo; se la petchavo portas `Connection: close`, eĉ se la respondo deklaras daŭran konekton, ĝi ne revenas al la poŝo; konektoj frue forigitaj, protokoleraroj aŭ tempolimoj estas rekte fermitaj. La 1 Hz-rekuperada kancro sur la ekzekutanto purigas expirantajn senaktivajn konektojn; `Client::idle_conn_cnt()` kaj `idle_site_cnt()` permesas observi la poŝostaton; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` kaj `driver` estas la aliaj observaj enirejoj.

HTTP/2-konektoj estas konservataj laŭ retejo en unukora mapo; pluraj petoj sur la sama konekto ĉiu posedas sendependan `H2Stream`. Post kiam la konekto ricevas `GOAWAY`, transsenda malsukceso aŭ fermiĝo, la sekva serĉo forigas ĝin kaj kreos novan laŭbezone; la mapo havas limon por la nombro de retejoj, kaj super tiu limo unue forpelataj estas nehaveblaj konektoj. La nombro da samtempaj fluoj estas kalkulata laŭ RFC 9113 §5.1.2 por registritaj fluoj: fluoj, por kiuj la loka flanko jam sendis `END_STREAM`, ankoraŭ estas konsiderataj half-closed kaj okupas kvotojn ĉe la alia flanko ĝis ankaŭ la responda direkcio finas. Interaj `1xx`-respondoj estas forĵetitaj kaj ne kalkuliĝas al la samtempa limo; `1xx` kun `END_STREAM` kaj pli ol 8 `1xx`-respondoj ambaŭ kaŭzas reseton pro fluo-eraro; `te` estas antaŭenigata nur kiam ĝia valoro estas `trailers`, dum ceteraj konektorilataj kampoj ne estas sendataj. Malfruaj `DATA` sur jam fermitaj fluoj ankoraŭ kalkuliĝas al la konekta fenestro; ilia kvoto estas reprenata en amasoj de duona fenestro, same kiel en la normala ricevvojo, sen pligrandigi `WINDOW_UPDATE` po kadro.

Ĉe protokola elektado:

- Klara tekstuo kun `H2PriorKnowledge`: rekte disdividas `TcpStream` kaj sendas HTTP/2 antaŭscion.
- Klara tekstuo kun aliaj strategioj: uzas HTTP/1.1.
- TLS: post la manŝakado, ALPN estas legata; se `h2` estas interkonsentita, la TLS-fluo estas dividita kaj eniras HTTP/2; se `H2PriorKnowledge` ne interkonsentis `h2`, protokola eraro estas rekte retournita, kaj ceteraj strategioj retiriĝas al HTTP/1.1.

Kiam la URL-gasto estas IPv4- aŭ IPv6-literalo, konektas rekte, sen DNS-demando; aliaj gastoj estas traktataj laŭ RFC 8305 Happy Eyeballs v2: paralela demando de AAAA kaj A, intermiksa ordigo laŭ familio, ĉiu 250 ms komencas la sekvan konekton; la unua sukceso venkas kaj nuligas la restajn. Fiasko aŭ malpleneco de demando de unu familio ne malakcelas la alian.

Redirektoj implicite maksimume 5 saltojn, subtenante 301, 302, 303, 307, 308. Por 303 kaj 301/302, ne-idempotentaj petoj estas konvertitaj al `GET` kaj la peta korpo estas forigita, samtempe forigante la kampaĵojn priskribantajn tiun korpon; 307/308 konservas la metodon kaj reprealeblan petan korpon, se ne reprealebla, la respondo estas revente sen ŝanĝo. Relative `Location` estas kunmetata laŭ RFC 3986; `#fragment`-tipaj fragment-ruĝoj konservas la nunan vojon kaj demandan ĉenon; transfontaj saltoj forigas `authorization`, `cookie`, `proxy-authorization` kaj malnovan `host` kampaĵon. Kiam la salto-kvoto estas uzita, revenas `ReqError::TooManyRedirect`; se `with_max_redirect` estas metita al 0, ne sekvas, kaj rekte revenas `3xx` respondon.

## Dosieraranĝo

- `src/client/`: kliento, konstruilo, petoj kaj respondoj, defaŭlta kliento kaj protokola distribuo. Laŭ respondecoj dividita en `mod.rs` (kliento-kerno kaj protokola distribuo), `builder.rs` (klientaj politikoj kaj TLS-agordo), `h2_pool.rs` (pluruzada konektotabelo kaj malplena-purigado), `request.rs` (petmodelo kaj konstruilo), `response.rs` (responde-kampo kaj fluanta respondkorpo), `conn.rs` (transsendo kaj konekta luado), `redirect.rs` (denovigo de redirektoj), `default.rs` (fadeno-loka defaŭlta kliento).
- `src/mid.rs`: `AsyncFn`-meziprocesoj, `Next`, `pipe`, `Middleware` kaj ripeto, tempo-transiro, ŝova enmetado.
- `src/auth.rs`: URL-analizo kaj 24-bajta enlinia aŭtoritato.
- `src/pool/`: konektpileo por malplenaj konektoj kaj rekuperkukoj, kontrolataj laŭ retejo kaj tuta kvanto; dividitaj en `mod.rs` (politikoj), `inner.rs` (reteja tabelo kaj LRU-akumulo), `lease.rs` (pilea prunto kaj luado), `reclaim.rs` (rekuperkukoj).
- `src/h1/`: HTTP/1.1-kampovidaj, fragmentaj legadoj kaj peto-encodado; dividitaj en `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; la ĝenerala gramatiko kaj legadfenestro devenas de `hio_http1`, kaj `scan.rs` konservas nur maldikan enkapsuligon speciale adaptitan al HTTP/1.1.
- `src/h2/`: HTTP/2-klienta pluruzado, duflanka fluokontrolo, fluo-stataŝino kaj konekta enirejo; dividitaj en `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; kadro-encodado kaj -decodado kaj konstantoj devenas de `hio_h2::frame`.
- `src/error.rs`: unuigita `ReqError`, dependaj eraroj estas transparente transferataj.
- `tests/client.rs`: HTTP/1.1, HTTP/2, dosiera alsendo, redirektoj, JSON, meziprocesoj, implicita kliento kaj TLS-kaj-ŝprucilo testoj.
- `tests/read_timeout.rs`: testokazoj pri senaktiva tempo-limo por legado, reseto de malrapidaj fluoj, trunkado de grandaj korpoj, heredo de redirektoj kaj forpelo de zombiaj konektoj en HTTP/2-pluruzado.
- `tests/h1.rs`: testokazoj pri skanado de HTTP/1.1-mesaĝoj kaj analizoj de kampoj.
- `tests/h2.rs`: HPACK-kodado- kaj -dekodado, kadra ŝtatemaj, trafika kontrolo, nuligo kaj vekado regresiaj testoj.
- `tests/pool.rs`: testokazoj pri luado de konektpileo, reteja supra limo kaj rekupero.
- `tests/miri_mem.rs`: nuligo, duonpaketa ripeto, cent-flua nuligo, rekuprado al nulo kaj mil-konekta denseca revizio.

## Testoj

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

La simulacia parto de `tests/miri_mem.rs` rulas sub Miri Tree Borrows kaj rigoraj fontaj kontroloj; la vera bukle-tubo parto en Linux kaj macOS establas mil keep-alive konektojn, printas `ktls_cnt`, `user_tls_size`, `rss_delta_kb` kaj `kb_per_conn`, kaj kontrolas ke la priskribilo-kvoto revenas al la komenco. Kiam Linux aktivas `ktls` kaj la nuklo jam elŝutis la `tls`-modulon, `ktls_cnt` devus esti 1000, `user_tls_size` devus esti 0; alie, ĝi reiras al uzanta TLS, kun sub-2 KB por ĉiu konekto.

## Detaloj de rendimentaj taksoj

${ ./bench/detail.md }
