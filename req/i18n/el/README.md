# hio_req

Το thread-local HTTP client του hio.

Συνεχύει URL και connection pool, HTTP/1.1 messages, HTTP/2 multiplexing, HPACK, DNS, TLS και JSON σε ένα επίπεδο, αλλά κάθε στοιχείο παραμένει ανεξάρτητο: κάθε σύνδεση ανήκει σε έναν πυρήνα, η κατάσταση διαχειρίζεται από `Rc`, `RefCell`, `Cell`, χωρίς locks και atomic operations στη hot path.

Το upper-level μπορεί να γράφει `get`, `post` και `.await` όπως σε συνηθισμένα client, ενώ το low-level επαναχρησιμοποιεί single-core connection pool και multiplexed connections; τα middleware συνδυάζονται με `AsyncFn` του Rust 2024, ολόκληρη η αλυσίδα monomorphizes σε compile time, χωρίς `Box<dyn ...>`.

## Αξιολόγηση επιδόσεων

${ ./bench.md }

## Βασικά χαρακτηριστικά

- Single-core lock-free: connection pool, stream table και flow window μοντελοποιούνται με βάση thread ownership, χωρίς cross-core sharing.
- Επαναχρησιμοποίηση συνδέσεων: HTTP/1.1 idle connections ανακλούνται ανά site, `keep-alive` responses επιστρέφουν αυτόματα στο pool μετά το drain; HTTP/2 connections παραμένουν ανά site και επαναχρησιμοποιούνται.
- Αυτόματη διαπραγμάτευση πρωτοκόλου: TLS παρέχει `h2` και `http/1.1` σύμφωνα με `AlpnPolicy`, μετά το handshake επιλέγεται multiplexing ή message connection βάσει `alpn_protocol`; plaintext μπορεί να χρησιμοποιήσει άμεσα HTTP/2 prior knowledge.
- Zero-copy upload: `.body_file(file, offset, len)` περνάει μέσω `send_file` σε plaintext ή kernel-offloaded connections; σε user-space TLS επιστρέφει αυτόματα σε encrypted read/write, ποτέ δεν παρακάμπτει την record protection.
- Zero-copy receive: HTTP/2 `chunk_managed` επιστρέφει απευθείας pooled frame chunks; HTTP/1.1 κάνει copy από το connection read window και αμέσως επιστρέφει το window.
- Monomorphized middleware: `AsyncFn`, `Next`, `pipe` και `Middleware` σχηματίζουν zero-boxing pipeline, retry, timeout και auth headers inline-ούνται σε compile time.
- Σκληρή προστασία μηνυμάτων: conflicting `Content-Length`, παράλληλη ύπαρξη `Transfer-Encoding` και `Content-Length`, obs-fold και άλλα request smuggling risks απορρίπτονται.
- Προαιρετικό JSON: το `sonic-rs` εφέρεται μόνο όταν η feature `json` είναι ενεργή, το default build δεν έχει JSON dependencies.
- Προεπιλεγμένη διαπραγμάτευση περιεχομένου και αποσυμπίεση ροής: όταν ο καλών δεν δηλώνει ρητά το `accept-encoding` και δεν χρησιμοποιεί `Range`/`HEAD`, αποστέλλει αυτόματα τα `zstd, br, gzip`· το σώμα της απόκρισης αποκωδικοποιείται σταδιακά στα `chunk_managed`, `into_buf` και `json`· το `auto_decompress(false)` διατηρεί τα αρχικά συμπιεσμένα οκτάδες, ενώ αποτυχία αποσυμπίεσης δηλητηριάζει τη σύνδεση χωρίς να την επιστρέφει στην πισίνα· το χαρακτηριστικό `compress` είναι ενεργοποιημένο από προεπιλογή.

## Χρήση και διεπαφές

Το παρακάτω παράδειγμα αντιστοιχεί στο `examples/req_basic.rs`, запускаει keep-alive server σε deterministic mock backend, επιδεικνύει στη σειρά: retry middleware, auth header middleware, thread-local `get`/`post` και `into_buf`.

