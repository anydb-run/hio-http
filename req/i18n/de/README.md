# hio_req

Der threadlokale HTTP-Client von hio.

Es fasst URL und Connection-Pool, HTTP/1.1-Nachrichten, HTTP/2-Multiplexing, HPACK, DNS, TLS und JSON in einer Ebene zusammen, wobei jeder Baustein unabhängig voneinander ist: Jede Verbindung gehört ausschließlich einem Core, der Zustand wird über `Rc`, `RefCell` und `Cell` verwaltet; auf dem Hot Path gibt es keine Locks und atomaren Operationen.

In der oberen Ebene kann man wie bei gängigen Clients `get`, `post` und `.await` schreiben; unter der Haube werden weiterhin ein-Core-Connection-Pools und Multiplexing-Verbindungen wiederverwendet. Middleware werden über `AsyncFn` aus Rust 2024 komponiert, die gesamte Kette wird zur Compile-Zeit monomorphisiert und erzeugt kein `Box<dyn ...>`.

## Leistungsbewertung

${ ./bench.md }

## Kernmerkmale

- Ein-Core lock-frei: Connection-Pool, Stream-Tabelle und Flow-Window werden nach Thread-Eigentümerschaft modelliert und werden nicht zwischen Cores geteilt.
- Verbindungs-Wiederverwendung: HTTP/1.1-Idle-Verbindungen werden pro Site recycelt, nach dem Abarbeiten einer `keep-alive`-Antwort automatisch in den Pool zurückgegeben; HTTP/2-Verbindungen sind pro Site persistent und werden wiederverwendet.
- Automatische Protokollverhandlung: TLS bietet gemäß `AlpnPolicy` `h2` und `http/1.1` an; nach dem Handshake wird anhand von `alpn_protocol` zwischen Multiplexing und Nachrichtenverbindung entschieden; im Klartextfall kann HTTP/2 Prior-Knowledge direkt verwendet werden.
- Zero-Copy-Upload: `.body_file(file, offset, len)` nutzt auf Klartext- oder Kernel-Offload-Verbindungen `send_file`; bei User-Space-TLS wird automatisch auf verschlüsselte Lese-/Schreiboperationen zurückgefallen, ohne die Record-Sicherheit zu umgehen.
- Zero-Copy-Empfang: `chunk_managed` bei HTTP/2 gibt gepoolte Frame-Blöcke direkt zurück; HTTP/1.1 kopiert eine Kopie aus dem Verbindungs-Lesefenster und gibt das Fenster sofort zurück.
- Monomorphe Middleware: `AsyncFn`, `Next`, `pipe` und `Middleware` bilden eine Boxing-freie Pipeline; Retry, Timeout und Auth-Header werden zur Compile-Zeit inline ausgemustet.
- Striktes Request-Smuggling-Schutz: Konfliktende `Content-Length`, koexistierende `Transfer-Encoding` und `Content-Length` sowie obs-fold und andere Request-Smuggling-Risiken werden abgewiesen.
- Optionales JSON: `sonic-rs` wird nur bei aktiviertem `json`-Feature eingebunden; der Default-Build hat keine JSON-Abhängigkeit.
- Standardmäßige Inhaltsverhandlung und gestreamte Dekompression: Wenn der Aufrufer keinen `accept-encoding`-Wert explizit angibt und weder `Range` noch `HEAD` verwendet, wird automatisch `zstd, br, gzip` gesendet; der Antwortkörper wird in `chunk_managed`, `into_buf` und `json` inkrementell dekodiert. `auto_decompress(false)` bewahrt die ursprünglichen komprimierten Bytes; ein Dekompressionsfehler vergiftet die Verbindung, ohne sie in den Pool zurückzugeben. Die `compress`-Funktion ist standardmäßig aktiviert.

## Verwendung und Schnittstellen

Das folgende Beispiel entspricht `examples/req_basic.rs`; es startet einen Keep-Alive-Server auf einer deterministischen simulierten Backend und demonstriert nacheinander die Retry-Middleware, die Auth-Header-Middleware, thread-lokales `get`/`post` sowie `into_buf`.

