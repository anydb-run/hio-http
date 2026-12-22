# hio_srv

HTTP-Server von hio; standardmäßig bereitgestellt über HTTP/1.1, mit aktivierbaren HTTP/2- und HTTP/3-Features.

Anfragekopfzeilen werden in-place im Lesebereich analysiert; Routing und Middleware werden zur Compile-Zeit zu generischen Typen komponiert; Antworten unterstützen Pufferung und Streaming. Jede Verbindung bleibt auf dem Core, der sie akzeptiert hat; im Anfragepfad gibt es keine `Arc`, keine Sperren, keine `dyn`-Objekte und keine boxed Futures.

## Kernfunktionen

- Zero-Copy-Header-Analyse: Feldnamen und -werte sind Byte-Spans im Lesebereich und werden nicht in `String` kopiert; SIMD-Scans, RFC-9110-Token-Tabellen und Chunked-Decoding stammen aus `hio_http1` und teilen sich mit dem Client dieselbe sichere Kernimplementierung.
- Strenger Schutz vor Request Smuggling: Ablehnung von gleichzeitiger Verwendung von `Content-Length` und `Transfer-Encoding`, doppelten Längen, obs-fold und Steuerzeichen; Begrenzung der Header-Größe und -feldanzahl.
- Unterstützung leerrer Request-Bodies sowie `Content-Length`- und `Transfer-Encoding: chunked`-Request-Bodies; einheitliche Dekodierung in `LocalBuf`.
- `H1Conn` kann den Anfragekörper in ein `LocalBuf` laden oder ihn blockweise ausgeben; `Router`-Pfade sammeln den vollständigen Anfragekörper vor der Weitergabe zusammen, sodass die Handler immer den vollständigen Inhalt erhalten.
- Antworten unterstützen sowohl Puffern in einem Zug als auch blockweises Streaming; der Streaming-Sende-Handle ist `ChunkTx`.
- Standardmäßig ist die Antwortkomprimierung aktiviert (`zstd` > `br` > `gzip`). HTTP/1.1, HTTP/2 und HTTP/3 verwenden dieselbe Entscheidungslogik, teilen sich den Encoder pro Kern, fügen automatisch `Vary: Accept-Encoding` hinzu, schwächen starke `ETag`-Werte ab und geben gestreamte Antworten sofort aus.
- Standardmäßig werden Anforderungstexte mit `Content-Encoding` dekodiert. Dabei gelten sowohl ein Fenster von 8 MiB als auch `SrvCfg::max_body_len` als doppelte Obergrenze. Bei Fehlern werden entsprechend `415`, `413` oder `400` zurückgegeben.
- `StreamBody::deferred` und `ChunkTx::write_head` unterstützen das verzögerte Schreiben der Antwortköpfe; das synchrone `ChunkTx::release_head` dient `Drop`-Guardien, und beide ermöglichen auf höherer Ebene eine Header-Schreibbarriere.
- Schlägt das Schreiben in eine Verbindung fehl, wird der Kanal sofort geschlossen. Der Versand über `ChunkTx` schlägt dann ebenfalls fehl. `ChunkTx::closed` kann darauf warten, dass die schreibende Seite die Schließung meldet, damit anfragende Aufgaben rechtzeitig abgebrochen werden können.
- Über `StreamBody::on_done` und `Response::on_stream_done` können Callbacks für das Ende eines Streams registriert werden. Bei normalem Abschluss, Abbruch durch die Gegenseite oder Schreibfehlern erhalten sie den Endzustand, die bereits geschriebene Byteanzahl sowie `StreamOutcome`. Bei mehreren Registrierungen werden die Callbacks der Reihe nach verkettet ausgeführt.
- Der Server protokolliert über das Logziel `hio_srv::conn` Handshakes auf Verbindungsebene, Timeouts bei der Kopfzeilenanalyse sowie Protokoll-Frame-Fehler.
- Der generische `Router` unterstützt `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` und `layer`.
- Optionales `tls`-Feature, das den Server-Handshake auf Basis von `hio_tls` durchführt.
- Optionales `h2`-Feature, das einen HTTP/2-Server bereitstellt: HPACK, Multiplexing-Ströme, Flusskontrolle, `PRIORITY`-Parsing, `PING`, `RST_STREAM` und `GOAWAY`.
- Optionales `h3`-Feature, das auf Basis von `hio_quic` einen HTTP/3-Server bereitstellt: RFC-9114-Rahmen, RFC-9204-QPACK, Dual-Stack-Listen auf demselben Port für TCP und UDP sowie `Alt-Svc`-Entdeckung. Wenn dieses Feature deaktiviert ist, wird weder HTTP/3- noch QUIC-Code kompiliert.
- TLS-Verbindungen werden anhand von ALPN zugewiesen; Klartext-Verbindungen prüfen zunächst die h2c-Verbindungspreface, und HTTP/1.1-Anfragen können dem HTTP/1.1-Parser übergeben werden, ohne auf die Preface warten zu müssen.
- HTTP/2-Streaming-Antworten nutzen weiterhin `ChunkTx` und die verzögerte Header-Barriere mit Flusskontroll-Backpressure; wenn die Gegenparty den Stream zurücksetzt, wird die Anwendung sofort abgebrochen.
- Geordnetes Herunterfahren über den Ctrl+C/SIGTERM-Latch, der von `hio_signal::ShutdownFlag` und `watch_ctrl_c` bereitgestellt wird; dabei wird auf das Ende in Bearbeitung befindlicher Verbindungen innerhalb des Drain-Fensters gewartet.

