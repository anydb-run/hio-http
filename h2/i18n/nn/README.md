[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engelsk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Enkelkinesisk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

HTTP/2-linjeformatprimitivar som er delt mellom klient og tenar i hio.

Den samlar dei delane som begge partar må halde konsistente: RFC 7541 HPACK, RFC 9113 rammekoding og -dekoding, samt generasjonsbasert gate på éin prosessorjærn. Bufer brer einande `hio_buf::LocalBuf`; dekodde felt og rammelast peikar til transportlesevindauget utan kopiering. Modulane er gjensidig uavhengige, og kallar innfører berre dei delane som trengst.

## Kjerneeigenskapar

- HPACK statiske tabellar vert genererte ved kompilering; koding av vanlege felt krev berre eitt tabelloppslag, utan skanning eller tilvising.
- Huffman-tabellen kjem frå `hio_http_base`; dekodinga brukar ein 12-bitars hurtigtabell som dekodar éin til to symbol pr. gang, medan lange kodar fell tilbake til normert bit-for-bit dekoding. Utfyllingsbitar, innslegd EOS og utpakkningsgrense vert alle kontrollerte.
- Den dynamiske tabellen samlar postsbyte i éin `LocalBufMut` og vedlikeheld berre ein sirkulær indeks for skildrarane; namnehasjeka lar både eksakt treff og berre-namnetreff klare seg med éin gjennomgang.
- Dekodaren forbrukar heile hodeblocket sjølve om han overstig kallar sin grense, slik at den delt dynamiske tabellen held seg i samsvar med motparten; å overskride grensa får berre den aktuelle strøymen til å mislykkast.
- Rammelaseren gjenbrukar same lesevindauge; heile ramar skjærast direkte ut som vindaugevisningar, og små ramar aukar ikkje lesesidetallet eller krev separat tilvising.
- Generasjonsbasert gate bruker `Cell<u64>` for å halde styring på generasjonen; vaktarar les fyrst generasjonstalet og registrerer seg deretter, slik at statusendringar mellom sjekk og registrering ikkje går glatt for vekkinga.
- Kvar ventetid held ein eigen knute, og fleire ventande som deler same oppgåvesvekkjar vekker ikkje kvarandre eller avbryt.
- Avhengig berre av `hio_buf`, `hio_sync` og `hio_trait`, utan binding til eit bestemt transportlag eller hendingsløkke.

## Bruk

Dei tre modulane kan innførast for seg kvar. Lese éin ramme:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx er vilkårleg AsyncReadRent-transport.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id og frame.payload
}
```

Dekode hodeblocket for forespurnad:

```rust
use hio_h2::hpack::HpackDecoder;

// raw er det heile hodeblocket som LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size er header list size i RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name og field.val er LocalBuf-visningar.
  }
}
```

Kode eitt felt:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Vent på endringar i delte status:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Grensesnitt

- `frame`: `Frame` og `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, samt rammetypar, flagg, feilekodar, stillingsidentifikatorar og storleikskonstantar.
- `head`: `PendingHead`, `HeadFragErr` og `MAX_EMPTY_FRAG` – inkrementelt byggjer saman hovudblokker som spenner over `CONTINUATION`-ramer, etter bytegrense og budsjett for tomme ramar.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` og `ENTRY_OVERHEAD`, trailersjekk `trailer_ok`, Huffman-koding og -dekoding gjendeksportert frå `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` og `wait`.
- `mux`: tilstandsautomat for tilkoplingsmultipleksering delagt mellom klient og tenar (`conn::{Conn, Slot, Role, Fail}`), mottaksvindauge og kredittmåling (`flow::{ConnFlow, StreamFlow}`), identifikasjonsrom for straumar (`id::StreamId`), utgåande ramarad (`out::{Out, MAX_PENDING_CTRL}`), masseutskrivoppgåver (`pump::{Writer, write_pump}`, med automatisk sekvensiell tilbakesying for `Unsupported`) og sending av strømkontrollert innhald (`send::{Env, SendSlot, SendEnd, send_body}`).