```rust
//! HTTP/1.1-Demo auf einer deterministischen simulierten Backend.
//!
//! Das Programm startet zunächst einen in-Process Keep-Alive-Server und trennt die erste Antwort absichtlich ab, damit die Retry-Middleware etwas zu tun hat,
//! anschließend werden Anfragen sowohl über den typisierten Client als auch über die thread-lokalen Komfortfunktionen gesendet.
//! Es wird kein echtes Socket berührt, daher läuft die Demo auf jeder Plattform sofort durch.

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

/// Maximale Anzahl an Bytes, die der Demo-Server pro Lesevorgang liest.
const READ_CHUNK: usize = 4096;

/// Antwortkörper, den der Server nach erfolgreicher Verbindung zurückgibt.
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

    // Die erste Anfrage trifft auf eine abgeschnittene Antwort; die Retry-Middleware öffnet eine neue Verbindung und der Versuch gelingt.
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

    // Die Header-Middleware injiziert ein Feld in eine normale Anfrage.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Der Komfortpfad verwendet den thread-lokalen Default-Client.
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

    // Der Middleware-Constructor ist nur ein gewöhnlicher Wert; diese Zeile demonstriert lediglich, dass ein Header-Hilfswert auch ohne gehaltenen Client konstruiert werden kann.
    let _mid = header_mid("x-example", "value");
  });
}

/// Weitere Bytes in `buf` lesen, gibt am Ende der Eingabe `false` zurück.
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

/// Einen Request-Header lesen und dessen Länge zurückgeben.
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

/// Keep-Alive-Anfragen bedienen; die erste Antwort wird absichtlich abgeschnitten.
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

## Feature-Steuerung

Keine optionalen Abhängigkeiten ist standardmäßig aktiviert.

- `json`: Aktiviert `sonic-rs` für Encodierung und Decodierung, ergänzt `.json_body()`, `Response::json()` und `DefaultResponse::json()`.
- `tls`: Aktiviert `hio_tls`, `rustls` und `webpki-roots` und fügt HTTPS, integrierte Mozilla-Rootzertifikate, ALPN-Aushandlung, `ClientBuilder::with_tls_cfg` sowie `with_root_cert` hinzu.

kTLS verfügt über kein eigenständiges `hio_req`-Feature: Es wird durch `hio_tls/ktls` in der Abhängigkeitsgrafik bestimmt. `Client::ktls_conn_cnt()` und `user_tls_size()` melden den Offloading-Status freier Verbindungen.

Die gewünschten Features in der `Cargo.toml`-Abhängigkeit aktivieren, z. B. JSON und TLS gleichzeitig: `features = ["json", "tls"]`.

## Client

`ClientBuilder::new(driver)` nimmt einen Driver entgegen; nach dem Bauen erhält man einen klonbaren `Client`. Ein Clone erhöht nur den Referenzzähler um eins; alle Handles teilen sich Connection-Pool, Resolver und TLS-Konfiguration.

Die Uhr von `Client<D, C = SystemClock>` und `ClientBuilder<D, C = SystemClock>` ist ein generischer Parameter; standardmäßig wird die Systemuhr verwendet.

Häufige Konfigurationen:

- `with_timeout(Duration)`: Default-Timeout für die gesamte Anfrage, `.timeout()` überschreibbar pro Anfrage.
- `with_read_timeout(Duration)`: Leerlauf-Timeout für einzelne Lesevorgänge, standardmäßig `None`; überschreibt TLS-Handshake, Antwortheader und schrittweisen Empfang des Antwortkörpers. Nach jedem Dateneingang wird der Timer automatisch zurückgesetzt; bei HTTP/2 werden stille, inaktive Verbindungen automatisch geschlossen und entfernt. `.read_timeout()` kann dies pro Anfrage überschreiben.
- `with_pool_cfg(PoolCfg)`: Obergrenzen für Idle-Verbindungen pro Site und global sowie Idle-Lebensdauer.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` oder `H2PriorKnowledge`.
- `with_max_redirect(u32)`: Standard 5; bei 0 werden Redirects nicht verfolgt.
- `with_resolver(Resolver)`: Ersetzt den standardmäßigen DNS-Resolver (der standardmäßig über `load_system_cfg` die DNS-Konfiguration des Systems lädt).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: Ersetzt die für Leerlaufzeitstempel verwendete Uhr und ändert den Uhrenparameter des Builders auf `C2`; in deterministischen Tests wird ein simulierter Treiber übergeben.
- `with_tls_cfg(ClientConfig)`: Verwendet die vom Aufrufer erstellte vollständige rustls-Konfiguration (und ersetzt damit die integrierten Rootzertifikate); beim Erstellen werden `alpn_protocols` weiterhin überschrieben und die Extraktion von Verkehrsschlüsseln aktiviert.
- `with_root_cert(der)`: Fügt den integrierten Mozilla-Rootzertifikaten (`webpki-roots`) ein weiteres vertrauenswürdiges DER-Zertifikat hinzu.