## Verwendung

Die folgenden Beispiele entsprechen `examples/hello.rs`.

```rust
use hio::{Runtime, rt::current_net_core, signal::ShutdownFlag};
use hio_srv::{Response, Router, Server};

fn main() -> hio::IoResult<()> {
  let rt = Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { Response::ok("hello") })
      .get("/health", || async { Response::ok("ok") });
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .with_shutdown_flag(ShutdownFlag::new())
      .serve(app)
      .await
  })
}
```

Dieses Crate stellt ausschließlich die explizit auf Empfang gesteuerten `Server::on` und `Server::with_listener` bereit. Die impliziten `bind` und `with_ctrl_c` für die aktuelle Runtime werden von der Fassade [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md) bereitgestellt, um eine umgekehrte Abhängigkeit des Protokollpakets von der Fassade zu vermeiden.

## Schnittstelle

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; QUIC-Endpunkt- und QPACK-Tabelle-Parameter für `serve_h3`; Verbindungsgrenzen und Timeouts werden einheitlich aus `SrvCfg` übernommen.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; wird über `SrvCfg::with_compress` installiert.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; eine Komprimierungsstratenschicht auf Routenebene, die die Komprimierungskonfiguration für einen Teilbaum überschreiben oder einen statischen `CodecStack` aus benutzerdefinierten `Codec`-Instanzen anhängen kann.
- `StreamBody`, `ChunkTx` und Abschluss-Callbacks: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; vor dem verzögerten Senden der Kopfzeilen können weiterhin `header`, `set_cookie` und `set_status` aufgerufen werden. Am Ende des Streams werden `StreamDone` und `StreamOutcome` an den Callback übergeben.
- `Layer` und `Service`: Middleware-Vertrag, der den inneren Service per Wert umschließt.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: Obergrenzen für Anforderungskopfzeilen und -körper, Keep-Alive, Lese-Timeout pro Vorgang, Gesamtbudget für Kopfzeilen, Entleerungsfenster, `with_max_stream_limit` und `with_compress`; `with_head_timeout` legt das Gesamtbudget `head_timeout` fest, das TLS-Handshakes, die Klartext-Erkennung von HTTP/2, das Preface nach dem Handshake sowie die Zeit vom ersten Kopfzeilenbyte bis zur vollständigen Anforderungskopfzeile begrenzt. Auch eine einzelne Anforderungskopfzeile bei HTTP/3 unterliegt diesem Budget. Bei bereits etablierten Verbindungen wird die Leerlaufzeit für Keep-Alive weiterhin nur durch `read_timeout` begrenzt.
## Dateistruktur

- `src/server.rs`: `Server`-Bindung, Listen, geordnetes Herunterfahren und Protokollverteilung.
- `src/router.rs`, `src/layer.rs`: Generisches Routing, Methodeneinordnung und Middleware-Schichten.
- Gemeinsame Typen wie Request-Kontext, Request-Body und HTTP-Versionen.
- `src/compress.rs`, `src/compress_layer.rs`: Komprimierungsentscheidungen, Encoder-Pool und Stratenschicht auf Routenebene.
- Gebufferte Antworten, `StreamBody`, `ChunkTx` und die Header-Schreib-Barriere.
- HTTP/1.1-Verbindungen und Header-Ansichten; Frame-Grammatik, Feldaufteilung und chunked-Decoding stammen aus `hio_http1`, `scan.rs` behält nur die serverseitige Spezialisierung bei.
- HTTP/2-Verbindungen und Stream-Tabellen; `conn/` ist nach_dispatch, Frames, Lebenszyklus, Pump und Zustand aufgeteilt.
- HTTP/3-Header-Ansichten und Write-Coroutinen.

