# hio_req

Client HTTP local a fils d'hio.

Col·loca la URL juntament amb el pool de connexions, els missatges HTTP/1.1, la multiplexació HTTP/2, HPACK, DNS, TLS i JSON al mateix nivell, però cada component és independent: cada connexió pertany a un sol nucli, l'estat es gestiona amb `Rc`, `RefCell`, `Cell`, i no hi ha ni capdes ni operacions atòmiques en el camí crític.

La capa superior pot utilitzar `get`, `post` i `.await` com en qualsevol client convencional, mentre que la capa inferior encara reutilitza el pool de connexions d'un sol nucli i les connexions multiplexades; els middlewares es componen amb `AsyncFn` de Rust 2024, i tota la cadena s'monomorphitza en fase de compilació, sense produir `Box<dyn ...>`.

## Avaluació del rendiment

${ ./bench.md }

## Característiques principals

- Sense capdes a un sol nucli: el pool de connexions, la taula de fluxos i les finestres de flux es modelen segons la propietat del thread, sense compartir entre nuclis.
- Reutilització de connexions: les connexions lliures d'HTTP/1.1 es recuperen per lloc web, i les respostes `keep-alive` s'esvanen automàticament i tornen al pool; les connexions HTTP/2 es mantenen per lloc web i es reutilitzen.
- Negociació automàtica de protocol: TLS ofereix `h2` i `http/1.1` segons `AlpnPolicy`, i després de l'acoblament es tria la connexió multiplexada o de missatges segons `alpn_protocol`; en text clar es pot utilitzar directament el coneixement previ d'HTTP/2.
- Càrrega sense còpia: `.body_file(file, offset, len)` utilitza `send_file` en connexions de text clar o descarregades pel nucli; en TLS d'usuari recula automàticament a l'escriptura/lectura xifrada, sense mai evadir la protecció de registres.
- Recepció sense còpia: `chunk_managed` d'HTTP/2 retorna directament blocs de marc encapsulats; HTTP/1.1 còpia una còpia de la finestra de lectura de la connexió i la retorna immediatament a la finestra.
- Middlewares monomorphitzats: `AsyncFn`, `Next`, `pipe` i `Middleware` componen una canalització sense encapsulat, i els reintents, els temporitzadors i les capces d'autenticació es inlinen en fase de compilació.
- Protecció estricta de missatges: els riscos de trasllat de sol·licituds com `Content-Length` conflictiu, `Transfer-Encoding` i `Content-Length` coexistint, obs-fold, etc., s'rebutgen.
- JSON opcional: `sonic-rs` només s'introdueix quan es habilita la característica `json`; la compilació per defecte no té dependències de JSON.
- Negociació de contingut predeterminada i descompressió en flux: quan el cridant no declara explícitament `accept-encoding` i no utilitza `Range`/`HEAD`, s'envia automàticament `zstd, br, gzip`; el cos de la resposta es descodifica incrementalment dins de `chunk_managed`, `into_buf` i `json`; `auto_decompress(false)` conserva els bytes de compressió originals, i un error de descompressió contamina la connexió sense retornar-la al pool. La funcionalitat `compress` està activada per defecte.

## Ús i interfícies

L'exemple següent correspon a `examples/req_basic.rs` i s'inicia un servidor keep-alive en un backend de simulació determinista, demostrant per ordre el middleware de reintents, el middleware de capces d'autenticació, `get`/`post` locals al thread i `into_buf`.