Standardmäßig sind die integrierten Mozilla-Rootzertifikate (`webpki-roots`) aktiviert, sodass häufige HTTPS-Websites ohne zusätzliche Konfiguration direkt angefragt werden können. Für selbstsignierte Zertifikate oder private CAs kann `.with_root_cert(der)` aufgerufen werden, um ein vertrauenswürdiges Zertifikat hinzuzufügen, oder die Konfiguration kann mit `.with_tls_cfg(cfg)` vollständig angepasst werden.

```rust
// Direkter Zugriff auf öffentliche HTTPS-Websites mit den integrierten Rootzertifikaten; für private CAs kann .with_root_cert(der) aufgerufen werden, um ein vertrauenswürdiges Zertifikat hinzuzufügen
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

`Client` stellt `get`, `post`, `put`, `delete`, `head`, `patch`, `options` sowie `request(method, url)` bereit. Die Methoden von `RequestBuilder<'a, D, C>` sind alle verkettbar; URL und Felder verwenden `Cow`, um Eingaben des Aufrufers zu übernehmen:

- `header(name, value)`: Fügt ein Feld hinzu; der Name wird einheitlich in Kleinbuchstaben umgewandelt. Name und Wert können als `&str` übergeben werden; bei höchstens acht Feldern werden sie inline gespeichert.
- `body_buf(impl IoBuf)`: Kopiert das sichtbare Präfix als In-Memory-Body.
- `body_local(LocalBuf)`: Übergibt den In-Memory-Body direkt ohne Kopie.
- `body_file(file, offset, len)`: Verwendet einen Dateiabschnitt als Request-Body.
- `timeout(Duration)`: Überschreibt den Timeout für diese Anfrage.
- `read_timeout(Duration)`: Überschreibt das Leerlauf-Timeout für das Lesen bei dieser Anfrage.
- `json_body(&T)`: Serialisiert den Body als JSON und setzt den Content-Type.
- `send()`: Sendet über die Default-Pipeline.
- `send_with(mid)`: Wickelt zusätzlich eine Middleware-Schicht um `Client::execute`.
- `into_request()`: Parst nur die URL und gibt `Request` zurück, für die eigene Service-Komposition.

`Response` stellt bereit:

- `status()`: Ein `StatusCode`, das mit `as_u16()` und `reason()` abgefragt werden kann; mit `is_success()` bzw. `is_bodyless()` lässt sich die Kategorie bestimmen.
- `header(name)`: Findet das erste Feld nach Name, case-insensitiv.
- `header_li()`: Gibt einen nullallozierenden Iterator zurück, der alle Felder in Zeilenreihenfolge durchläuft.
- `chunk_managed()`: Gibt den nächsten `LocalBuf`-Chunk zurück, am Ende `None`.
- `into_buf()`: Bündelt den verbleibenden Antwortkörper in einem `LocalBuf`. Da der Standard-Client den vollständigen Antwortkörper bereits hält, gibt `into_buf()` den Puffer synchron zurück und kapselt ihn nicht mehr in einem `Result`.
- `json::<T>()`: Dekodiert den restlichen Antwortkörper als JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: Liest das Leerlauf-Timeout für den nachfolgenden Empfang des Antwortkörpers oder passt es dynamisch an.

