[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engels](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Vereenvoudigde Chinees](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

HTTP/2-draadformaat-prime wat deur die hio-kliënt en -bediener gedeel word.

Daar word die dele wat beide kante konsekwent moet hou bymekaargelê: RFC 7541 HPACK, RFC 9113 raamkodeering en -dekodering, en die generasie-bredkastingpoort op 'n enkele kern. Bufers gebruik eenmatig `hio_buf::LocalBuf`; gedekodeerde velds en raamlading wys na die oordraagleesvenster en word nie meer gekopieer nie. Die module is van mekaar onafhanklik; die aanroeper bring slegs die benodigde dele in.

## Kernkenmerke

- Die HPACK-statiese tabel word by kompiltiem gegenereer; die kodeering van algemene velds vereis slegs een opslagskakel-tref, sonder soektogte of toewysing.
- Die Huffman-tabel kom uit `hio_http_base`; dekodeer gebruik 'n 12-bit vinnige tabel om een tot twee simboole in een gang te ontleed, terwyl langer kode terugga na normatiewe bit-vir-bit-dekodeer; pad-bits, ingeboude EOS en die uitvou-bo-grens word al gevalideer.
- Die dinamiese tabel konsentreer die item-bits in 'n enkele `LocalBufMut` en onderhou slegs 'n ringvormige indeks vir deskriptors; die naam-hasj-lyn stel versekte en slegs-naam-ooreenstemming in staat met slegs een deursoek.
- Die ontdecoder verbruik die volledige kopblok selfs as dit die roeper se boonste limiet oorbied, om te verseker dat die gedeelde dinamiese tabel met die teëparty sinkron bly; oorskrywing veroorsaak slegs dat die ooreenkommende stroom misluk.
- Die raamleser hergebruik dieselfde leesvenster; volledige rame word direk opgesplits in venster-aansigte, en klein rame verhoog nie die leestelling nie en word nie afsonderlik toegewys nie.
- Die geslag-bredepoort gebruik `Cell<u64>` om die geslag te registreer; wagters neem eers die geslag oor en registreer dan; staatveranderinge tussen kontrole en registrasie verloor nie wek-op nie.
- Elke wag hou 'n onafhanklike knoop; verskeie wagte wat dieselfde taak-wekker deel, wak mekaar nie op of kanselleer mekaar nie.
- Hang slegs af van `hio_buf`, `hio_sync` en `hio_trait`, sonder knip aan 'n spesifieke oordrag of gebeurelus.

## Gebruik

Die drie module kan afsonderlik aangevoer word. Lees 'n raam:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx is enige AsyncReadRent-oordrag.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id en frame.payload
}
```

Ontcodeer 'n versoek-kopblok:

```rust
use hio_h2::hpack::HpackDecoder;

// raw is die volledige kopblok LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size is die koplys-grootte soos in RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name en field.val is LocalBuf-aansigte.
  }
}
```

Kodeer 'n veld:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Wag vir 'n gedeelde staatverandering:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Koppelvlak

- `frame`: `Frame` en `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, asook raamtiipes, vlaggetjies, foutkodes, stel-identifikators en grootte-konstantes.
- `head`：`PendingHead`, `HeadFragErr` en `MAX_EMPTY_FRAG`, koppel oorkruisende `CONTINUATION`-kopblokke inkrementeel saam, volgens grepmaksimum en leëraam-begroting.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` en `ENTRY_OVERHEAD`, treiler-segmentvalidasie `trailer_ok`; Huffman-kodeering/ontkodeering word deur `hio_http_base` heruitgevoer: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` en `wait`.
- `mux`：die verbindingsmultiplexeringsstaatmasjien wat deur kliënt en bediener gedeel word (`conn::{Conn, Slot, Role, Fail}`), ontvangsvenster en kredietmeting (`flow::{ConnFlow, StreamFlow}`), stroomidentifiseerruimte (`id::StreamId`), uitgaande raamry (`out::{Out, MAX_PENDING_CTRL}`), massaschryf-taak (`pump::{Writer, write_pump}`, met outomatiese opeenvolgende terugval vir `Unsupported`) en stroombeheer-inhoud-oorsending (`send::{Env, SendSlot, SendEnd, send_body}`).
