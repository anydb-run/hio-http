[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angla](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Simpligita ĉina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Kunaj primitivoj de la HTTP/2-linia formato, dividataj inter hio-klientoj kaj hio-serviloj.

Ĝi kunigas la partojn, kiuj devas resti kongruaj ĉe ambaŭ flankoj: HPACK laŭ RFC 7541, kadrokodado kaj -malkodado laŭ RFC 9113, kaj generacia dissenda pordego sur unu kerno. La buferoj unue uzas `hio_buf::LocalBuf`; malkoditaj kampoj kaj kadraj ŝarĝoj direktas al la transiga legadofenestro sen plia kopiado. La moduloj estas sendependaj unu de la alia, kaj la alvokanto importas nur la bezonatajn partojn.

## Ĉefaj trajtoj

- La statika tabelo de HPACK estas generita dum kompilado; kodado de ofte uzataj kampoj bezonas nur unufojan tabelserĉon, sen skanado aŭ alokado.
- La Huffman-tabelo devenas de `hio_http_base`; dum malkodado, 12-bita rapida tabelo malkodas unu aŭ du simbolojn en unu paŝo, dum longaj kodoj revenas al la norma bit-post-bit-malkodado. Plenigaj bitoj, enmetitaj EOS kaj la limo de maldensigo estas ĉiuj kontrolataj.
- La dinamika tabelo koncentras la enirajn bajtojn en unu `LocalBufMut` kaj tenas ringan indekson nur por la deskriptoroj; la nomaj hashĉenoj faras, ke kaj preciza kongruo kaj nom-sola kongruo bezonas nur unu solan trapason.
- La malkodilo konsumas la tutan kapablok-on eĉ se ĝi superas la limon difinitan de la alvokanto, por certigi, ke la komuna dinamika tabelo restu sinkronigita kun la kontraŭflanka; superpaso nur kaŭzas malsukceson de la koncerna fluo.
- La kadrolegilo reuzas la saman legadofenestron; kompleta kadro estas rekte dividita en vidpunktojn de la fenestro, kaj malgrandaj kadroj ne pliigas la nombron de legadooperacioj nek postulas apartan alokon.
- La generacia dissenda pordego uzas `Cell<u64>` por registri la generacion; atendantoj unue anstataŭigas la generacion kaj poste registriĝas, tiel ke ŝanĝoj de stato okazintaj inter la kontrolo kaj la registrado ne malaperigas vekojn.
- Ĉiu atendado tenas sendependan nodon; pluraj atendantoj, kiuj dividas la saman taskan vekilon, ne vekas aŭ nuligas unu la alian.
- Ĝi dependas nur de `hio_buf`, `hio_sync` kaj `hio_trait`, kaj ne ligiĝas al specifa transiga tavolo aŭ eventcirklo.

## Uzo

La tri moduloj povas esti importataj aparte. Por legi unu kadron:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx estas ajna AsyncReadRent-transigaĵo.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id kaj frame.payload
}
```

Por malkodi petkapablok-on:

```rust
use hio_h2::hpack::HpackDecoder;

// raw estas la kompleta kapabloko en LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size estas la header list size laŭ RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name kaj field.val estas vidpunktoj de LocalBuf.
  }
}
```

Por kodadi kampon:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Por atendi ŝanĝon de komuna stato:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Interfacoj

- `frame`: `Frame` kaj `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, kaj konstantoj pri kadrotipoj, flagoj, erarkodoj, agordaj identigiloj kaj grandecoj.
- `head`：`PendingHead`、`HeadFragErr` kaj `MAX_EMPTY_FRAG`, kreskige kunigas trans-`CONTINUATION`-kapitablojn laŭ bajta supro kaj buĝeto de malplenaj kadroj.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` kaj `ENTRY_OVERHEAD`; la kontrolado de postfiksaj sekcioj per `trailer_ok`; Huffman-kodado kaj -malkodado estas reeksporditaj de `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` kaj `wait`.
- `mux`：komuna konekta pluruzada ŝtato-maŝino por kliento kaj servilo (`conn::{Conn, Slot, Role, Fail}`), ricevfenestro kaj kreditmezurado (`flow::{ConnFlow, StreamFlow}`), spaco de fluaj identigoj (`id::StreamId`), elira kadro-vico (`out::{Out, MAX_PENDING_CTRL}`), amasa elskribtasko (`pump::{Writer, write_pump}`, kun aŭtomata sinsekva retroiro por `Unsupported`) kaj fluokontrolita sendado de la korpo (`send::{Env, SendSlot, SendEnd, send_body}`).
