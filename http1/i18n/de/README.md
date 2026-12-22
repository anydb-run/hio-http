[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Englisch](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Vereinfachtes Chinesisch](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Gemeinsames HTTP/1.1-Byte-Ebenen-Framing für hio-Client und -Server.

Beide Richtungen parsen dasselbe Zeilenformat, weshalb der sicherheitskritische Parsing-Kernel nur einmal vorgehalten wird: Aufteilung von Feldzeilen, Vorlesefenster, Chunked-Übertragungsdekodierung sowie Zusammenlegung von Verbindungs- und Framing-Feldern. Die Token-Tabelle und das Scannen von Steuerbytes gemäß RFC 9110 stammen aus [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) und werden gemeinsam mit HTTP/2 und HTTP/3 verwendet. Jede Protokollschicht behält lediglich ihre eigene Startzeile, ihre Richtungsstrategie und ihre Fehlerzuordnung.

## Kerneigenschaften

- Das gemeinsame Scannen von Steuerbytes prüft pro Maschinenwort acht Bytes auf einmal; die Token-Tabelle wird zur Kompilierzeit generiert.
- Feldnamen und Feldwerte sind jeweils Bytebereiche im Lesefenster; bei der Aufteilung von Feldern werden keine Inhalte kopiert.
- Das Lesefenster rückt lediglich die bereits verbrauchte Position vor, ohne Bytes zu verschieben; vollständige Header werden direkt als Zero-Copy-Ansichten desselben Blocks aufgeteilt.
- Der einzige inkrementelle Header-Scanner verwaltet den Zeilenzeiger, die Erkennung von CRLF und leeren Zeilen, die Feldanzahl sowie zwei Obergrenzen; Client und Server stellen lediglich die Startzeile, die Richtungsstrategie und die Fehlerkonstruktion bereit.
- Die Zusammenlegung der Felder `Connection`, `Content-Length` und `Transfer-Encoding` wird in diesem Crate nur einmal implementiert; beide Seiten wählen lediglich Strategien für wiederholte Längen und unbekannte Codierungen.
- Der Chunked-Dekoder speichert nur den Zustandsautomaten; Lesefenster, Übertragung und Timeouts werden von der Verbindung bereitgestellt.
- Ein einziger Fehlertyp unterscheidet Smuggling, Protokoll-, Feld- und Grenzwertfehler, EOF, Timeouts sowie Übertragungsfehler; beide Seiten ordnen diese jeweils ihren eigenen Fehlern zu.
- Abhängigkeiten bestehen ausschließlich zu `hio_buf`, `hio_exec` und `hio_trait`; es erfolgt keine Bindung an eine bestimmte Übertragung oder einen Event-Loop.

## Verwendung

Aufteilung einer Zeile in Felder:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name und field.val leihen sich die Eingabebytes.
```

Header von einer beliebigen `AsyncReadRent`-Übertragung lesen und anschließend den Chunked-Body lesen:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Das Lesefenster kontinuierlich füllen, bis es den vollständigen Header enthält, und den Header anschließend extrahieren.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Die Bytes an den Aufrufer übergeben und danach verbrauchen.
  body.consume(cnt);
}
```

## Schnittstellen

- Grammatik: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Bereiche: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Framing-Zusammenlegung: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Lesefenster: `Recv`.
- Header-Scanning: `HeadScan`, `HeadLine`.
- Body: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Fehler: `FrameErr`, `TXT_BARE_LF` sowie die von Client und Server gemeinsam genutzten `text`-Texte.