## Komprimierung

Das Feature `compress` ist standardmäßig aktiviert. Für jede Antwort wird anhand von `Accept-Encoding` eine der vom Server bevorzugten Kodierungen `zstd`, `br` oder `gzip` ausgehandelt. Antworten unterhalb von `min_len`, bereits kodierte Antworten, Bereichsanforderungen, Medienformate, die selbst bereits komprimiert sind, sowie Antworten mit dem Markierer `no_compress` bleiben unkomprimiert. Sobald eine Antwort in die Inhaltsverhandlung einbezogen wird – also nicht deaktiviert ist, die Präferenzliste nicht leer ist, `min_len` erreicht ist und Status sowie Medienformat kodierbar sind –, wird `Vary: Accept-Encoding` hinzugefügt, unabhängig davon, ob die Anfrage eine unterstützte Kodierung angegeben hat oder ob diese tatsächlich zum Einsatz kommt. Antworten unterhalb von `min_len`, nicht kodierbare Medienformate, `no_compress` und `disabled()` setzen dieses Feld nicht. Bei der tatsächlichen Komprimierung werden starke `ETag`-Werte abgeschwächt.

`CompressLayer` ändert nur die Strategie eines Teilbaums: `CompressCfg::disabled()` deaktiviert die Komprimierung und unterdrückt zudem `Vary: Accept-Encoding`. `min_len`, `pref_li` und die Kodierungsparameter überschreiben die Serverkonfiguration. `with_stack` hängt einen benutzerdefinierten `CodecStack` an, der die entsprechende Kodierung aushandelt und sowohl gepufferte als auch gestreamte Antworten selbst kodiert. Gleichzeitig werden starke `ETag`-Werte abgeschwächt und die Antwort entsprechend markiert. Erkennt die Ausgabepipeline bereits eine Kodierung, wird eine erneute Komprimierung übersprungen. Akzeptiert der Client die Kodierung nicht und bleibt die Antwort unkomprimiert, wird dennoch `Vary: Accept-Encoding` gesetzt. Verzögerte Kopfzeilen können vor ihrer Freigabe weiterhin modifiziert werden; daher werden sie von benutzerdefinierten Kodierungen transparent weitergeleitet: Es werden weder `Content-Encoding` noch `Vary` gesetzt und auch `ETag` wird nicht abgeschwächt.

Gepufferte Antworten werden als ganzer Block komprimiert. Ist die komprimierte Version nicht kleiner, wird der Originalinhalt wiederhergestellt. Bei gestreamten Antworten wird nach jedem empfangenen Block der Kanal geleert, der Encoder entleert und die Daten sofort ausgegeben; kleine Teilblöcke müssen nicht warten, bis der interne Puffer gefüllt ist. Bei Streams mit verzögerten Kopfzeilen werden alle Daten zusammengefasst, sobald die sendende Seite vollständig geschlossen ist, und ein präziser `Content-Length`-Wert wird ausgegeben.

Anforderungstexte mit `Content-Encoding` werden vor dem Aufruf von `Ctx::body()` dekodiert. Es werden höchstens zwei Kodierungsschichten akzeptiert und in umgekehrter Reihenfolge dekodiert. Das deklarierte Fenster darf 8 MiB nicht überschreiten, und die Dekodierungsausgabe darf `SrvCfg::max_body_len` nicht überschreiten. Unbekannte oder zu stark verschachtelte Kodierungen führen zu `415`, eine Überschreitung der Obergrenze beim Entfalten zu `413` und beschädigte Frames zu `400`. Bei HTTP/1.1 wird die Verbindung nach einem Fehler geschlossen; bei HTTP/2 und HTTP/3 wird nur der aktuelle Stream zurückgesetzt.

## TLS

Wenn das `tls`-Feature aktiviert ist, wird `hio_tls::TlsAcceptor` an `Server::with_tls` übergeben. Ohne Aktivierung werden keine TLS-Abhängigkeiten eingeführt.

## HTTP/2

Das `h2`-Feature aktivieren. Der Standard-Build enthält weiterhin nur HTTP/1.1; ohne Aktivierung werden keine zusätzlichen Abhängigkeiten hinzugefügt.

TLS-Verbindungen werden über ALPN verteilt: Die Aushandlung von `h2` führt in eine HTTP/2-Verbindung, `http/1.1` oder keine protokoll-Aushandlung in HTTP/1.1, andere Protokolle werden sofort geschlossen. Der Server erklärt seine unterstützte Protokollliste über eine eingebaute Konstante:

