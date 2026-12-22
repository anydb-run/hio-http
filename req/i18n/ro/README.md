# hio_req

Clientul HTTP local pe fir de execuție pentru hio.

Această componentă unește URL-urile cu pool-uri de conexiuni, mesaje HTTP/1.1, multiplexare HTTP/2, HPACK, DNS, TLS și JSON într-un singur nivel, dar fiecare componentă este independentă de celelalte: fiecare conexiune aparține exclusiv unui singur nucleu, starea este gestionată de `Rc`, `RefCell`, `Cell`, iar calele fierbinți nu conțin lock-uri sau operații atomice.

Stratul superior poate scrie `get`, `post` și `.await` ca la un client obișnuit, iar sub strat se continuă reutilizarea pool-urilor de conexiuni pe un singur nucleu și a conexiunilor multiplexate; middleware-urile se compun cu `AsyncFn` din Rust 2024, întreaga lanț fiind monomorfizată la compilare, fără a produce `Box<dyn ...>`.

## Evaluarea performanței

${ ./bench.md }

## Caracteristici principale

- Fără lock-uri pe un singur nucleu: pool-ul de conexiuni, tabela de fluxuri și ferestrele de control al traficului sunt modelate conform proprietății firului de execuție, fără partajare între nuclee.
- Reutilizarea conexiunilor: conexiunile HTTP/1.1 inactive sunt recuperate pe site; după evacuarea completă a unui răspuns cu `keep-alive`, conexiunea revine automat în pool; conexiunile HTTP/2 rezidă permanent pe site și sunt reutilizate.
- Negocierea automată a protocolului: TLS oferă `h2` și `http/1.1` conform `AlpnPolicy`; după handshake se alege multiplexarea sau conexiunea de mesaje în funcție de `alpn_protocol`; pentru conexiuni în clar se poate folosi direct prior knowledge HTTP/2.
- Încărcare cu zero-copy: `.body_file(file, offset, len)` folosește `send_file` pe conexiuni în clar sau offload-ate în kernel; pe TLS în user-space trece automat la citire/scriere criptată, fără a ocoli niciodată protecția la nivel de record.
- Recepție cu zero-copy: `chunk_managed` din HTTP/2 returnează direct cadrele de pe pool; HTTP/1.1 copiază o porțiune din fereastra de citire a conexiunii și o eliberează imediat.
- Middleware monomorfizat: `AsyncFn`, `Next`, `pipe` și `Middleware` formează o pipă fără boxing; retry, timeout și antetele de autentificare sunt inline-ate la compilare.
- Protecție strictă a mesajelor: riscurile de request smuggling, cum ar fi `Content-Length` conflictual, `Transfer-Encoding` și `Content-Length` coexistente, obs-fold, sunt respinse.
- JSON opțional: `sonic-rs` este inclus doar când trăsătura `json` este activată; build-ul implicit nu are dependențe JSON.
- Negocierea implicită a conținutului și decompresia în flux: când solicitantul nu declară explicit `accept-encoding` și nu folosește `Range`/`HEAD`, se trimit automat `zstd, br, gzip`, iar corpul răspunsului este decodat incremental în `chunk_managed`, `into_buf` și `json`; `auto_decompress(false)` păstrează octeții de compresie originali, iar o eroare de decompresie contaminează conexiunea fără a o returna în pool. Funcția `compress` este activată implicit.

## Utilizare și interfețe

Exemplul de mai jos corespunde fișierului `examples/req_basic.rs`; pornește un server keep-alive pe un backend simulat determinist și demonstrează pe rând middleware-ul de retry, middleware-ul de antet de autentificare, `get`/`post` thread-local și `into_buf`.

