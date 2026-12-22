[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Simplipikadong Tsino](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Ang mga primitive ng wire format ng HTTP/2 na pinagsasaluhan ng client at server ng hio.

Pinagsasama nito ang mga bahaging dapat manatiling pareho sa magkabilang panig: ang RFC 7541 HPACK, ang pag-encode at pag-decode ng frame sa RFC 9113, at ang generation broadcast gate sa iisang core. Ang buffer ay palaging gumagamit ng `hio_buf::LocalBuf`; ang mga na-decode na field at payload ng frame ay tumuturo sa read window ng transmission at hindi na kinokopya. Ang mga module ay magkakahiwalay, kaya ang tumatawag na bahagi ay isama lamang ang mga bahaging kailangan nito.

## Mga pangunahing katangian

- Ang static table ng HPACK ay nabubuo sa panahon ng compilation; ang encoding ng mga madalas gamiting field ay nangangailangan lamang ng isang paghahanap sa table, nang walang pag-scan o paglalaan.
- Ang Huffman table ay nagmumula sa `hio_http_base`; sa pag-decode, ginagamit ang isang 12-bit fast table upang makakuha ng isa o dalawang simbolo sa isang pagkakataon, at para sa mahahabang code, bumabalik ito sa standard na pag-decode nang isang-bit sa isang-bit; sinusuri ang mga padding bit, naka-embed na EOS, at ang limitasyon sa pag-expand.
- Pinagsasama ng dynamic table ang mga byte ng entry sa iisang `LocalBufMut`, at para lamang sa descriptor pinapanatili nito ang isang ring index; dahil sa hash chain ng mga pangalan, ang eksaktong pagtutugma at pagtutugma batay lamang sa pangalan ay nangangailangan lamang ng isang pagdaan.
- Kahit na lumampas sa limitasyon ng tumatawag na bahagi, kokonsumo pa rin ng decoder ang buong header block upang matiyak na mananatiling naka-sync ang shared dynamic table sa kabilang panig; ang paglampas sa limitasyon ay magdudulot lamang ng pagkabigo sa kaukulang stream.
- Ginagamit muli ng frame reader ang iisang read window; ang kumpletong frame ay direktang hinahati sa isang view ng window, at ang maliliit na frame ay hindi nagdadagdag sa bilang ng pagbasa at hindi nangangailangan ng hiwalay na paglalaan.
- Ang generation broadcast gate ay gumagamit ng `Cell<u64>` upang italang ang generation; ang mga naghihintay ay unang kumuha ng generation bago magrehistro, kaya hindi mawawala ang paggising dahil sa mga pagbabago sa estado na nangyari sa pagitan ng pagsusuri at pagpaparehistro.
- Sa bawat paghihintay, may hawak ang indibidwal na node; ang maraming naghihintay na nagsasalo sa iisang task wake-up ay hindi magigising o makakansela ang isa't isa.
- Umaasa lamang ito sa `hio_buf`, `hio_sync`, at `hio_trait`, at hindi nakatali sa anumang partikular na transmission o event loop.

## Paggamit

Maaaring isama nang hiwalay ang tatlong module. Pagbasa ng isang frame:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// Ang rx ay anumang AsyncReadRent na transmission.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id, at frame.payload
}
```

Pag-decode ng request header block:

```rust
use hio_h2::hpack::HpackDecoder;

// Ang raw ay ang kumpletong header block na LocalBuf.
let mut dec = HpackDecoder::new();
// Ang max_list_size ay ang header list size sa RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // Ang field.name at field.val ay mga view ng LocalBuf.
  }
}
```

Pag-encode ng isang field:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Paghintay sa pagbabago ng shared state:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Mga interface

- `frame`: `Frame` at `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, pati na rin ang mga constant para sa uri ng frame, flag, error code, setting identifier, at sukat.
- `head`: `PendingHead`, `HeadFragErr`, at `MAX_EMPTY_FRAG` — incremental na pagsasama ng mga `CONTINUATION` header block ayon sa byte limit at budget ng mga empty frame.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE`, at `ENTRY_OVERHEAD`; ang pagsusuri sa trailer ay `trailer_ok`; ang Huffman encoding at decoding ay muling inilalabas mula sa `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump`, at `wait`.
- `mux`: state machine para sa connection multiplexing na ginagamit ng client at server (`conn::{Conn, Slot, Role, Fail}`), receive window at credit metering (`flow::{ConnFlow, StreamFlow}`), stream identifier space (`id::StreamId`), outbound frame queue (`out::{Out, MAX_PENDING_CTRL}`), batch write task (`pump::{Writer, write_pump}`, na may awtomatikong sequential fallback para sa `Unsupported`), at pagpapadala ng body sa ilalim ng stream flow control (`send::{Env, SendSlot, SendEnd, send_body}`).
