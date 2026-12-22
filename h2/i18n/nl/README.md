[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engels](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Vereenvoudigd Chinees](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

De gemeenschappelijke HTTP/2-lijnformaatprimitieven voor de hio-client en -server.

Het groepeert wat beide partijen consistent moeten houden: RFC 7541 HPACK, RFC 9113-framecodering en -decodering, en de generatie-broadcastpoort op een enkele core. Buffers gebruiken uniform `hio_buf::LocalBuf`; de gedecodeerde velden en framepayloads verwijzen naar het leesvenster van de transmissie en worden niet meer gekopieerd. De modules zijn onafhankelijk van elkaar; de aanroeper importeert alleen de onderdelen die nodig zijn.

## Kernkenmerken

- De statische HPACK-tabel wordt tijdens het compileren gegenereerd. Voor het coderen van veelgebruikte velden is slechts één tabelopzoek nodig, zonder scanning of allocatie.
- De Huffman-tabel is afkomstig uit `hio_http_base`; bij het decoderen lost een 12-bit sneltabel in één stap één of twee symbolen op, terwijl lange codes terugvallen op de gespecificeerde bitsgewijze decodering. Opvulbits, ingebedde EOS en de uitbreidingslimiet worden allemaal gevalideerd.
- De dynamische tabel verzamelt de bytes van de vermeldingen in één `LocalBufMut` en onderhoudt alleen een ringindex voor de beschrijvers; de hashketen van namen zorgt ervoor dat zowel exacte overeenkomsten als alleen-naam-overeenkomsten slechts één doorloop vereisen.
- Zelfs als de decoder de limiet van de aanroeper overschrijdt, consumeert hij het volledige headerblok, zodat de gedeelde dynamische tabel synchroon blijft met de tegenpartij; een overschrijding zorgt er alleen voor dat de betreffende flow mislukt.
- De framelezer hergebruikt hetzelfde leesvenster. Volledige frames worden direct opgesplitst in vensterweergaven; kleine frames verhogen het aantal leesacties niet en krijgen geen aparte allocatie.
- De generatie-broadcastpoort gebruikt `Cell<u64>` om de generatie bij te houden; wachtenden vervangen eerst de generatie en registreren zich vervolgens, zodat statuswijzigingen die tussen de controle en de registratie plaatsvinden, de wekking niet missen.
- Elke wachtende operatie houdt een onafhankelijk knooppunt vast; meerdere wachtenden die dezelfde taak-wekker delen, zullen elkaar niet wekken of annuleren.
- Alleen afhankelijk van `hio_buf`, `hio_sync` en `hio_trait`; niet gebonden aan een specifieke transmissie of event loop.

## Gebruik

De drie modules kunnen afzonderlijk worden geïmporteerd. Een frame lezen:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx is een willekeurige AsyncReadRent-transmissie.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id en frame.payload
}
```

Een verzoekheaderblok decoderen:

```rust
use hio_h2::hpack::HpackDecoder;

// raw is de volledige headerblock-LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size is de header list size uit RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name en field.val zijn LocalBuf-weergaven.
  }
}
```

Een veld coderen:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Wachten op een wijziging in de gedeelde status:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Interfaces

- `frame`: `Frame` en `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, en constanten voor frametypen, vlaggen, foutcodes, instellingsidentificatoren en afmetingen.
- `head`：`PendingHead`, `HeadFragErr` en `MAX_EMPTY_FRAG`; incrementeel samenstellen van `CONTINUATION`-headerblokken op basis van de byte-limiet en het budget voor lege frames.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` en `ENTRY_OVERHEAD`; de validatie van het nasleepsegment `trailer_ok`; Huffman-codering en -decodering worden opnieuw geëxporteerd door `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` en `wait`.
- `mux`：de gedeelde connection-multiplexing-statemachine voor client en server (`conn::{Conn, Slot, Role, Fail}`), ontvangstvenster en kredietmeting (`flow::{ConnFlow, StreamFlow}`), identificatieruimte voor streams (`id::StreamId`), wachtrij voor uitgaande frames (`out::{Out, MAX_PENDING_CTRL}`), batch-schrijftaken (`pump::{Writer, write_pump}`, met automatische sequentiële fallback bij `Unsupported`) en body-zending met flow control (`send::{Env, SendSlot, SendEnd, send_body}`).
