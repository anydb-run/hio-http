[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Vereinfachtes Chinesisch](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Die gemeinsamen HTTP/2-Primitiven für Client und Server von hio.

Sie bündeln die Teile, die auf beiden Seiten übereinstimmen müssen: RFC 7541 HPACK, RFC 9113 Frame-Codierung und -Decodierung sowie das generationsbasierte Broadcast-Gate auf einer einzelnen CPU. Für Puffer wird einheitlich `hio_buf::LocalBuf` verwendet; geparste Felder und Frame-Payloads verweisen direkt auf das Lese-Fenster der Übertragung, ohne dass Kopien erstellt werden. Die Module sind voneinander unabhängig, sodass Aufrufer nur die benötigten Teile einbinden.

## Kerneigenschaften

- Die statische HPACK-Tabelle wird zur Kompilierzeit generiert. Häufig verwendete Felder benötigen lediglich einen einmaligen Tabellensuchvorgang, ohne Scannen oder Allokation.
- Die Huffman-Tabelle stammt aus `hio_http_base`; beim Decodieren löst eine 12-Bit-Schnelltabelle auf einmal ein bis zwei Symbole auf, während lange Codes auf die normative bitweise Decodierung zurückgreifen. Füllbits, eingebettete EOS sowie die Obergrenze für die Dekompression werden überprüft.
- Bei der dynamischen Tabelle werden die Eintragsbytes in einem einzigen `LocalBufMut` zusammengefasst; lediglich für die Deskriptoren wird ein Ringindex verwaltet. Die Hash-Kette der Namen ermöglicht sowohl exakte Übereinstimmungen als auch Abfragen nur nach Namen mit jeweils nur einem Durchlauf.
- Auch wenn der vom Aufrufer gesetzte Grenzwert überschritten wird, verarbeitet der Decoder den gesamten Header-Block vollständig, um die gemeinsame dynamische Tabelle mit der Gegenseite synchron zu halten; bei einer Überschreitung schlägt lediglich der betreffende Stream fehl.
- Der Frame-Leser verwendet dasselbe Lese-Fenster erneut. Vollständige Frames werden direkt in Fensteransichten zerlegt; kleine Frames erhöhen weder die Anzahl der Lesevorgänge noch erfordern sie separate Allokationen.
- Das generationsbasierte Broadcast-Gate verwendet `Cell<u64>`, um die Generation zu erfassen. Wartende ersetzen zunächst die Generation und registrieren sich anschließend; zwischen der Prüfung und der Registrierung eingetretene Zustandsänderungen führen nicht zum Verlust von Aufwecksignalen.
- Jeder Wartevorgang hält einen eigenen Knoten; mehrere Wartende, die denselben Task-Aufwecker teilen, wecken oder stornieren einander nicht.
- Es werden lediglich `hio_buf`, `hio_sync` und `hio_trait` benötigt, ohne Bindung an eine bestimmte Übertragung oder einen Event-Loop.

## Verwendung

Die drei Module können einzeln eingebunden werden. Einen Frame lesen:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx ist eine beliebige AsyncReadRent-Übertragung.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id und frame.payload
}
```

Den Request-Header-Block decodieren:

```rust
use hio_h2::hpack::HpackDecoder;

// raw ist der vollständige Header-Block als LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size entspricht der in RFC 9113 6.5.2 genannten header list size.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name und field.val sind LocalBuf-Ansichten.
  }
}
```

Ein Feld codieren:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Auf eine Änderung des gemeinsamen Zustands warten:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Schnittstellen

- `frame`: `Frame` und `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame` sowie Konstanten für Frametypen, Flags, Fehlercodes, Setting-Identifikatoren und Größen.
- `head`: `PendingHead`, `HeadFragErr` und `MAX_EMPTY_FRAG` – inkrementelles Zusammenfügen von Header-Blöcken über `CONTINUATION`-Frames hinweg gemäß Byte-Limit und Budget für leere Frames.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` und `ENTRY_OVERHEAD`; die Nachlaufsegment-Prüfung `trailer_ok` sowie Huffman-Encoding und -Decoding werden von `hio_http_base` erneut exportiert: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` und `wait`.
- `mux`: Die für Client und Server gemeinsame Zustandsmaschine für Verbindungsmultiplexing (`conn::{Conn, Slot, Role, Fail}`), das Empfangsfenster und die Flow-Control-Credits (`flow::{ConnFlow, StreamFlow}`), der Raum für Stream-Identifikatoren (`id::StreamId`), die Warteschlange für ausgehende Frames (`out::{Out, MAX_PENDING_CTRL}`), Batch-Schreib-Aufgaben (`pump::{Writer, write_pump}`, mit automatischem sequenziellen Fallback bei `Unsupported`) sowie der flowkontrollierte Nutzdatentransfer (`send::{Env, SendSlot, SendEnd, send_body}`).
