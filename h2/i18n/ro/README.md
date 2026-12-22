[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engleză](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Chineză simplificată](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitive de formatare a fluxului HTTP/2 partajate între clientul și serverul hio.

Grupează elementele pe care ambele părți trebuie să le mențină consistente: HPACK din RFC 7541, codificarea și decodificarea cadrelor din RFC 9113, precum și poarta de difuzare a generațiilor pe un nucleu. Bufferul este în mod unificat `hio_buf::LocalBuf`, iar câmpurile decodificate și încărcătura cadrului indică spre fereastra de citire a transferului, fără copiere suplimentare. Modulele sunt independente, iar apelantul importă doar ce are nevoie.

## Caracteristici principale

- Tabelul static HPACK este generat în timpul compilării; codificarea câmpurilor frecvent utilizate necesită o singură căutare în tabel, fără scanare și fără alocare.
- Tabelul Huffman provine din `hio_http_base`; decodificarea folosește un tabel rapid de 12 biți care extrage unul sau două simboluri într-o singură operație, iar codurile lungi revin la decodificarea bit cu bit conform specificației; biții de umplere, EOS-ul încorporat și limita de decompresie sunt verificate.
- Tabelul dinamic concentrează octeții elementelor într-un singur `LocalBufMut`, menținând un index circular doar pentru descriptori; lanțul de hash pe nume permite atât potrivirea exactă, cât și potrivirea doar pe nume, ambele cu o singură parcurgere.
- Decodorul consumă întregul bloc de antet chiar și când depășește limita impusă de apelant, asigurând sincronizarea tabelului dinamic partajat cu partea opusă; depășirea limitei eșuează doar fluxul respectiv.
- Cititorul de cadre reutilizează aceeași fereastră de citire; cadrele complete sunt segmentate direct în vizualizări ale ferestrei, iar cadrele mici nu cresc numărul de citiri și nu necesită alocări separate.
- Poarta de difuzare a generațiilor folosește `Cell<u64>` pentru a înregistra generația; așteptătorii actualizează generația înainte de a se înregistra, astfel încât schimbările de stare apărute între verificare și înregistrare nu pierd notificarea de trezire.
- Fiecare așteptare deține un nod independent; mai multe așteptări care partajează același trezitor de sarcini nu se trezesc sau anulează reciproc.
- Depinde exclusiv de `hio_buf`, `hio_sync` și `hio_trait`, fără a se lega de un anumit transport sau buclă de evenimente.

## Utilizare

Cele trei module pot fi importate separat. Citirea unui cadru:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx este orice transport AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id și frame.payload
}
```

Decodificarea blocului de antet de cerere:

```rust
use hio_h2::hpack::HpackDecoder;

// raw este LocalBuf-ul complet al blocului de antet.
let mut dec = HpackDecoder::new();
// max_list_size este header list size din RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name și field.val sunt vizualizări LocalBuf.
  }
}
```

Codificarea unui câmp:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Așteptarea unei schimbări de stare partajate:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Interfețe

- `frame`: `Frame` și `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, precum și constante pentru tipuri de cadre, flag-uri, coduri de eroare, identificatori de setări și dimensiuni.
- `head`: `PendingHead`, `HeadFragErr` și `MAX_EMPTY_FRAG` – asamblare incrementală a blocurilor de antet care traversează cadrele `CONTINUATION`, conform limitei de octeți și bugetului de cadre goale.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` și `ENTRY_OVERHEAD`, verificarea secțiunii de final `trailer_ok`; codificarea și decodificarea Huffman sunt reexportate din `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` și `wait`.
- `mux`: mașina de stări pentru multiplexarea conexiunilor, partajată între client și server (`conn::{Conn, Slot, Role, Fail}`), fereastra de primire și contorizarea creditelor (`flow::{ConnFlow, StreamFlow}`), spațiul de identificare a fluxurilor (`id::StreamId`), coada de cadre de ieșire (`out::{Out, MAX_PENDING_CTRL}`), sarcinile de scriere în lot (`pump::{Writer, write_pump}`, cu revenire automată secvențială la `Unsupported`) și trimiterea corpului cu control de flux (`send::{Env, SendSlot, SendEnd, send_body}`).
