[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Îngilîzî](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Çînîya sade](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Prîmîtîfên formata xêzî ya HTTP/2 yên ku klijenta û servera hio bi hevpar bikar tînin.

Ew beşên ku her du alî divê li ser hevwûdbûnê biparêzin li hev kom dike: HPACK-a RFC 7541, kodkirin û vekodkirina çarçoveyên RFC 9113, û deriyê weşandina nifşan li ser yek navokê. Tampon bi awayekî yekgirtî `hio_buf::LocalBuf` bikar tînin; qadên vekodkirî û barê çarçoveyê rasterast ber bi pencereya xwendina veguhastinê ve nîşan didin, nayên kopîkirin. Modûl ji hev serbixwe ne, aliyê bangker tenê beşên pêwîst dixe nav projeyê.

## Taybetmendiyên sereke

- Xelata statîk a HPACK di dema derkirinê de tê çêkirin; kodkirina qadên pir têne bikaranîn tenê carekê bi lêgerîna di xeladê de tê kirin, bê skankirin, bê veqetandin.
- Xelada Huffman ji `hio_http_base` tê; di vekodkirinê de xeladeke bilez a 12-bitî yek an du sembolan bi carekê vedikole, ji bo kodên dirêj vedigere vekodkirina standard a bit bi bit a li gorî nîşankirinê; bitên dagirtinê, EOS-a hundirîn û sînorê berfirehkirinê hemû tên kontrolkirin.
- Xelada dînamîk baytên ketiyan di yek `LocalBufMut` de kom dike û tenê ji bo desenderan nîşandera xeleqî diparêze; zincîra heşî ya navan dihêle ku hem lêgerîna tam û hem jî lêgerîna tenê bi navî tenê carekê derbasbûnê bixwaze.
- Vekoder heta heke ji sînorê aliyê bangker derbas bibe jî bloka sereşeyê ya temam dixwe da ku xelada dînamîk a hevpar bi aliyê din re hevwext bimîne; derbasbûna sînorê tenê dibe sedema têkçûna herikîna têkildar.
- Xwendekarê çarçoveyê heman pencereya xwendinê ji nû bikar tîne; çarçoveyên temam rasterast wekî dîtina pencereyê tên parçekirin, çarçoveyên biçûk ne hejmara xwendinan zêde dikin û ne jî veqetandineke cuda dixwazin.
- Deryê weşandina nifşan `Cell<u64>` bikar tîne da ku nifşan tomar bike; yên li bendê ne pêşî nifşê distînin û paşê xwe qeyd dikin, guherînên rewşê yên di navbera kontrolkirin û qeydkirinê de pêk tên, hişyarkirinê nayê windakirin.
- Her carê ku li bendê ma, girêdeke serbixwe digire; gelek li bendê ma yên ku heman hişyarkerê peywirê parve dikin, ne yekî din hişyar dikin û ne jî yekî din betal dikin.
- Tenê bi `hio_buf`, `hio_sync` û `hio_trait` ve girêdayî ye û bi veguhastin an çerxa bûyeran a taybet ve nayê girêdan.

## Bikaranîn

Her sê modûl dikarin bi serê xwe bên anîn. Xwendina çarçoveyekê:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx veguhastineke AsyncReadRent a her cure ye.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id û frame.payload
}
```

Vekodkirina bloka sereşeyê ya daxwazê:

```rust
use hio_h2::hpack::HpackDecoder;

// raw bloka sereşeyê ya temam e ya LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size ew e ku di RFC 9113 6.5.2 de wekî header list size tê pênasekirin.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name û field.val dîtina LocalBuf in.
  }
}
```

Kodkirina qadekê:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Li bendê guherîna rewşa hevpar:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Navber

- `frame`: `Frame` û `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, her wiha cureyên çarçoveyê, nîşan, kodên xeletiyê, nîşanên mîhengê û sabîtên pîvanê.
- `head`: `PendingHead`, `HeadFragErr` û `MAX_EMPTY_FRAG`, li gorî sînorê byteyan û budceya çarçoveyên vala, blokkên serî yên derbasbûyî yên `CONTINUATION` bi zêdekirinê têne girêdan.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` û `ENTRY_OVERHEAD`; kontrolkirina paşperê bi `trailer_ok`; kodkirin û vekodkirina Huffman ji `hio_http_base` ji nû ve tên derxistin: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` û `wait`.
- `mux`: makîneya rewşa mulîpleksîna girêdanê ya hevpar a xerîdar û serverê (`conn::{Conn, Slot, Role, Fail}`), pencereya wergirtinê û pîvandina krediyê (`flow::{ConnFlow, StreamFlow}`), cihê nîşanderên herikînê (`id::StreamId`), safiya çarçoveyên derketinê (`out::{Out, MAX_PENDING_CTRL}`), erkên nivîsandina komî (`pump::{Writer, write_pump}`, ku paşveçûna xweber û rêzî ya `Unsupported` piştgirî dike) û şandina naveroka kontrola herikînê (`send::{Env, SendSlot, SendEnd, send_body}`).