```rust
//! Demostració d'HTTP/1.1 executada en un backend de simulació determinista.
//!
//! El programa inicia primer un servidor keep-alive dins del procés, truncant deliberadament la primera resposta per donar feina al middleware de reintents,
//! després envia sol·licituds a través d'un client tipat i funcions de comoditat locals al thread, respectivament.
//! Tot el procés no toca cap socket real, per la qual cosa pot executar-se completament en qualsevol plataforma de manera immediata.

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

/// Número màxim de bytes llegits en una única lectura pel servidor de demostració.
const READ_CHUNK: usize = 4096;

/// Cos de resposta retornat pel servidor després que la connexió s'estableixi correctament.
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

    // La primera sol·licitud es troba amb una resposta truncada; el middleware de reintents obre una connexió nova i reeix.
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

    // El middleware de capces injecta un camp en les sol·licituds normals.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // La ruta de comoditat utilitza el client per defecte local al thread.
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

    // El constructor del middleware és només un valor normal; aquesta línia demostra que es pot construir un valor auxiliar de capces sense posseir un client.
    let _mid = header_mid("x-example", "value");
  });
}

/// Llegeix contínuament més bytes i els escriu en `buf`; retorna `false` quan arriba al final de l'entrada.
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

/// Llegeix una capçalera de sol·licitud i retorna la seva longitud.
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

/// Servi de sol·licitud keep-alive; la primera resposta és truncada deliberadament.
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

## Control de funcionalitats

Per defecte no s'habilita cap dependència opcional.

- `json`: habilita l'encodat/decodat de `sonic-rs`, afegeix `.json_body()`, `Response::json()` i `DefaultResponse::json()`.
- `tls`: activa `hio_tls`, `rustls` i `webpki-roots`, i afegeix HTTPS, certificats arrel integrats de Mozilla, negociació ALPN, `ClientBuilder::with_tls_cfg` i `with_root_cert`.

kTLS no té una funcionalitat `hio_req` independent: la determina `hio_tls/ktls` dins del gra de dependències. `Client::ktls_conn_cnt()` i `user_tls_size()` informen sobre la descàrrega de connexions inactives.

Activar-ho a demanda en les dependències de `Cargo.toml`, per exemple habilitar JSON i TLS simultàniament: `features = ["json", "tls"]`.

## Client

`ClientBuilder::new(driver)` rep un controlador i, després de construir, obté un `Client` clonable. La clonació només incrementa el recompte de referències una vegada, i tots els manxes comparteixen el pool de connexions, l'analitzador i la configuració TLS.

El rellotge de `Client<D, C = SystemClock>` i `ClientBuilder<D, C = SystemClock>` és un paràmetre genèric i, per defecte, utilitza el rellotge del sistema.

Configuracions comunes:

- `with_timeout(Duration)`: termini per defecte per a la sol·licitud completa; `.timeout()` pot sobreescriure-ho per sol·licitud.
- `with_read_timeout(Duration)`: temps màxim d'inactivitat per a una única lectura, per defecte `None`; cobreix el protocol TLS, els caps de resposta i la recepció de blocs del cos de la resposta. Es reinicia automàticament cada vegada que es rep dada; les connexions mortes i silencioses d'HTTP/2 es tanquen i s'eliminen automàticament. `.read_timeout()` pot substituir-lo per a cada sol·licitud.
- `with_pool_cfg(PoolCfg)`: límit i temps de vida en lliure per lloc web i global per a les connexions lliures.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` o `H2PriorKnowledge`.
- `with_max_redirect(u32)`: 5 per defecte; si es estableix en 0, no segueix les redireccions.
- `with_resolver(Resolver)`: substitueix el resoltor DNS per defecte (que per defecte carrega la configuració DNS del sistema mitjançant `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: substitueix el rellotge utilitzat per als horaris d'inactivitat i canvia el paràmetre de rellotge del constructor a `C2`; en proves determinades, s'hi passa un controlador simulat.
- `with_tls_cfg(ClientConfig)`: utilitza una configuració rustls completa construïda pel cridant (substituint els certificats arrel integrats); durant la construcció, encara es substitueixen `alpn_protocols` i s'activa l'extracció de claus de trànsit.
- `with_root_cert(der)`: afegeix una arrel de confiança DER als certificats arrel integrats de Mozilla (`webpki-roots`).

Per defecte, estan activats els certificats arrel integrats de Mozilla (`webpki-roots`), de manera que es poden consultar directament llocs HTTPS habituals sense cap configuració addicional. Si cal utilitzar certificats autoassinats o d'una autoritat de certificació privada, es pot cridar `.with_root_cert(der)` per afegir-hi una arrel de confiança, o bé `.with_tls_cfg(cfg)` per personalitzar completament la configuració.

```rust
// Accedir a HTTPS públic utilitzant directament els certificats arrel integrats; per a autoritats de certificació privades, es pot cridar .with_root_cert(der) per afegir-hi una arrel de confiança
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

`Client` ofereix `get`, `post`, `put`, `delete`, `head`, `patch`, `options` i `request(method, url)`. Els mètodes de `RequestBuilder<'a, D, C>` són encadenables, i tant l'URL com els camps prenen emprestat l'entrada del cridant mitjançant `Cow`:

- `header(name, value)`: afegeix un camp; el nom es converteix uniformement a minúscules. Tant el nom com el valor poden ser `&str` i, si no hi ha més de vuit camps, s'emmagatzemen de manera inline.
- `body_buf(impl IoBuf)`: còpia el prefix visible com a cos en memòria.
- `body_local(LocalBuf)`: transfereix directament el cos en memòria, sense còpiar-lo més.
- `body_file(file, offset, len)`: utilitza un interval de fitxer com a cos de sol·licitud.
- `timeout(Duration)`: sobreescriu el termini d'aquesta sol·licitud.
- `read_timeout(Duration)`: substitueix el temps màxim d'inactivitat de lectura per a aquesta sol·licitud.
- `json_body(&T)`: serilitza com a cos JSON i estableix el tipus de contingut.
- `send()`: envia a través de la canalització per defecte.
- `send_with(mid)`: encapsula una capa de middleware addicional sobre `Client::execute`.
- `into_request()`: només analitza la URL i retorna `Request`, per facilitar la composició de serveis personalitzats.

`Response` exposa:

- `status()`: un `StatusCode` del qual es poden obtenir `as_u16()` i `reason()`, i determinar-ne la categoria mitjançant `is_success()` / `is_bodyless()`.
- `header(name)`: cerca el primer camp pel nom, sense tenir en compte la cas.
- `header_li()`: retorna un iterador sense allocació que recorre tots els camps en ordre de línia.
- `chunk_managed()`: retorna el següent fragment `LocalBuf`; retorna `None` en finalitzar.
- `into_buf()`: aglutina el cos de la resposta restant en un `LocalBuf`. Per defecte, la resposta del client ja conté el cos complet; el seu `into_buf()` retorna el búfer de manera síncrona, sense envoltar-lo en un `Result`.
- `json::<T>()`: decodifica el cos de resposta restant com a JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: llegeix o ajusta dinàmicament el temps màxim d'inactivitat per a la recepció posterior del cos de la resposta.

Els tipus del cos de la sol·licitud, del mètode, del codi d'estat i dels parells de caps són, respectivament, `Body`, `Method`, `StatusCode` i `HeaderPair`. `Method` i `StatusCode` provenen de `hio_http_base::vocab` i són compartits amb el servidor. Els mètodes extesos es creen amb `custom_method(name)`, que els valida segons la sintaxi de token de l'RFC 9110 i retorna una variant del mètode i el token original; `method(name)` del constructor substitueix directament el mètode.

## Middlewares

Els middlewares es basen en `AsyncFn`: un servei és qualsevol `AsyncFn(Request) -> Result<Response>`, un middleware és `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` combina ambdós, `Middleware` continua encapsulant el resultat combinat, i tota la cadena no té distribució dinàmica.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Els middlewares que necessiten emmagatzemar configuració es implementen amb `Mid`: el seu mètode `run` pren el servei intern com a paràmetre genèric, de manera que les funcions auxiliars no necessiten nomenar el tipus de servei concret i encara s'monomorphitzen completament.

- `retry_mid(RetryCfg)`: només torna a provar els mètodes idempotents; per defecte, ho fa dues vegades. `RetryCfg` admet `with_max_retry`, `with_delay` i `with_backoff`, i inclou criteris integrats per detectar `UnexpectedEof`, reinicis de connexió, connexions tancades i temps d'espera superats. Les sol·licituds amb un cos de resposta no reproductible (com ara fitxers oberts) no es tornen a provar.
- `timeout_mid(Duration)`: termini per a un únic intent; en excedir-se retorna `ReqError::Timeout`.
- `header_mid(name, value)`: injecta quan falta aquest camp.
- `bearer_auth_mid(token)`: injecta `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` encadena un middleware `AsyncFn` sencer, `Middleware::with_mid` encadena un constructor de `Mid`, i ambdós es poden combinar per alternança encadenats.

## Client per defecte local al thread

`install_default_client(client)` instal·la un client concret al thread actual, `clear_default_client()` l'esborra. Després es poden cridar directament les funcions lliures, sense necessitat de posseir un client explícitament:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Les funcions lliures inclouen `get`, `post`, `put`, `delete`, `head`, `patch`, `options` i `request(method, url)`. Devolen un `DefaultRequestBuilder` i, després d'enviar-lo, proporcionen un `DefaultResponse`. La ranura per defecte s'emmagatza mitjançant `thread_local! { LazyCell<RefCell<Option<...>>> }` i no fa cap allocació quan no s'utilitza.

Aquesta ruta de comoditat necessita esborrar el tipus concret del controlador, de manera que cada crid incapsula un future local; el `Client` tipat i tota la canalització de middlewares mantenen encapsulat zero. Si no s'ha instal·lat cap client, l'enviament retorna `ReqError::NoDefaultClient`.

## Reutilització de connexions i negociació de protocol

Les connexions HTTP/1.1 s'emmagatzemen al `ConnPool` per lloc. Quan el cos de la resposta s'ha llegit completament i `keep-alive` és vàlid, el lloguer es retorna al grup mitjançant `mark_reusable`. Si el cap de la sol·licitud inclou `Connection: close`, la connexió no es retorna al grup encara que la resposta indiqui que és persistent; es descarta anticipadament. Les connexions que fallen per error de protocol o temps d'espera es tanquen directament. Un temporitzador de neteja d'1 Hz a l'executor elimina les connexions inactives caducades. `Client::idle_conn_cnt()` i `idle_site_cnt()` permeten observar l'estat del grup; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` i `driver` són altres punts d'observació.

Les connexions HTTP/2 es guarden per lloc web en un mapatge d'un únic nucli, i les múltiples sol·licituds sobre la mateixa connexió mantenen cadascuna el seu propi `H2Stream` independent. Quan la connexió rep un `GOAWAY`, falla en la transmissió o es tanca, la recerca següent la elimina i en crea una de nova si cal; el mapatge té un límit màxim de llocs web i, quan se supera, elimina primer les connexions indisponibles. El nombre de fluxos simultanis es compta d'acord amb l'RFC 9113 §5.1.2: els fluxos locals que ja han enviat `END_STREAM` continuen considerats `half-closed` i ocupen una plaça a l'altra banda fins que el costat de la resposta també finalitza. Les respostes intermèdies `1xx` es descarten i no es tenen en compte en el límit de simultaneïtat; tant els `1xx` amb `END_STREAM` com els que superen els 8 es tracten com errors de flux i restableixen la connexió; `te` només es reenvia quan el seu valor és `trailers`, i la resta dels camps relacionats amb la connexió no es transmeten. Els `DATA` retardats sobre un flux ja tancat continuen comptant dins de la finestra de la connexió; la seva quota es retorna en lots segons la meitat de la finestra, igual que en el recorregut normal de recepció, sense amplificar `WINDOW_UPDATE` fotograma a fotograma.

En triar el protocol:

- Text clar amb `H2PriorKnowledge`: es divideix directament `TcpStream` i s'envia el coneixement previ d'HTTP/2.
- Text clar amb altres polítiques: s'utilitza HTTP/1.1.
- TLS: després del protocol d'encesa, es llegeix ALPN; si es negocia `h2`, el flux TLS es divideix i entra en HTTP/2; si `H2PriorKnowledge` no negocia `h2`, es retorna directament un error de protocol; les altres polítiques reboten a HTTP/1.1.

Quan l'amfitrió de la URL és un literal IPv4 o IPv6, es connecta directament sense iniciar cap consulta DNS; els altres amfitrions es tracten segons Happy Eyeballs v2 de RFC 8305: es fan consultes AAAA i A en paral·lel, es classifiquen entrellaçant per família, es inicia la propera connexió cada 250 mil·lisegons, i el primer que reeixix guanya i cancel·la els altres intents. Si una consulta d'una família falla o és buida, no reté l'altra família.

Les redireccions tenen un màxim de 5 salts per defecte i admeten 301, 302, 303, 307 i 308. Les sol·licituds no idempotents de 303 i 301/302 es converteixen en `GET` i es desbojen el cos de sol·licitud, eliminant simultàniament els camps que descriuen aquest cos; 307/308 preserven el mètode i el cos de sol·licitud replayable, i si no es pot replayar retorna la resposta tal qual. `Location` relatius es fusionen segons RFC 3986, les referències només a fragment com `#fragment` preserven la ruta i la cadena de consulta actuals, i els salts entre orígens eliminan els camps `authorization`, `cookie`, `proxy-authorization` i l'antic `host`. Si s'exhaureixen els salts, retorna `ReqError::TooManyRedirect`; si `with_max_redirect` es estableix en 0, no es segueix i retorna directament la resposta `3xx`.

## Distribució dels fitxers

- `src/client/`: client, constructors, sol·licituds i respostes, client per defecte i distribució de protocols. Es divideix per responsabilitats en `mod.rs` (nucli del client i distribució de protocols), `builder.rs` (polítiques del client i configuració TLS), `h2_pool.rs` (taula de connexions multiplex i neteja d'elements inactius), `request.rs` (model de sol·licitud i constructor), `response.rs` (encapçalaments de resposta i cos de resposta per flux), `conn.rs` (transmissió i lloguer de connexions), `redirect.rs` (repetició de redireccions) i `default.rs` (client per defecte local al fil).
- `src/mid.rs`: middlewares `AsyncFn`, `Next`, `pipe`, `Middleware`, i reintents, temporitzadors, injecció de capces.
- `src/auth.rs`: anàlisi de URL i autoritat en línia de 24 bytes.
- `src/pool/`: grup de connexions inactives i gànxos de recuperació controlats per lloc web i per nombre total, dividits en `mod.rs` (polítiques), `inner.rs` (taula per llocs web i pila LRU), `lease.rs` (descriptors del grup i lloguers) i `reclaim.rs` (gànxos de recuperació).
- `src/h1/`: vista dels encapçalaments HTTP/1.1, lectura per fragments i codificació de sol·licituds, dividits en `scan.rs`, `head.rs`, `conn.rs` i `encode.rs`; la gramàtica genèrica i la finestra de lectura provenen de `hio_http1`, i `scan.rs` només conserva una capa fina especialitzada per a HTTP/1.1.
- `src/h2/`: multiplexació del client HTTP/2, control de flux bidireccional, màquina d'estats dels fluxos i punt d'entrada a la connexió, dividits en `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs` i `stream.rs`; la codificació i descodificació de trames i les constants provenen de `hio_h2::frame`.
- `src/error.rs`: `ReqError` unificat, i reenviament transparent d'errors de dependència.
- `tests/client.rs`: casos d'ús d'extrem a extrem d'HTTP/1.1, HTTP/2, càrrega de fitxers, redireccions, JSON, middlewares, client per defecte i TLS.
- `tests/read_timeout.rs`: casos de prova del temps d'espera d'inactivitat en lectura, restabliment de fluxos lents, truncament de cossos grans, herència de redireccions i eliminació de connexions zombis de la multiplexació HTTP/2.
- `tests/h1.rs`: casos de prova d'escaneig de paquets i anàlisi d'encapçalaments HTTP/1.1.
- `tests/h2.rs`: encodat/decodat HPACK, màquina d'estat de marcs, control de flux, cancel·lació i casos de regresió d'activació.
- `tests/pool.rs`: casos de prova del lloguer del grup de connexions, el límit de llocs web i la recuperació.
- `tests/miri_mem.rs`: cancel·lació, reintent de paquets parcials, cancel·lació de cent fluxos, normalització a zero de la recollida i auditoria de densitat de mil connexions.

## Proves

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

La part de simulació de `tests/miri_mem.rs` es executa sota Tree Borrows de Miri i comprovacions d'origen estrictes; la part real en loopback crea mil connexions keep-alive en Linux i macOS, imprimeix `ktls_cnt`, `user_tls_size`, `rss_delta_kb` i `kb_per_conn`, i valida que el número de descriptors torna al punt de partida. Quan en Linux s'habilita `ktls` i el nucli ha carregat el mòdul `tls`, `ktls_cnt` ha de ser 1000 i `user_tls_size` ha de ser 0; sinó, recula a TLS d'usuari, ocupant menys de 2 KB per connexió.

## Detalls de l'avaluació de rendiment

${ ./bench/detail.md }