```rust
//! Demo HTTP/1.1 pe un backend simulat determinist.
//!
//! Programul pornește mai întâi un server keep-alive în proces, taie deliberat primul răspuns ca middleware-ul de retry să aibă de lucru,
//! apoi trimite cereri prin clientul tipat și, respectiv, prin funcțiile convenience thread-local.
//! Nu se atinge nicio socke reală, deci rulează instant pe orice platformă.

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

/// Numărul maxim de octeți citiți o singură dată de serverul demo.
const READ_CHUNK: usize = 4096;

/// Corpul răspunsului întors de server după conectarea normală.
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

    // Prima cerere întâlnește un răspuns tăiat; middleware-ul de retry deschide o conexiune nouă și reușește.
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

    // Middleware-ul de antet injectează un câmp într-o cerere obișnuită.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Calea convenience folosește clientul implicit thread-local.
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

    // Constructorul middleware este doar o valoare simplă; această linie demonstrează că se poate construi o valoare auxiliară de antet fără a deține un client.
    let _mid = header_mid("x-example", "value");
  });
}

/// Continuă citirea a mai mulți octeți în `buf`; la finalul intrării, returnează `false`.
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

/// Citește un antet de cerere și returnează lungimea sa.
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

/// Servizează cererile keep-alive; primul răspuns este tăiat deliberat.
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

## Controlul funcționalităților

Nu se activează nicio dependență opțională implicit.

- `json`: activează codificarea/decodificarea cu `sonic-rs`, adăugând `.json_body()`, `Response::json()` și `DefaultResponse::json()`.
- `tls`: activează `hio_tls`, `rustls` și `webpki-roots`, adăugând HTTPS, certificate rădăcină Mozilla integrate, negociere ALPN, `ClientBuilder::with_tls_cfg` și `with_root_cert`.

kTLS nu are o funcționalitate `hio_req` separată: aceasta este determinată de `hio_tls/ktls` din graful de dependențe. `Client::ktls_conn_cnt()` și `user_tls_size()` raportează starea de descărcare a conexiunilor inactive.

Activați-le în dependențele din `Cargo.toml` după necesitate, de exemplu activarea simultană a JSON și TLS: `features = ["json", "tls"]`.

## Client

`ClientBuilder::new(driver)` primește un driver; după construire rezultă un `Client` clonabil. Clonarea doar incrementează numărul de referințe, iar toate handle-urile împart pool-ul de conexiuni, parserul și configurația TLS.

Ceasul din `Client<D, C = SystemClock>` și `ClientBuilder<D, C = SystemClock>` este un parametru generic, folosind implicit ceasul de sistem.

Configurări frecvente:

- `with_timeout(Duration)`: termenul implicit pentru cererea completă; `.timeout()` poate fi suprascris per cerere.
- `with_read_timeout(Duration)`: timeout de inactivitate pentru o singură operație de citire, implicit `None`; acoperă handshake-ul TLS, antetele de răspuns și primirea în fragmente a corpului de răspuns, resetând automat timeout-ul la fiecare primire de date; conexiunile inactive din HTTP/2 sunt închise și eliminate automat, iar `.read_timeout()` poate fi suprascris la nivel de cerere.
- `with_pool_cfg(PoolCfg)`: limita de conexiuni inactive pe site și global, timpul de viață al conexiunilor inactive.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` sau `H2PriorKnowledge`.
- `with_max_redirect(u32)`: implicit 5; la 0 nu se urmăresc redirect-urile.
- `with_resolver(Resolver)`: înlocuiește resolverul DNS implicit (care încarcă implicit configurația DNS a sistemului prin `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: înlocuiește ceasul folosit pentru marcajele temporale de inactivitate și schimbă parametrul de ceas al constructorului în `C2`; în testele deterministe se transmite un driver simulat.
- `with_tls_cfg(ClientConfig)`: folosește o configurație rustls completă construită de apelant (înlocuind certificatele rădăcină integrate); la construcție, `alpn_protocols` va fi totuși suprascris, iar extragerea cheilor de trafic va fi activată.
- `with_root_cert(der)`: adaugă o ancoră de încredere DER peste certificatele rădăcină Mozilla integrate (`webpki-roots`).

Certificatele rădăcină Mozilla integrate (`webpki-roots`) sunt activate implicit, permițând accesul direct la site-uri HTTPS comune fără configurație suplimentară; pentru certificate auto-semnate sau CA private, se poate apela `.with_root_cert(der)` pentru a adăuga o ancoră de încredere sau `.with_tls_cfg(cfg)` pentru o configurație complet personalizată.

```rust
// Accesați HTTPS public direct cu certificatele rădăcină integrate; pentru CA private, apelați .with_root_cert(der) pentru a adăuga o ancoră de încredere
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

`Client` oferă `get`, `post`, `put`, `delete`, `head`, `patch`, `options` și `request(method, url)`. Metodele din `RequestBuilder<'a, D, C>` sunt toate catenabile, iar URL-ul și câmpurile folosesc `Cow` pentru a împrumuta datele de la apelant:

- `header(name, value)`: adaugă un câmp, numele fiind convertit uniform în litere mici; numele și valoarea pot fi `&str` împrumutate, iar până la 8 câmpuri sunt stocate inline.
- `body_buf(impl IoBuf)`: copiază prefixul vizibil într-un corp în memorie.
- `body_local(LocalBuf)`: transferă direct corpul în memorie, fără copiere suplimentare.
- `body_file(file, offset, len)`: folosește o porțiune de fișier drept corp al cererii.
- `timeout(Duration)`: suprascrie termenul pentru cererea curentă.
- `read_timeout(Duration)`: suprascrie timeout-ul de inactivitate la citire pentru această cerere.
- `json_body(&T)`: serializează într-un corp JSON și setează tipul de conținut.
- `send()`: trimite prin pipa implicită.
- `send_with(mid)`: învelește încă un strat de middleware în jurul `Client::execute`.
- `into_request()`: doar analizează URL-ul și returnează `Request`, util pentru compoziții de servicii custom.

`Response` expună:

- `status()`: un `StatusCode`, care poate fi citit prin `as_u16()` și `reason()`, iar categoria sa poate fi verificată cu `is_success()` / `is_bodyless()`.
- `header(name)`: găsește primul câmp după nume, insensibil la majuscule/minuscule.
- `header_li()`: returnează un iterator fără alocări care parcurge toate câmpurile în ordinea lor de apariție.
- `chunk_managed()`: returnează următorul fragment `LocalBuf`; la final, returnează `None`.
- `into_buf()`: agregă restul corpului de răspuns într-un `LocalBuf`. În mod implicit, răspunsul clientului deține deja întregul corp de răspuns, iar `into_buf()` returnează sincron buffer-ul, fără a mai încapsula un `Result`.
- `json::<T>()`: decodează restul corpului răspunsului ca JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: citește sau ajustează dinamic timeout-ul de inactivitate pentru primirea ulterioară a corpului de răspuns.

Tipurile pentru corpul cererii, metodă și cod de stare sunt, respectiv, `Body`, `Method`, `StatusCode` și `HeaderPair`; `Method` și `StatusCode` provin din `hio_http_base::vocab` și sunt partajate cu serverul. Metodele extinse sunt verificate conform sintaxei token din RFC 9110 prin `custom_method(name)`, returnând o variantă a metodei și token-ul original; `method(name)` din constructor înlocuiește direct metoda.

## Middleware

Middleware-ul se bazează pe `AsyncFn`: un serviciu este orice `AsyncFn(Request) -> Result<Response>`, iar un middleware este `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` le compune, `Middleware` continuă să le învelească; întreaga lanț nu are dispatch dinamic.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware-urile care necesită stocarea configurației folosesc `Mid`: metoda sa `run` ia serviciul intern ca parametru generic, astfel încât funcțiile auxiliare nu trebuie să numească un tip de serviciu concret, păstrând monomorfizarea completă.

- `retry_mid(RetryCfg)`: reîncearcă doar metodele idempotente; implicit se încearcă de două ori. `RetryCfg` suportă `with_max_retry`, `with_delay` și `with_backoff`, iar criteriile interne acoperă `UnexpectedEof`, resetarea conexiunii, conexiuni închise prematur și timeout-uri. Cererile cu corp de date nereproductibil (cum ar fi fișiere deschise) nu vor fi reîncercate.
- `timeout_mid(Duration)`: termen pentru o singură încercare; la expirare returnează `ReqError::Timeout`.
- `header_mid(name, value)`: injectează dacă câmpul lipsește.
- `bearer_auth_mid(token)`: injectează `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` conectează middleware-uri `AsyncFn` primitive, `Middleware::with_mid` conectează constructori `Mid`; cele două se pot combina alternat în lanț.

## Client implicit thread-local

`install_default_client(client)`: instalează un client concret pe firul curent; `clear_default_client()`: îl elimină. Ulterior, funcțiile libere pot fi apelate direct, fără a deține explicit un client:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Funcțiile libere includ `get`, `post`, `put`, `delete`, `head`, `patch`, `options` și `request(method, url)`, returnând un `DefaultRequestBuilder` care, după trimitere, produce un `DefaultResponse`. Slotul implicit este stocat prin `thread_local! { LazyCell<RefCell<Option<...>>> }` și nu alocă resurse atunci când nu este utilizat.

Această cale convenience necesită ștergerea tipului concret de driver, deci fiecare apel boxează un local future; `Client`-ul tipat și întreaga pipă de middleware rămân fără boxing. Dacă nu este instalat niciun client, trimiterea returnează `ReqError::NoDefaultClient`.

## Reutilizarea conexiunilor și negocierea protocolului

Conexiunile HTTP/1.1 sunt stocate în `ConnPool` pe bază de site. Când corpul de răspuns este complet golit și `keep-alive` este activ, locația este returnată în pool prin `mark_reusable`; dacă antetul cererii conține `Connection: close`, conexiunea nu este returnată în pool chiar dacă răspunsul declară o conexiune persistentă, ci este închisă prematur; conexiunile cu erori de protocol sau care expiră sunt închise direct. Un cron de 1 Hz de pe executor curăță conexiunile inactive expirate; `Client::idle_conn_cnt()` și `idle_site_cnt()` pot fi folosite pentru a observa starea pool-ului; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` și `driver` reprezintă celelalte puncte de observare.

Conexiunile HTTP/2 sunt stocate pe site într-o mapare pe un singur nucleu, iar mai multe cereri de pe aceeași conexiune dețin fiecare un `H2Stream` independent. După ce o conexiune primește `GOAWAY`, înregistrează o eroare de transfer sau este închisă, următoarea căutare o elimină și creează una nouă la nevoie; maparea are o limită pe site, iar la depășirea ei se elimină mai întâi conexiunile indisponibile. Numărul de fluxuri concurente este numărat conform RFC 9113 §5.1.2 pentru fluxurile înregistrate: fluxurile pe care local s-a trimis deja `END_STREAM` sunt considerate încă half-closed și ocupă un slot al celeilalte părți până când și direcția de răspuns se încheie. Răspunsurile intermediare `1xx` sunt abandonate și nu se includ în limita de concurență; atât `1xx` cu `END_STREAM`, cât și un număr de `1xx` superior a 8 se tratează ca erori de flux și declanșează resetare; `te` se transmisează doar când valoarea este `trailers`, iar celelalte câmpuri legate de conexiune nu se trimit pe fir. `DATA`-urile întârziate pe fluxuri deja închise continuă să se încadreze în fereastra conexiunii, iar cota lor se returnează în loturi de jumătate de fereastră, la fel ca pe calea normală de primire, fără a amplifica `WINDOW_UPDATE` cadru cu cadru.

La alegerea protocolului:

- În clar cu `H2PriorKnowledge`: se despărge direct `TcpStream` și se trimite prior knowledge HTTP/2.
- În clar cu alte politici: se folosește HTTP/1.1.
- TLS: după handshake, se citește ALPN; dacă se negociază `h2`, fluxul TLS se împarte și intră în HTTP/2; dacă `H2PriorKnowledge` nu negociază `h2`, se returnează direct o eroare de protocol, iar celelalte strategii revin la HTTP/1.1.

Dacă gazda din URL este un literal IPv4 sau IPv6, se conectează direct, fără interogare DNS; pentru alte gazde se aplică Happy Eyeballs v2 din RFC 8305: interogări paralele AAAA și A, intercalate pe familie, se inițiază următoarea conexiune la fiecare 250 de milisecunde, primul succes câștigă și se anulează celelalte încercări. Eșecul sau golul unei familii nu blochează cealaltă.

Redirect-urile au implicit maximum 5 sărituri, acceptând 301, 302, 303, 307, 308. Pentru 303 și pentru cereri neidempotente la 301/302, cererea se convertește în `GET` și corpul este aruncat, împreună cu câmpurile care îl descriu; 307/308 păstrează metoda și corpul re-jucabil, iar dacă nu poate fi rejucat, se returnează răspunsul neschimbat. `Location` relativ se unește conform RFC 3986; referințele doar la fragment (`#fragment`) păstrează calea și query string-urile curente, iar o săritură inter-source elimină `authorization`, `cookie`, `proxy-authorization` și `host` vechi. La epuizarea numărului de sărituri se returnează `ReqError::TooManyRedirect`; cu `with_max_redirect` setat la 0, nu se urmăresc redirect-urile și se returnează direct răspunsul `3xx`.

## Structura fișierelor

- `src/client/`: client, constructor, cereri și răspunsuri, client implicit și distribuitor de protocoale. Structurat pe responsabilități: `mod.rs` (nucleul clientului și distribuția protocoalelor), `builder.rs` (politicile clientului și configurarea TLS), `h2_pool.rs` (tabelul de conexiuni multiplexate și curățarea celor inactive), `request.rs` (modelul de cerere și constructorul), `response.rs` (antetul răspunsului și corpul de răspuns în flux), `conn.rs` (transmiterea și închirierea conexiunilor), `redirect.rs` (retransmiterea la redirecționare), `default.rs` (clientul implicit per fir de execuție).
- `src/mid.rs`: middleware `AsyncFn`, `Next`, `pipe`, `Middleware` și retry, timeout, injectare anteturi.
- `src/auth.rs`: parsarea URL-ului și authority inline de 24 de octeți.
- `src/pool/`: pool de conexiuni inactive controlat pe sit și ca total, cu hook-uri de recuperare; împărțit în `mod.rs` (politică), `inner.rs` (tabelul de situri și stiva LRU), `lease.rs` (mânerul de pool și închirieri), `reclaim.rs` (hook-uri de recuperare).
- `src/h1/`: vizualizarea antetelor HTTP/1.1, citirea în blocuri și codificarea cererilor; împărțit în `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; gramatica generală și fereastra de citire provin din `hio_http1`, iar `scan.rs` păstrează doar o încapsulare subțire specializată pentru HTTP/1.1.
- `src/h2/`: multiplexarea clientului HTTP/2, controlul bidirecțional al fluxului, mașina de stări a fluxurilor și punctul de intrare al conexiunii; împărțit în `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; codificarea/decodificarea cadrelor și constantele provin din `hio_h2::frame`.
- `src/error.rs`: `ReqError` unitar, cu forwardare transparentă a erorilor din dependențe.
- `tests/client.rs`: cazuri end-to-end pentru HTTP/1.1, HTTP/2, încărcare fișiere, redirect-uri, JSON, middleware, client implicit și TLS.
- `tests/read_timeout.rs`: cazuri de testare pentru timeout de inactivitate la citire, resetarea fluxurilor lente, trunchierea corpurilor mari, moștenirea redirecționărilor și eliminarea conexiunilor zombie din multiplexarea HTTP/2.
- `tests/h1.rs`: cazuri de testare pentru scanarea mesajelor și parsarea antetelor HTTP/1.1.
- `tests/h2.rs`: cazuri de regresie pentru codificare/decodificare HPACK, mașina de stare a cadrelor, controlul traficului, anulare și trezire.
- `tests/pool.rs`: cazuri de testare pentru închirierea conexiunilor din pool, limita de situri și recuperarea.
- `tests/miri_mem.rs`: anulare, retry pe pachet parțial, anulare a sutelor de fluxuri, colectare la zero și audit de densitate pentru o mie de conexiuni.

## Teste

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Partea simulată din `tests/miri_mem.rs` rulează sub Tree Borrows și verificarea strictă a provenienței din Miri; partea loopback reală stabilește pe Linux și macOS o mie de conexiuni keep-alive, afișează `ktls_cnt`, `user_tls_size`, `rss_delta_kb` și `kb_per_conn`, și verifică că numărul de descriptori revine la valoarea inițială. Pe Linux cu `ktls` activat și modulul `tls` încărcat în nucleu, `ktls_cnt` ar trebui să fie 1000, iar `user_tls_size` să fie 0; altfel se revine la TLS în user-space, cu sub 2 KB pe conexiune.

## Detalii privind evaluarea performanței

${ ./bench/detail.md }
