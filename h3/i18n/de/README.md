# hio_h3

HTTP/3 und QPACK, implementiert auf Basis der Transportschicht von [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Das Crate implementiert die Frames, den Kontrollstrom und die bidirektionalen Anfrageströme gemäß RFC 9114 sowie die statische Tabelle und die für alle Anfragen innerhalb derselben Verbindung gemeinsam genutzte, begrenzte dynamische Tabelle von QPACK gemäß RFC 9204. Jede Verbindung belegt genau eine QUIC-Verbindung; alle Ströme verbleiben auf dem zugeordneten Kern. Auf dem Anfrageweg gibt es weder `Arc`, Sperren noch `dyn`-Objekte oder geboxte Futures.

## Leistungsbewertung

Ein Ende-zu-Ende-Vergleich wird über den Dual-Stack-Server von [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) durchgeführt. Die Tests laufen lokal; alle im Terminal angezeigten Werte sind gemessene Messwerte:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Kernmerkmale

- Implementiert die Frames `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` und `MAX_PUSH_ID` aus RFC 9114.
- Das erste Frame des Kontrollstroms muss `SETTINGS` sein; doppelte einseitige Schlüsselströme werden abgelehnt, und neue Anfragen werden anhand der Stream-ID in `GOAWAY` abgelehnt.
- Der Client deklariert niemals `MAX_PUSH_ID`. Erhält er ein `PUSH_PROMISE` oder einen Push-Stream, wird die Verbindung mit `H3_ID_ERROR` geschlossen; der Server lehnt ein erhaltenes `PUSH_PROMISE` mit `H3_FRAME_UNEXPECTED` ab.
- Unbekannte Frametypen, GREASE-Frametypen und unbekannte Einstellungswerte werden sicher ignoriert; für von HTTP/2 reservierte Frame-Nummern wird `H3_FRAME_UNEXPECTED` zurückgegeben.
- QPACK umfasst die statische Tabelle, Präfix-Ganzzahlen, die über [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) gemeinsam genutzten Huffman-Zeichenketten, einseitige Ströme für Encoder und Decoder, Einfügungen in die dynamische Tabelle, Kopierungen, zirkuläre Verdrängung, Segmentbestätigungen, Stromabbruch sowie die Inkrementierung der Einfügezahl. Längere Feldnamen und -werte, die nicht Huffman-kodiert sind, verweisen direkt auf den Puffer des HEADERS-Frames, sodass keine zeilenweisen Feldkopien mehr erfolgen.
- Solang die für ein Feldsegment erforderliche Einfügezahl noch nicht erreicht ist, wird auf den Encoder-Stream des Gegenübers gewartet. Sobald der Eintrag eintrifft, erfolgt die sofortige Dekodierung, wobei die bereits deklarierte Obergrenze für blockierte Ströme eingehalten wird.
- Der Encoder schreitet den Zähler für empfangene Einfügungen mit der Segmentbestätigung voran und stellt das Einfügen in die dynamische Tabelle ein, sobald der Zähler plus das Fenster für dynamische Tabelleneinträge aufgebraucht ist; der Required Insert Count wird vom Gegenüber nicht als Rücklaufwert interpretiert.
- Die Verbindungsarten für Server und Client unterstützen Anfrage-Header, gestreamte Anfrageteile, Trailer, gestreamte Antworten und `GOAWAY`.
- Der Server analysiert die Anfrage-Header für jeden Anfragestream separat; langsame Anfrage-Header blockieren danach akzeptierte Ströme nicht.
- Werden unvollständig gelesene Anfrageteile oder Antwortteile verworfen, wird an das Gegenüber `STOP_SENDING` gesendet, wodurch die Strom- und Verbindungsflusskontingente freigegeben werden.
- `read_timeout` beschränkt lediglich die einseitige Strom-Handshake-Phase sowie jede einzelne Leseoperation eines Anfrag- oder Antwortstroms. Bereits etablierte Kontroll- und QPACK-Ströme können über längere Zeit still bleiben; daher handelt es sich nicht um eine Timeout-Einstellung für inaktive Verbindungen.
- `head_timeout` begrenzt die Gesamtzeit, die ein vollständiger Header vom Beginn des Lesens – einschließlich des Wartens auf das erste Byte – bis zur abgeschlossenen Felddekodierung benötigt. Darin ist auch das Warten bei QPACK-Blockierungen enthalten; langsame oder blockierte Header beanspruchen die Header-Aufgabe nicht dauerhaft. Das Body-Lesen unterliegt weiterhin nur `read_timeout`.
- Beim Schreiben einer Antwort wird während des Wartens auf den nächsten Block gleichzeitig auf `STOP_SENDING` des Gegenübers gelauscht. Wird der Strom abgebrochen, wird der Produzent sofort geweckt und beendet sich.
- Anfrage-Header werden gemäß RFC 9114 validiert: Feldnamen müssen kleingeschrieben sein, Feldwerte dürfen weder mit SP noch mit HTAB beginnen oder enden, Pseudo-Header müssen vor regulären Feldern stehen und dürfen nicht dupliziert werden, Hop-by-Hop-Felder sind verboten, und `content-length` wird geprüft.

## Verwendung

Ein vollständiges, lauffähiges Beispiel befindet sich in `examples/echo.rs`: Es startet einen selbstsignierten QUIC-Endpunkt, verarbeitet eine Anfrage und gibt die Antwort aus.

Nachdem der QUIC-Handshake auf der Serverseite abgeschlossen ist:

```rust
use hio_h3::{H3ConnCfg, H3ServerConn, ResponseHead};

let mut h3 = H3ServerConn::accept(conn, H3ConnCfg::default()).await?;
while let Some(req) = h3.accept_request().await? {
  let (head, mut body, writer) = req.into_part();
  let data = body.read_all(1 << 20).await?;
  writer
    .write_head(ResponseHead::new(200), false)
    .await?;
  writer.write_chunk(&data, true).await?;
}
```

Client:

```rust
use hio_h3::{H3ClientConn, H3ConnCfg, HeaderField, RequestHead};
use hio_buf::LocalBuf;

let h3 = H3ClientConn::connect(conn, H3ConnCfg::default()).await?;
let resp = h3
  .request(
    RequestHead {
      method: LocalBuf::from_static(b"POST"),
      scheme: Some(LocalBuf::from_static(b"https")),
      authority: Some(LocalBuf::from_static(b"localhost")),
      path: Some(LocalBuf::from_static(b"/echo")),
      field_li: vec![HeaderField::new(b"x-trace".to_vec(), b"demo".to_vec())],
      content_length: None,
    },
    b"hello",
  )
  .await?;
```

Die TLS-Konfiguration von QUIC muss `hio_h3::ALPN_H3` in `alpn_protocols` auflisten.

## Schnittstellen

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Die Einstellungen aus den `SETTINGS`-Frames des Gegenübers.
- `QpackEncoder` und `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` und `static_entry`: Die dynamische Tabelle sowie die statischen Einträge aus dem RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` und `validate_field`: Dekodierte Kopftypen und Feldsyntaxprüfung.
- `response_from_field` und `trailer_from_field`: analysieren den Response-Header-Abschnitt bzw. den Trailer-Abschnitt; jedes Feld wird nur einmal grammatisch gescannt, `content-length` wird im selben Scanvorgang ausgelesen.
- `Error`, `Result`, `code` und `ALPN_H3`: Fehlertypen und Protokollkonstanten.