Die Typen für Anfragekörper, Methode, Statuscode bzw. Headerpaar sind `Body`, `Method`, `StatusCode` und `HeaderPair`. `Method` und `StatusCode` stammen aus `hio_http_base::vocab` und werden gemeinsam mit dem Server verwendet. Erweiterte Methoden werden mit `custom_method(name)` gemäß der Token-Syntax von RFC 9110 validiert; dabei werden eine Methodenvariante und das ursprüngliche Token zurückgegeben. `method(name)` im Builder ersetzt die Methode direkt.

## Middleware

Middleware basiert auf `AsyncFn`: Ein Service ist eine beliebige `AsyncFn(Request) -> Result<Response>`, eine Middleware ist `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` kombiniert beide, `Middleware` kapselt das Ergebnis weiter; die gesamte Kette enthält keine dynamische Dispatch.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware, die Konfiguration speichern müssen, implementieren `Mid`: Die `run`-Methode nimmt den internen Service als generischen Parameter, sodass Hilfsmethoden keinen konkreten Service-Typ benennen müssen – es bleibt vollständig monomorph.

- `retry_mid(RetryCfg)`: Wiederholt nur idempotente Methoden; standardmäßig werden zwei Wiederholungsversuche unternommen. `RetryCfg` unterstützt `with_max_retry`, `with_delay` und `with_backoff`. Integrierte Bedingungen decken `UnexpectedEof`, Verbindungsresets, abgebrochene Verbindungen und Timeouts ab. Anfragen mit nicht wiederverwendbarem Antwortkörper (z. B. geöffnete Dateien) werden nicht wiederholt.
- `timeout_mid(Duration)`: Timeout pro Einzelversuch; bei Ablauf wird `ReqError::Timeout` zurückgegeben.
- `header_mid(name, value)`: Injiziert das Feld, falls es fehlt.
- `bearer_auth_mid(token)`: Injiziert `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` nimmt eine rohe `AsyncFn`-Middleware entgegen, `Middleware::with_mid` einen `Mid`-Constructor; beide können abwechselnd chainable kombiniert werden.

## Thread-lokaler Default-Client

`install_default_client(client)` installiert einen konkreten Client für den aktuellen Thread, `clear_default_client()` entfernt ihn. Danach können Free-Functions direkt aufgerufen werden, ohne einen Client explizit zu halten:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Zu den freien Funktionen gehören `get`, `post`, `put`, `delete`, `head`, `patch`, `options` und `request(method, url)`. Sie geben einen `DefaultRequestBuilder` zurück, der nach dem Absenden eine `DefaultResponse` liefert. Der Standard-Slot wird mit `thread_local! { LazyCell<RefCell<Option<...>>> }` gespeichert und belegt ohne Verwendung keinen Speicher.

Dieser Komfortpfad erfordert Typerasure des konkreten Drivers, daher wird pro Aufruf ein lokales Future geboxt; der typisierte `Client` und die gesamte Middleware-Pipeline bleiben Boxing-frei. Ohne installierten Client gibt das Senden `ReqError::NoDefaultClient` zurück.

## Verbindungs-Wiederverwendung und Protokollverhandlung

