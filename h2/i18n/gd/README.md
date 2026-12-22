[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Sìonais shìmplidh](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Prìomh-chleasan cruth-loidhne HTTP/2 a tha co-roinnte eadar an neach-cleachdaidh is an seirbheiseadair hio.

Tha e a' cur na pàirtean a dh'fheumas an dà thaobh a bhith co-ionann còmhla: HPACK bho RFC 7541, còdadh is de-chòdadh frèaman bho RFC 9113, agus geata craolaidh ginealaich air aon chridhe. Tha na bufairean uile a' cleachdadh `hio_buf::LocalBuf`; tha na raointean a chaidh a dhe-chòdachadh agus luchd-briogh nan frèaman a' comharrachadh an t-suidhe-leughaidh sgaoilidh, gun ath-ghluasad tuilleadh. Tha na modailean neo-eisimeileach bho chèile, agus chan eil an neach-gairm a' toirt a-steach ach na pàirtean a tha a dhìth.

## Prìomh fheartan

- Tha an clàr-stèidhichte HPACK air a ghineadh aig àm compaileachaidh; airson còdadh raointean cumanta, chan eil feum air ach aon cheist anns a' chlàr, gun sgrùdadh, gun sgaoileadh.
- Tha clàr Huffman a' tighinn bho `hio_http_base`; bidh an de-chòdaiche a' cleachdadh clàr luath 12-bit gus aon no dà shoidhne a dhe-chòdachadh aig aon àm, agus airson còdan fada, thilleadh gu de-chòdachadh mionaideach bit air bhith; thèid bitichean-lìonaidh, EOS amalaichte, agus crìoch leudachaidh uile a dhearbhadh.
- Tha an clàr-dinimigeach a' cruinneachadh baithean nan earrannan ann an aon `LocalBufMut`, a' cumail clàr-innse cearcallach airson tuairisgeuladairean a-mhàin; le slabhraidh-hasaidh ainmean
- Gabhaidh an dì-chòdaiche am bloca ceannais iomlan eadhon ma bhriseas e crìoch an neach-gairm, a' dèanamh cinnteach gu bheil an clàr dinimigeach co-roinnte co-òrdanaichte ris an taobh eile; ma thèid a' chrìoch a thrèigsinn, cha tèid ach an sruth co-fhreagarrach a dh'fhàilligeadh.
- Tha an leughadair-fhrèam a' faighinn a-rithist an aon uinneag-lughaidh; thèid frèam iomlan a ghearradh gu seallaidhean-uinneige gu dìreach, chan eil frèaman beaga a' cur ris an àireamh lughaidhean, agus chan eil iad a' dèanamh taigheadas fa leth.
- Tha geata-bhacaidh ginealaich a' cleachdadh `Cell<u64>` gus an ginealach a chlàradh; gheibh an neach-feitheamh an ginealach an toiseach, an uair sin clàraichidh e, agus chan eil atharrachaidhean staid a thachras eadar an sgrùdadh agus an clàradh a' call dùsgaid.
- Tha gach feitheamh a' cumail nòd fa leth; chan eil iomadh feitheamh a tha a' co-roinn an aon dhùsgadair-gnìomh a' dùsgadh no a' cur às do chèile.
- Chan eil e an urra ach ri `hio_buf`, `hio_sync` agus `hio_trait`; chan eil e ceangailte ri cruth-cumail no cuairt-thachartais sònraichte.

## Cleachdadh

Faodar na trì modailean a thogail fa leth. A' leughadh aon fhrèam:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// 'S e `rx` cruth-cumail AsyncReadRent sam bith.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // `frame.kind`, `frame.flag`, `frame.id` agus `frame.payload`
}
```

A' dì-chòdachadh bloca ceannais iarrtais:

```rust
use hio_h2::hpack::HpackDecoder;

// 'S e `raw` an LocalBuf aig a bheil am bloca ceannais iomlan.
let mut dec = HpackDecoder::new();
// 'S e `max_list_size` meud liosta nan ceannasan ann an 6.5.2 de RFC 9113.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // 'S e seallaidhean LocalBuf a th' ann an `field.name` agus `field.val`.
  }
}
```

A' còdachadh raoin:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

A' feitheamh ri atharrachadh ann an staid cho-roinnte:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Eadar-aghaidh

- `frame`: `Frame` agus `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, a-rìs cunbhalain airson seòrsa frèim, comharran, còd-eagal, comharran socair agus meudan.
- `head`: `PendingHead`, `HeadFragErr` agus `MAX_EMPTY_FRAG`, a' cur blocaichean ceannais thar `CONTINUATION` ri chèile ann an tuiteam a rèir uachdar bhait agus buidseit fhrèam fhalamh.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` agus `ENTRY_OVERHEAD`, sgrùdadh ceartachaidh a' phàirt thar-chur `trailer_ok`, còdachadh is dì-chòdachadh Huffman air an ath-ao-chur le `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` agus `wait`.
- `mux`: meata-mhacine staid ioma-ghabhail ceangail a cho-roinneas an neach-dèiligidh agus an frithealaiche (`conn::{Conn, Slot, Role, Fail}`), fuaraidh ghabhail agus tomhas creideis (`flow::{ConnFlow, StreamFlow}`), spàs comharrachaidh sruth (`id::StreamId`), sreath fhrèam a-mach (`out::{Out, MAX_PENDING_CTRL}`), obair-sgrìobhaidh bhuidhneach (`pump::{Writer, write_pump}`, a' toirt taic do ais-tharraing òrdail fèin-obrachail airson `Unsupported`) agus cur a-mach susbaint smachd-sruth (`send::{Env, SendSlot, SendEnd, send_body}`).