```rust
// Die rustls-Serverkonfiguration listet die von diesem Dienst unterstützten ALPN-Protokolle.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Klar-text-Verbindungen prüfen die HTTP/2-Verbindungspräambel Byte für Byte und stoppen beim ersten Nichtübereinstimmung, sodass kurze HTTP/1.1-Anfragen ohne Warten auf weitere Bytes an den HTTP/1.1-Parser übergeben werden; während der Erkennung gelesene Bytes werden diesem Parser unverändert zurückgespielt.

Handler-Funktionen lesen `Version::Http2` in HTTP/2-Anfragen und setzen dieselben `Ctx`, `Router`, `Response`, `StreamBody` und `ChunkTx` weiter ein. Gebufferte Antworten werden als ein `HEADERS`-Frame und an Flow-Control gebundene `DATA`-Frames kodiert; Streaming-Antworten respektieren vor dem Senden der Headers die verzögerte Header-Barriere und teilen anschließend jedes Datenblock anhand der Gegenstellen-Frame-Größe sowie der zweistufigen Sendefenster (Verbindung und Stream) auf. Sendet die Gegenseite `RST_STREAM`, wird der Stream sofort abgebrochen und der nächste `ChunkTx::send` auf der Anwendungseebene liefert `StreamClosed`. `SrvCfg::with_max_stream_limit` legt das nach außen gemeldete Limit für parallele Streams fest.

Beim Herunterfahren sendet die Verbindung ein `GOAWAY` mit der ersten abgelehnten Stream-ID, lehnt neue Streams ab und wartet auf den Abschluss bereits akzeptierter Streams; die Verbindung wird geschlossen, wenn die Stream-Tabelle leer ist oder das Drain-Fenster abläuft.

## HTTP/3

Das Aktivieren des `h3`-Features integriert den QUIC-Transport und den HTTP/3-Protokoll-Stack; ohne Aktivierung enthält der Build keinen HTTP/3- oder QUIC-Code.

`Server::serve_h3` bindet einen UDP-Socket auf derselben Adresse wie der TCP-Listener und steuert beide Transporte gleichzeitig. HTTP/1.1- und HTTP/2-Verbindungen laufen über TCP, QUIC-Verbindungen über UDP und werden in HTTP/3-Request-Streams umgewandelt. Beide Transporte teilen sich denselben `Router`, denselben Shutdown-Schalter sowie dieselben `Ctx`, `Response`, `StreamBody` und `ChunkTx`: Handler-Funktionen lesen `Version::Http3`, das übrige Verhalten ist identisch mit HTTP/1.1 und HTTP/2. Verzögerte Response-Header und Streaming-Response-Body folgen denselben Header-Schreib-Barriere- und Abbruch-Regeln.

Endet ein beliebiger Loop, stoppt `serve_h3` die übrigen Transporte und liefert den Fehler, der das Beenden verursacht hat. Normales Herunterfahren und abgeschlossener QUIC-Drain liefern `Ok`.

Die TLS-Konfiguration für QUIC muss `hio_h3::ALPN_H3` auflisten. Hat ein Client den Endpunkt über `Alt-Svc` erfahren, verbindet er denselben Port über UDP.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` und `Response::with_alt_svc` fügen HTTP/1.1-, HTTP/2- und HTTP/3-Antworten `Alt-Svc: h3=":PORT"; ma=86400` hinzu. Existiert bereits ein `alt-svc`-Feld, bleibt der ursprüngliche Wert erhalten; ein Port von 0 wird ignoriert. Wenn ein Reverse-Proxy QUIC terminiert, wird einfach der eigene Port des Proxys übergeben.

Sendet ein Client `STOP_SENDING` auf einem Response-Stream, wird die HTTP/3-Write-Coroutine sofort aufgeweckt. Die Write-Coroutine verwirft den Response-Body-Empfänger, der nächste `ChunkTx::send` auf der Anwendungseebene liefert umgehend `StreamClosed`, sodass Streaming-RPC-Generatoren nicht auf eine Anfrage warten müssen, die nie abgeschlossen wird.

Während eines Hot-Restarts enthält die vom Server ausgestellte DCID eine Generation und eine Kern-Nummer. Das eBPF-`SK_REUSEPORT`-Programm leitet Short-Header-Pakete der alten Generation an den Socket zurück, der den zugehörigen Schlüssel hält; neue Initial-Pakete folgen der aktuellen Generation. Wird der Shutdown-Schalter ausgelöst, sendet der alte Endpunkt ein `GOAWAY` mit der ersten abgelehnten Stream-ID, lehnt neue Anfragen ab, bedient alle akzeptierten Streams weiter und beendet sich nach dem vollständigen Drain des Endpunkts.