HTTP/1.1-Verbindungen werden pro Website im `ConnPool` abgelegt. Sobald der Antwortkörper vollständig geleert und `keep-alive` aktiv ist, wird die Verbindung mit `mark_reusable` in den Pool zurückgegeben. Enthält der Anfrageheader `Connection: close`, wird die Verbindung nicht in den Pool zurückgegeben, selbst wenn die Antwort eine persistente Verbindung deklariert; stattdessen wird sie vorzeitig verworfen. Verbindungen, die aufgrund von Protokollfehlern oder Timeouts abgebrochen werden, werden direkt geschlossen. Ein 1-Hz-Reinigungs-Hook auf dem Executor bereinigt abgelaufene, freie Verbindungen. `Client::idle_conn_cnt()` und `idle_site_cnt()` ermöglichen die Überwachung des Pool-Status; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` und `driver` sind weitere Beobachtungspunkte.

HTTP/2-Verbindungen werden pro Site in einer Single-Core-Mapping-Struktur gespeichert; mehrere Anfragen über dieselbe Verbindung besitzen jeweils einen eigenständigen `H2Stream`. Nach dem Erhalt von `GOAWAY`, einem Übertragungsfehler oder dem Schließen der Verbindung wird diese bei der nächsten Suche entfernt und bei Bedarf neu angelegt. Das Mapping ist mit einer Obergrenze pro Site versehen; wird sie überschritten, werden zunächst nicht verfügbare Verbindungen verdrängt. Die Anzahl der parallelen Streams wird gemäß RFC 9113 §5.1.2 über registrierte Streams ermittelt: Lokale Streams, die bereits `END_STREAM` gesendet haben, gelten weiterhin als half-closed und belegen das Kontingent der Gegenstelle, bis auch die Antwortseite den Stream beendet. Zwischenantworten mit `1xx` werden verworfen und nicht in die Parallelobergrenze einbezogen; sowohl `1xx` mit `END_STREAM` als auch mehr als acht `1xx`-Antworten führen über einen Stream-Fehler zu einer Reset-Aktion. `te` wird nur weitergeleitet, wenn der Wert `trailers` lautet; übrige verbindungsbezogene Felder werden nicht auf der Leitung gesendet. Verspätete `DATA`-Nachrichten auf bereits geschlossenen Streams werden weiterhin dem Verbindungsfenster zugerechnet. Ihr Kontingent wird wie im normalen Empfangspfad in halbfenstergroßen Chargen zurückgegeben, sodass `WINDOW_UPDATE` nicht pro Frame aufbläht.

Bei der Protokollauswahl:

- Klartext mit `H2PriorKnowledge`: `TcpStream` direkt aufspalten und HTTP/2 Prior-Knowledge senden.
- Klartext mit anderer Policy: HTTP/1.1 verwenden.
- TLS: Nach dem Handshake wird ALPN ausgelesen. Wird `h2` ausgehandelt, wird der TLS-Stream aufgeteilt und in den HTTP/2-Modus gewechselt. Handelt `H2PriorKnowledge` kein `h2` aus, wird direkt ein Protokollfehler zurückgegeben; andere Strategien fallen auf HTTP/1.1 zurück.

Ist der URL-Host ein IPv4- oder IPv6-Literal, wird direkt verbunden ohne DNS-Abfrage; andere Hosts werden gemäß RFC 8305 (Happy Eyeballs v2) behandelt: parallele AAAA- und A-Abfragen, familienweises Interleaving, alle 250 ms nächste Verbindung aufbauen; der erste erfolgreiche Versuch gewinnt und die übrigen werden abgebrochen. Ein Fehlschlag oder leeres Ergebnis einer Familie blockiert die andere nicht.

Redirects werden standardmäßig maximal 5 Hops verfolgt; unterstützt werden 301, 302, 303, 307, 308. Nicht-idempotente Anfragen bei 303 und 301/302 werden zu `GET` umgestellt und der Request-Body verworfen, gleichzeitig werden die Felder gelöscht, die den Body beschreiben; 307/308 erhalten die Methode und einen wiederspielbaren Body, ist das nicht möglich, wird die Antwort unverändert zurückgegeben. Relative `Location`-Werte werden gemäß RFC 3986 gemergt, reine Fragment-Referenzen wie `#fragment` behalten aktuellen Pfad und Query-String; bei Cross-Origin-Hops werden `authorization`, `cookie`, `proxy-authorization` und das alte `host`-Feld entfernt. Bei aufgebrauchter Hops-Zahl wird `ReqError::TooManyRedirect` zurückgegeben; `with_max_redirect` auf 0 gesetzt deaktiviert die Weiterverfolgung und gibt direkt die `3xx`-Antwort zurück.

## Dateistruktur