```rust
//! HTTP/1.1 demo που τρέχει σε deterministic mock backend.
//!
//! Το πρόγραμμα πρώτα λαμβάνει in-process keep-alive server, intentionally truncates το πρώτο response ώστε το retry middleware να έχει δουλειά,
//! μετά στέλνει requests μέσω typed client και thread-local convenience functions.
//! Δεν αγγίζει πραγματικά sockets καθόλου, οπότε τρέχει άμεσα σε οποιαδήποτε platform.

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

/// Μέγιστος αριθμός bytes ανά read στο demo server.
const READ_CHUNK: usize = 4096;

/// Response body που επιστρέφει ο server μετά από κανονική σύνδεση.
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

    // Το πρώτο request συναντά truncated response, το retry middleware ανοίγει νέα σύνδεση και επιτυγχάνει.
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

    // Το header middleware injects ένα field σε κανονικό request.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Η convenience path χρησιμοποιεί το thread-local default client.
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

    // Οι middleware constructors είναι απλά values; αυτή η γραμμή επιδεικνύει ότι μπορείς να controuσes header auxiliary values χωρίς να κρατάς client.
    let _mid = header_mid("x-example", "value");
  });
}

/// Συνέχεια ανάγνωσης περισσότερων bytes στο `buf`, επιστρέφει `false` στο τέλος της εισόδου.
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

/// Διαβάζει ένα request header και επιστρέφει το μήκος του.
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

/// Υπηρεσία keep-alive requests; το πρώτο response είναι intentionally truncated.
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

## Πύλες χαρακτηριστικών

Κανένα optional dependency δεν είναι ενεργό από προεπιλογή.

- `json`: ενεργοποιεί `sonic-rs` codec, προσθέτει `.json_body()`, `Response::json()` και `DefaultResponse::json()`.
- `tls`: Ενεργοποιεί τα `hio_tls`, `rustls` και `webpki-roots`, προσθέτοντας HTTPS, ενσωματωμένα πιστοποιητικά ρίζας Mozilla, διαπραγμάτευση ALPN, `ClientBuilder::with_tls_cfg` και `with_root_cert`.

Το kTLS δεν διαθέτει ανεξάρτητο χαρακτηριστικό `hio_req`: καθορίζεται από το `hio_tls/ktls` στο δέντρο εξαρτήσεων. Τα `Client::ktls_conn_cnt()` και `user_tls_size()` αναφέρουν το επίπεδο offload των ανενεργών συνδέσεων.

Ενεργοποιήστε τα ανά ανάγκη στις dependencies του `Cargo.toml`, π.χ. JSON και TLS ταυτόχρονα: `features = ["json", "tls"]`.

## Client

`ClientBuilder::new(driver)` δέχεται ένα driver, μετά το build παίρνεις cloneable `Client`. Το clone απλώς αυξάνει μια reference count, όλα τα handles μοιράζονται connection pool, parser και TLS config.

Το ρολόι στα `Client<D, C = SystemClock>` και `ClientBuilder<D, C = SystemClock>` είναι γενικός παράμετρος· ως προεπιλογή χρησιμοποιείται το ρολόι του συστήματος.

Συνηθισμένες ρυθμίσεις:

- `with_timeout(Duration)`: default deadline για ολόκληρο request, `.timeout()` μπορεί να override ανά request.
- `with_read_timeout(Duration)`: Χρονικό όριο ανενεργίας ανάγνωσης ανά μονάδα· προεπιλογή `None`· καλύπτει το TLS handshake, την πρόσληψη κεφαλίδων και τμημάτων σώματος αντίκρισης· επαναφέρεται αυτόματα με κάθε λήψη δεδομένων· οι σιωπηλές αδιέξοδες συνδέσεις HTTP/2 κλείνουν και απομακρύνονται αυτόματα· το `.read_timeout()` επιτρέπει ανάκλιση ανά αίτημα.
- `with_pool_cfg(PoolCfg)`: ceiling idle connections ανά site και global, idle survival time.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` ή `H2PriorKnowledge`.
- `with_max_redirect(u32)`: default 5; setting σε 0 δεν ακολουθεί redirects.
- `with_resolver(Resolver)`: Αντικαθιστά τον προεπιλεγμένο αναλυτή DNS (ο οποίος φορτώνει προεπιλεγμένα τη διαμόρφωση DNS του συστήματος μέσω του `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: Αντικαθιστά το ρολόι που χρησιμοποιείται για τα χρονοσήματα ανενεργίας και αλλάζει τη γενική παράμετρο ρολογιού του κατασκευαστή σε `C2`· σε καθορισμένες δοκιμές εισάγεται προσομοιωμένος οδηγός.
- `with_tls_cfg(ClientConfig)`: Χρησιμοποιεί πλήρη διαμόρφωση rustls που κατασκευάζει ο καλών (αντικαθιστώντας τα ενσωματωμένα πιστοποιητικά ρίζας)· κατά την κατασκευή εξακολουθούν να αντικαθίστανται τα `alpn_protocols` και να ενεργοποιείται η εξαγωγή κλειδιών κυκλοφορίας.
- `with_root_cert(der)`: Προσθέτει ένα επιπλέον trust anchor σε μορφή DER πάνω από τα ενσωματωμένα πιστοποιητικά ρίζας Mozilla (`webpki-roots`).

Τα ενσωματωμένα πιστοποιητικά ρίζας Mozilla (`webpki-roots`) είναι ενεργά από προεπιλογή· οι άμεσες αιτήσεις σε συνηθισμένους ιστότοπους HTTPS δεν απαιτούν πρόσθετη διαμόρφωση· για αυτογράμματα ή ιδιωτικές αρχές πιστοποίησης, καλέστε το `.with_root_cert(der)` για να προσθέσετε trust anchor ή το `.with_tls_cfg(cfg)` για πλήρως προσαρμοσμένη διαμόρφωση.

```rust
// Άμεση πρόσβαση σε δημόσιο HTTPS με τα ενσωματωμένα πιστοποιητικά ρίζας· για ιδιωτική CA, καλέστε επιπλέον το .with_root_cert(der) για να προσθέσετε trust anchor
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

Ο `Client` παρέχει τα `get`, `post`, `put`, `delete`, `head`, `patch`, `options` και `request(method, url)`. Οι μέθοδοι του `RequestBuilder<'a, D, C>` είναι όλες αλυσιδωτές· το URL και τα πεδία χρησιμοποιούν `Cow` ώστε να δανείζονται την είσοδο του καλούντος:

- `header(name, value)`: Προσθέτει πεδίο· το όνομα μετατρέπεται ομοιόμορφα σε πεζά· τόσο όνομα όσο και τιμή δανείζονται ως `&str`· όταν τα πεδία είναι έως 8, αποθηκεύονται inline.
- `body_buf(impl IoBuf)`: copy το visible prefix ως in-memory body.
- `body_local(LocalBuf)`: μεταφέρει το in-memory body απευθείας, χωρίς copy.
- `body_file(file, offset, len)`: χρησιμοποιεί file range ως request body.
- `timeout(Duration)`: override το deadline για αυτό το request.
- `read_timeout(Duration)`: Αντικαθιστά το χρονικό όριο ανενεργίας ανάγνωσης για το συγκεκριμένο αίτημα.
- `json_body(&T)`: serializes σε JSON body και sets content type.
- `send()`: στέλνει μέσω default pipeline.
- `send_with(mid)`: wrap ένα extra layer middleware έξω από `Client::execute`.
- `into_request()`: μόνο parse URL και επιστρέφει `Request`, χρήσιμο για custom service composition.

`Response` εκθέτει:

- `status()`: `StatusCode`· διαβάζεται μέσω `as_u16()` και `reason()`, ενώ με `is_success()` / `is_bodyless()` καθορίζεται η κατηγορία.
- `header(name)`: ψάχνει το πρώτο field ανά όνομα, case-insensitive.
- `header_li()`: Επιστρέφει επαναληπτή χωρίς κατανομή μνήμης που διατρέχει όλα τα πεδία με τη σειρά εμφάνισης στη σύνδεση.
- `chunk_managed()`: επιστρέφει το επόμενο `LocalBuf` chunk, `None` στο τέλος.
- `into_buf()`: Συγκεντρώνει το υπόλοιπο σώμα αντίκρισης σε ένα `LocalBuf`. Η προεπιλεγμένη απόκριση του client έχει ήδη στην κατοχή της ολόκληρο το σώμα· το `into_buf()` της επιστρέφει συγχρονισμένα τον buffer, χωρίς πλέον περίβλημα `Result`.
- `json::<T>()`: decode το υπόλοιπο response body ως JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: Διαβάζει ή προσαρμόζει δυναμικά το χρονικό όριο ανενεργίας για την προσεχή λήψη σώματος αντίκρισης.

Οι τύποι του σώματος αιτήματος, της μεθόδου και του κωδικού κατάστασης είναι αντίστοιχα `Body`, `Method`, `StatusCode` και `HeaderPair`· τα `Method` και `StatusCode` προέρχονται από το `hio_http_base::vocab` και μοιράζονται με τον server. Για επέκταση με προσαρμοσμένες μεθόδους, το `custom_method(name)` επαληθεύει τη σύνταξη token κατά RFC 9110 και επιστρέφει την παραλλαγή μεθόδου και το αρχικό token· το `method(name)` του κατασκευαστή αντικαθιστά απευθείας τη μέθοδο.

## Middleware

Τα middleware βασίζονται σε `AsyncFn`: service είναι arbitrary `AsyncFn(Request) -> Result<Response>`, middleware είναι `AsyncFn(Request, Next<&S>) -> Result<Response>`. Το `pipe` συνδυάζει τα δύο, το `Middleware` wrap περαιτέρω το αποτέλεσμα, ολόκληρη η αλυσίδα χωρίς dynamic dispatch.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware που χρειάζεται να αποθηκεύει config υλοποιεί `Mid`: η μέθοδος `run` του παίρνει το εσωτερικό service ως generic parameter, οπότε οι auxiliary functions δεν χρειάζεται να ονομάσουν συγκεκριμένο service type, παραμένει πλήρως monomorphized.

- `retry_mid(RetryCfg)`: Επαναλαμβάνει μόνο ιδεμπotent μεθόδους· προεπιλεγμένες δύο επαναλήψεις. Το `RetryCfg` υποστηρίζει τα `with_max_retry`, `with_delay` και `with_backoff`· οι ενσωματωμένοι έλεγχοι καλύπτουν τα `UnexpectedEof`, την επαναφορά σύνδεσης, το broken pipe και τη λήξη χρόνου. Αιτήματα με σώμα που δεν μπορεί να αναπαραχθεί (π.χ. ανοιχτό αρχείο) δεν επαναλαμβάνονται.
- `timeout_mid(Duration)`: deadline για single attempt, timeout επιστρέφει `ReqError::Timeout`.
- `header_mid(name, value)`: injects το field όταν δεν υπάρχει.
- `bearer_auth_mid(token)`: injects `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` συνδέει raw `AsyncFn` middleware, `Middleware::with_mid` συνδέει `Mid` constructors, τα δύο μπορούν να alternate chainable composition.

## Προεπιλεγμένος client ανά thread

`install_default_client(client)` install specific client στο current thread, `clear_default_client()` καθαρίζει. Μετά μπορείς να καλέσεις απευθείας free functions χωρίς να κρατάς explicit client:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Οι ελεύθερες συναρτήσεις περιλαμβάνουν τα `get`, `post`, `put`, `delete`, `head`, `patch`, `options` και `request(method, url)`· επιστρέφουν `DefaultRequestBuilder` και, μετά την αποστολή, παρέχουν `DefaultResponse`. Η προεπιλεγμένη θέση αποθηκεύεται μέσω `thread_local! { LazyCell<RefCell<Option<...>>> }` και δεν καταλαμβάνει μνήμη όταν δεν χρησιμοποιείται.

Αυτή η convenience path απαιτεί type erasure του specific driver, οπότε κάθε call box-ει ένα local future; το typed `Client` και ολόκληρο το middleware pipeline παραμένουν zero-boxing. When no client is installed, send επιστρέφει `ReqError::NoDefaultClient`.

## Επαναχρησιμοποίηση συνδέσεων και διαπραγμάτευση πρωτοκόλου

Οι σύνδεσμοι HTTP/1.1 τοποθετούνται στο `ConnPool` ανά ιστότοπο. Όταν το σώμα αντίκρισης έχει εκκενωθεί πλήρως και το `keep-alive` παραμένει έγκυρο, η μίσθωση επιστρέφει στην ομάδα μέσω `mark_reusable`· αν η κεφαλίδα αιτήματος περιέχει `Connection: close`, η σύνδεση δεν επιστρέφει ακόμη κι αν η απόκριση δηλώνει διαρκή σύνδεση· σύνδεσμοι που απορρίφθηκαν πρόωρα, προκάλεσαν σφάλμα πρωτοκόλλου ή έληξαν κλείνουν αμέσως. Ένας hook ανάκτησης 1 Hz στον εκτελεστή καθαρίζει τους ληξιπρόθεσμους ανενεργούς συνδέσμους· τα `Client::idle_conn_cnt()` και `idle_site_cnt()` επιτρέπουν την παρακολούθηση της κατάστασης της ομάδας· τα `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` και `driver` αποτελούν τις υπόλοιπες πηγές παρατήρησης.

Οι συνδέσεις HTTP/2 αποθηκεύονται ανά τομέα σε μονοπύρηνη αντιστοίχιση· τα πολλαπλά αιτήματα πάνω στην ίδια σύνδεση διατηρούν ξεχωριστά `H2Stream`. Όταν η σύνδεση λάβει `GOAWAY`, αποτύχει στη μεταφορά ή κλείσει, η επόμενη αναζήτηση την αφαιρεί και δημιουργεί νέα κατά περίπτωση· η αντιστοίχιση έχει ανώτατο όριο τομέων και, όταν υπερβεί, απομακρύνει πρώτα τις μη διαθέσιμες συνδέσεις. Ο αριθμός ταυτόχρονων ροών καταμετράται σύμφωνα με το RFC 9113 §5.1.2 ως καταγεγραμμένες ροές: ροή που έχει αποσταλεί `END_STREAM` τοπικά εξακολουθεί να υπολογίζεται ως half-closed και καταλαμβάνει θέση στο όριο του απομακρυσμένου άκρου έως ότου ολοκληρωθεί και η κατεύθυνση της απόκρισης. Οι ενδιάμεσες αποκρίσεις `1xx` απορρίπτονται και δεν υπολογίζονται στο όριο ταυτόχρονης ροής· τόσο οι `1xx` με `END_STREAM` όσο και οι `1xx` που υπερβαίνουν τις 8 προκαλούν επαναφορά λόγω σφάλματος ροής· το `te` προωθείται μόνο όταν η τιμή του είναι `trailers`, ενώ τα υπόλοιπα πεδία που σχετίζονται με τη σύνδεση δεν προωθούνται. Καθυστερημένες εντολές `DATA` σε κλεισμένη ροή εξακολουθούν να υπολογίζονται στο παράθυρο της σύνδεσης· η σχετική ποσότητα επιστρέφεται μαζικά σύμφωνα με το ήμισυ του παραθύρου, όπως και στην κανονική διαδρομή λήψης, χωρίς να διογκώνεται καρέ προς καρέ το `WINDOW_UPDATE`.

Όταν επιλέγεις protocol:

- Plaintext με `H2PriorKnowledge`: άμεσο split `TcpStream`, στέλνει HTTP/2 prior knowledge.
- Plaintext με άλλες policies: χρησιμοποιεί HTTP/1.1.
- TLS: μετά το χέρισμα γίνεται ανάγνωση του ALPN· αν συμφωνηθεί το `h2`, η ροή TLS διαχωρίζεται και εισέρχεται στο HTTP/2· αν το `H2PriorKnowledge` δεν συμφωνήσει το `h2`, επιστρέφεται απευθείας σφάλμα πρωτοκόλλου, ενώ οι υπόλοιπες στρατηγικές υποχωρούν στο HTTP/1.1.

Όταν ο URL host είναι IPv4 ή IPv6 literal, άμεση σύνδεση χωρίς DNS query; άλλοι hosts επεξεργάζονται σύμφωνα με RFC 8305 Happy Eyeballs v2: παράλληλα queries AAAA και A, interleaved sorting ανά family, κάθε 250 ms ξεκινά επόμενη σύνδεση, ο πρώτος successful wins και cancel τα υπόλοιπα attempts. Απότυχη ή κενό query μιας family δεν blocks την άλλη.

Redirects default max 5 hops, υποστηρίζει 301, 302, 303, 307, 308. 303 και 301/302 non-idempotent requests γίνονται `GET` και απορρίπτουν request body, đồng thời αφαιρεί fields που περιγράφουν το body; 307/308 διατηρούν method και replayable request body, όταν non-replayable επιστρέφουν response as-is. Relative `Location` συνδέεται σύμφωνα με RFC 3986, `#fragment` fragment-only references διατηρούν current path και query string, cross-origin hops delete `authorization`, `cookie`, `proxy-authorization` και old `host` fields. Όταν εξαντληθούν οι hops επιστρέφει `ReqError::TooManyRedirect`; setting `with_max_redirect` σε 0 δεν follows, επιστρέφει άμεσα `3xx` response.

## Διάταξη αρχείων

- `src/client/`: πελάτης, κατασκευαστής, αιτήματα και απαντήσεις, προεπιλεγμένος πελάτης και κατανομή πρωτοκόλλων. Χωρισμένα ανά αρμοδιότητα σε `mod.rs` (πυρήνας πελάτη και κατανομή πρωτοκόλλων), `builder.rs` (στρατηγική πελάτη και διαμόρφωση TLS), `h2_pool.rs` (πίνακας πολυπλεξοποιημένων συνδέσεων και εκκαθάριση ανενεργών), `request.rs` (μοντέλο αιτήματος και κατασκευαστής), `response.rs` (κεφαλίδες απάντησης και ροϊκό σώμα απάντησης), `conn.rs` (μεταφορά και μίσθωση συνδέσεων), `redirect.rs` (επανάληψη ανακατεύθυνσης), `default.rs` (προεπιλεγμένος πελάτης ανά νήμα).
- `src/mid.rs`: `AsyncFn` middleware, `Next`, `pipe`, `Middleware` και retry, timeout, header injection.
- `src/auth.rs`: URL parsing και 24-byte inline authority.
- `src/pool/`: δεξαμενή ανενεργών συνδέσεων με έλεγχο ανά τομέα και συνολική ποσότητα και αγκίστρες ανάκτησης, χωρισμένη σε `mod.rs` (στρατηγική), `inner.rs` (πίνακας τομέων και στοίβα LRU), `lease.rs` (χειρολαβή δεξαμενής και μίσθωση), `reclaim.rs` (αγκίστρες ανάκτησης).
- `src/h1/`: προβολή κεφαλίδων HTTP/1.1, ανάγνωση κατά τμήματα και κωδικοποίηση αιτημάτων, χωρισμένη σε `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`· η γενική γραμματική και το παράθυρο ανάγνωσης προέρχονται από το `hio_http1`, ενώ το `scan.rs` διατηρεί μόνο λεπτό περιτύλιγμα εξειδικευμένο για HTTP/1.1.
- `src/h2/`: πολυπλεξοποίηση πελάτη HTTP/2, αμφίδρομος έλεγχος ροής, μηχανή κατάστασης ροών και είσοδος σύνδεσης, χωρισμένη σε `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`· κωδικοποίηση-αποκωδικοποίηση πλαισίων και σταθερές από το `hio_h2::frame`.
- `src/error.rs`: ενιαίο σφάλμα `ReqError`, διαφανής προώθηση σφαλμάτων εξαρτήσεων.
- `tests/client.rs`: HTTP/1.1, HTTP/2, file upload, redirects, JSON, middleware, default client και TLS end-to-end test cases.
- `tests/read_timeout.rs`: περιπτώσεις δοκιμής λήξης προθεσμίας ανενεργού ανάγνωσης, επαναφοράς αργών ροών, περικοπής μεγάλου σώματος, κληρονομικότητας ανακατεύθυνσης και απομάκρυνσης νεκρών πολυπλεξοποιημένων συνδέσεων HTTP/2.
- `tests/h1.rs`: περιπτώσεις δοκιμής σάρωσης μηνυμάτων και ανάλυσης κεφαλίδων HTTP/1.1.
- `tests/h2.rs`: HPACK codec, frame state machine, flow control, cancellation και wakeup regression test cases.
- `tests/pool.rs`: περιπτώσεις δοκιμής μισθώσεων δεξαμενής συνδέσεων, ορίου τομέων και ανάκτησης.
- `tests/miri_mem.rs`: cancellation, partial packet retry, hundred-stream cancellation, reclaim-to-zero και thousand-connection density audit.

## Tests

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Το simulated section του `tests/miri_mem.rs` τρέχει κάτω από Miri Tree Borrows και strict provenance checks; το real loopback section σε Linux και macOS δημιουργεί 1000 keep-alive connections, εκτυπώνει `ktls_cnt`, `user_tls_size`, `rss_delta_kb` και `kb_per_conn`, και επαληθεύει ότι το descriptor count επιστρέφει στην αρχή. Σε Linux με `ktls` ενεργό και kernel με `tls` module φορτωμένο, `ktls_cnt` πρέπει να είναι 1000 και `user_tls_size` να είναι 0; αλλιώς επιστρέφει σε user-space TLS, ανά σύνδεση < 2 KB.

## Λεπτομερειακός κατάλογος αξιολόγησης επιδόσεων

${ ./bench/detail.md }
