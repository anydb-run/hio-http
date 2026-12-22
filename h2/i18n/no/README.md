[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engelsk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Kinesisk (forenklet)](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitiver for HTTP/2-linjeprotokollen som deles mellom HIO-klient og -server.

Den samler delene begge parter må holde identiske: RFC 7541 HPACK, RFC 9113 rammekoding og -avkoding samt generasjonsbasert broadcast-gate på én kjerne. Bufferne bruker konsekvent `hio_buf::LocalBuf`, og avkodede felt samt rammelast peker direkte mot overføringslesevinduet uten kopiering. Modulene er uavhengige av hverandre, og anropende kode inkluderer bare de delene som trengs.

## Hovedegenskaper

- Den statiske HPACK-tabellen genereres under kompilering. Koding av vanlige felt krever bare én tabellsøk, uten skanning eller allokering.
- Huffman-tabellen kommer fra `hio_http_base`; avkodingen bruker en 12-bit hurtigtabell for å løse ett eller to symboler i ett trinn, mens lange koder går tilbake til standardavkoding bit for bit. Fyllingsbiter, innebygd EOS og utvidelsesgrenser valideres.
- Den dynamiske tabellen samler postenes byte i én `LocalBufMut` og opprettholder bare en ringindeks for deskriptorene. Navnehashkjeden gjør at både eksakte treff og treff bare på navn krever én enkelt gjennomgang.
- Avkoderen forbruker hele headerblokken selv om den overskrider den anropende kodens grense, for å sikre at den delte dynamiske tabellen forblir synkronisert med motparten. Overskridelse fører bare til at den aktuelle strømmen mislykkes.
- Rammelæseren gjenbruker det samme lesevinduet. Fullstendige rammer deles direkte opp i vindusvisninger, og små rammer øker ikke antallet leseroperasjoner eller krever separate allokeringer.
- Generasjonsbasert broadcast-gate bruker `Cell<u64>` til å registrere generasjonstall. Ventende operasjoner erstatter først generasjonstallet og registrerer seg deretter, slik at statusendringer som skjer mellom kontrollen og registreringen, ikke mister oppvekkingen.
- Hver ventende operasjon holder en egen node, og flere ventende operasjoner som deler samme oppvåkingsmekanisme for en oppgave, vekker eller avbryter ikke hverandre.
- Den avhenger bare av `hio_buf`, `hio_sync` og `hio_trait` og er ikke bundet til en bestemt overføring eller eventlus.

## Bruk

De tre modulene kan inkluderes hver for seg. For å lese én ramme:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx er en vilkårlig AsyncReadRent-overføring.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id og frame.payload
}
```

For å avkode en forespørselsheaderblokk:

```rust
use hio_h2::hpack::HpackDecoder;

// raw er en komplett headerblokk i LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size tilsvarer header list size i
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name og field.val er LocalBuf-visninger.
  }
}
```

Kod et felt:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Vent på endring i delt tilstand:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Grensesnitt

- `frame`: `Frame` og `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, samt konstanter for rammetyper, flagg, feilkoder, innstillingsidentifikatorer og størrelser.
- `head`: `PendingHead`, `HeadFragErr` og `MAX_EMPTY_FRAG` – inkrementell sammenføyning av tverrgående `CONTINUATION`-hodeblokker basert på bytegrense og budsjett for tomme rammer.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` og `ENTRY_OVERHEAD`, validering av trailer-seksjonen `trailer_ok`, Huffman-koding og -dekoding re-eksporteres fra `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` og `wait`.
- `mux`: Tilstandsmaskin for koblingsmultipleksing felles for klient og server (`conn::{Conn, Slot, Role, Fail}`), mottaksvinduer og kredittmåling (`flow::{ConnFlow, StreamFlow}`), identifikasjonsrom for strømmer (`id::StreamId`), kø for utgående rammer (`out::{Out, MAX_PENDING_CTRL}`), oppgaver for massevising (`pump::{Writer, write_pump}`, med automatisk sekvensiell tilbakesparing ved `Unsupported`) og sending av strømstyringstekst (`send::{Env, SendSlot, SendEnd, send_body}`).