- `src/client/`: Client, Builder, Anfragen und Antworten, Standard-Client sowie Protokollverteilung. Nach Aufgabenbereichen unterteilt in `mod.rs` (Client-Kern und Protokollverteilung), `builder.rs` (Client-Richtlinien und TLS-Konfiguration), `h2_pool.rs` (Multiplexing-Verbindungstabelle und Bereinigung freier Verbindungen), `request.rs` (Anfragemodell und Builder), `response.rs` (Antwort-Header und gestreamte Antwortkörper), `conn.rs` (Übertragung und Verbindungsmiete), `redirect.rs` (Wiederholung von Weiterleitungen) sowie `default.rs` (thread-lokaler Standard-Client).
- `src/mid.rs`: `AsyncFn`-Middleware, `Next`, `pipe`, `Middleware` sowie Retry, Timeout und Header-Injektion.
- `src/auth.rs`: URL-Parsing und 24-Byte-Inline-Authority.
- `src/pool/`: Freie Verbindungspools und Rückgabehooks, gesteuert nach Host und Gesamtanzahl. Unterteilt in `mod.rs` (Richtlinien), `inner.rs` (Host-Tabelle und LRU-Heap), `lease.rs` (Pool-Handles und Mietzeiten) sowie `reclaim.rs` (Rückgabehooks).
- `src/h1/`: HTTP/1.1-Headeransichten, Chunked-Leseoperationen und Anfragekodierung. Unterteilt in `scan.rs`, `head.rs`, `conn.rs` und `encode.rs`; die allgemeine Grammatik und das Lese-Fenster stammen von `hio_http1`, wobei `scan.rs` lediglich eine dünne, speziell für HTTP/1.1 angepasste Kapselung beibehält.
- `src/h2/`: HTTP/2-Client-Multiplexing, bidirektionale Flusskontrolle, Stream-Zustandsautomaten und Verbindungseinstiege. Unterteilt in `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs` und `stream.rs`; die Frame-Kodierung und -Dekodierung sowie die Konstanten stammen von `hio_h2::frame`.
- `src/error.rs`: Unified `ReqError`, Abhängigkeitsfehler werden transparent weitergereicht.
- `tests/client.rs`: End-to-End-Fallbeispiele für HTTP/1.1, HTTP/2, Datei-Upload, Redirects, JSON, Middleware, Default-Client und TLS.
- `tests/read_timeout.rs`: Testfälle für Leerlauf-Timeouts beim Lesen, Rücksetzung langsamer Streams, Kürzung großer Antwortkörper, Erbe von Weiterleitungsparametern sowie Beseitigung verwaister HTTP/2-Multiplexing-Verbindungen.
- `tests/h1.rs`: Testfälle zum Scannen von HTTP/1.1-Nachrichten und zum Parsen von Headern.
- `tests/h2.rs`: HPACK-Codecs, Frame-Zustandsmaschine, Flow-Kontrolle, Cancel- und Wakeup-Regressionstests.
- `tests/pool.rs`: Testfälle für Mietzeiten im Verbindungspool, Host-Obergrenzen und Rückgabevorgänge.
- `tests/miri_mem.rs`: Cancel, Partial-Packet-Retry, Hundert-Stream-Cancel, Recycling-Nullausgleich und Tausend-Verbindungen-Dichte-Audit.

## Tests

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Der Simulationsanteil von `tests/miri_mem.rs` läuft unter Miris Tree Borrows und strikter Provenance-Prüfung; der echte Loopback-Anteil baut auf Linux und macOS eintausend Keep-Alive-Verbindungen auf, gibt `ktls_cnt`, `user_tls_size`, `rss_delta_kb` und `kb_per_conn` aus und verifiziert, dass die Descriptor-Anzahl zum Ausgangspunkt zurückkehrt. Unter Linux mit aktiviertem `ktls` und geladenem `tls`-Kernelmodul sollte `ktls_cnt` bei 1000 und `user_tls_size` bei 0 liegen; andernfalls fällt das System auf User-Space-TLS zurück, mit einem Speicherverbrauch unter 2 KB pro Verbindung.

## Detaillierte Leistungsbewertung

${ ./bench/detail.md }
