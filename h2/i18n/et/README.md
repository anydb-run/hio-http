[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inglise keel](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Lihtsustatud hiina keel](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio klienti ja serveri ühised HTTP/2 raamistikuprimitiivid.

See koondab osad, mis peavad mõlemal poolel olema identsed: RFC 7541 HPACK, RFC 9113 kadrkodeerimine ja -d kodeerimine ning ühetuumal töötav põlvkondade hõrediala värav. Puhvriteks kasutatakse ühtselt `hio_buf::LocalBuf`; dekodeeritud väljad ja kadrkandmed viitavad edastuse lugemisaknale ning neid enam ei kopeerita. Moodulid on omavahel sõltumatud ning kutsuja lisab ainult vajalikud osad.

## Põhiomadused

- HPACK staatiline tabel genereeritakse kompileerimisel; sagedaste väljade kodeerimiseks piisab ühest tabeliotsingust – skaneerimist ja mäluarvustamist ei toimu.
- Huffmani tabel pärineb moodulist `hio_http_base`; dekodeerimisel lahendab 12-bitine kiirtabel korraga ühe kuni kaks sümbolit, pikemate koodide puhul tagastatakse spetsifikatsiooni kohasele bitipõhisele dekodeerimisele; täitebittide, sisseehitatud EOS-i ja lahtipakkumise ülempiiri kontrollitakse.
- Dünaamiline tabel koondab kirjebaidid ühte `LocalBufMut`-i ning hoiab ringindeksit ainult deskriptorite jaoks; nimede hasšahv võimaldab nii täpseks sobitamiseks kui ka ainult nimede sobitamiseks teha ühe läbikäimise.
- Dekodeerija tarbib isegi juhul, kui ületab kutsuja ülempiiri, kogu päisebloki, tagades jagatud dünaamilise tabeli sünkroonsuse vastaspoolega; ülempiiri ületamine põhjustab ainult vastava vundu tõrke.
- Kadrilugeja kasutab uuesti sama lugemisakent; täielikud kadrid jaotatakse otse akna vaadeteks, väikesed kadrid ei suurenda lugemiste arvu ega vaja eraldi mäluarvustamist.
- Põlvkondade hõrediala värav salvestab põlvkonna numbri `Cell<u64>`-s; ootajad asendavad esmalt põlvkonna numbri ja registreeruvad seejärel, mistõttu kontrolli ja registreerimise vahel toimunud olekumuutused ärkamist ei kaota.
- Iga ootamine hoiab iseseisvat sõlme; mitu ootajat, kes jagavad sama ülesande ärkamisseadet, ei äratata ega tühistata vastastikku.
- Sõltub ainult moodulitest `hio_buf`, `hio_sync` ja `hio_trait` ega ole seotud konkreetse edastuse ega sündmustsükliga.

## Kasutamine

Kolm moodulit saab lisada eraldi. Ühe kadrilugemine:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx on mis tahes AsyncReadRent-edastus.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id ja frame.payload
}
```

Päringupäisebloki dekodeerimine:

```rust
use hio_h2::hpack::HpackDecoder;

// raw on täielik päisebloki LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size vastab RFC 9113 jaotise 6.5.2 header list size väärtusele.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name ja field.val on LocalBuf vaated.
  }
}
```

Ühe välja kodeerimine:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Jagatud olekumuutuse ootamine:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Liidesed

- `frame`: `Frame` ja `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame` ning kadriliigi, märguande, veakoodi, seadistusidentifikaatori ja suuruse konstandid.
- `head`: `PendingHead`, `HeadFragErr` ja `MAX_EMPTY_FRAG` ühendavad baitide ülempiiri ja tühjade raamide kvoodi järgi lisaksidastatavalt `CONTINUATION` üle levivaid päiseblokeid.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` ja `ENTRY_OVERHEAD`; järelosa kontroll `trailer_ok`; Huffmani kodeerimine ja dekodeerimine on moodulist `hio_http_base` taasesitatud: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` ja `wait`.
- `mux`: kliendi ja serveri ühine ühenduse multipleksimise olekumasin (`conn::{Conn, Slot, Role, Fail}`), vastuvõtusaknad ja krediidiarvestus (`flow::{ConnFlow, StreamFlow}`), voogude identifikatsiooniruum (`id::StreamId`), väljuvate raamide järjekord (`out::{Out, MAX_PENDING_CTRL}`), partii-põhised kirjutamistehted (`pump::{Writer, write_pump}`, toetades `Unsupported` automaatset järjestikust tagasivõtmist) ja voogude kontrolli alusel sisu saatmine (`send::{Env, SendSlot, SendEnd, send_body}`).
