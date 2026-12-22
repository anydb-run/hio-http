[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engelsk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Forenklet kinesisk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitiver til HTTP/2-linjeformatet, som deles mellem hio-klienten og -serveren.

Den samler de dele, hvor begge sider skal være i overensstemmelse: RFC 7541 HPACK, RFC 9113 frame-afkodning og -kodning samt generationsbaserede broadcast-gates på en enkelt kerne. Buffere bruger ensartet `hio_buf::LocalBuf`, og afkodede felter samt frame-payloads henviser direkte til overførselslæsevinduet uden kopiering. Modulerne er gensidigt uafhængige, og kaldende kode inkluderer kun de dele, den har brug for.

## Kernegenskaber

- HPACKs statiske tabel genereres under kompilering. Kodning af ofte brugte felter kræver kun ét tabelopslag og matchning, uden scanning eller allokering.
- Huffman-tabellen stammer fra `hio_http_base`; afkodningen bruger en 12-bit hurtigtabel til at afkode ét eller to symboler ad gangen, mens lange koder falder tilbage på standardafkodning bit for bit. Fyldningsbit, indlejrede EOS og øvre grænser for udpakning valideres alle.
- Den dynamiske tabel samler posternes bytes i én `LocalBufMut` og opretholder kun et cirkulært indeks for deskriptorer. Navnehaskæder gør, at både præcise matches og matches kun på navn kræver kun én gennemløbning.
- Afkoderen forbruger den fulde headerblok selv, når den overskrider den kaldende kodes grænse, for at sikre, at den delte dynamiske tabel forbliver synkroniseret med modparten. En overskridelse får kun den pågældende strøm til at mislykkes.
- Frame-læseren genbruger det samme læsevindue. Fulde frames deles direkte op i vinduessynspunkter; små frames øger ikke antallet af læsninger og allokeres heller ikke separat.
- Generationsbaserede broadcast-gates bruger `Cell<u64>` til at registrere generationen. Ventende processer erstatter først generationen og registrerer sig derefter, så statusændringer, der sker mellem kontrol og registrering, ikke mister deres opvågning.
- Hver ventende proces har sin egen node. Flere ventende processer, der deler den samme task-opvågningsmekanisme, opvækker eller annullerer ikke hinanden.
- Den afhænger kun af `hio_buf`, `hio_sync` og `hio_trait` og er ikke bundet til en bestemt overførselsimplementering eller eventloop.

## Brug

De tre moduler kan inkluderes separat. Læsning af en frame:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx er enhver AsyncReadRent-overførsel.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id og frame.payload
}
```

Afkodning af forespørgselshovedblokken:

```rust
use hio_h2::hpack::HpackDecoder;

// raw er den fulde headerblok som LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size svarer til header list size i RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name og field.val er LocalBuf-synspunkter.
  }
}
```

Kodning af et felt:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Vent på ændring af den delte status:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Grænseflader

- `frame`: `Frame` og `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame` samt konstanter for rammetyper, flag, fejlkoder, indstillingsidentifikatorer og størrelser.
- `head`: `PendingHead`, `HeadFragErr` og `MAX_EMPTY_FRAG` – inkrementel sammensætning af hovedblokke på tværs af `CONTINUATION`-rammer efter bytegrænse og budget for tomme rammer.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` og `ENTRY_OVERHEAD`, trailervalidering `trailer_ok`, Huffman-kodning og -afkodning geneksporteret fra `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` og `wait`.
- `mux`: Tilstandsmaskine til forbindelsesmultipleksering, fælles for klient og server (`conn::{Conn, Slot, Role, Fail}`), modtagevindue og kreditmåling (`flow::{ConnFlow, StreamFlow}`), strømsidentifikationsrum (`id::StreamId`), kø for udgående rammer (`out::{Out, MAX_PENDING_CTRL}`), batchudskriveopgaver (`pump::{Writer, write_pump}`, med automatisk sekventiel nedgradering ved `Unsupported`) samt afsendelse af brøntekst med strømkontrol (`send::{Env, SendSlot, SendEnd, send_body}`).
