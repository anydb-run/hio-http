[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Enska](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Fresktínska](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Same HTTP/2 línuformi grunnatriði sem hio viðskiptavinur og þjónn deila um.

Hún sameinar þær hluti sem báðir aðilar verða að halda samræmi í: RFC 7541 HPACK, RFC 9113 rammafrumun og -skjalningu og kynslóðarútsendingargátt á einum kjarna. Gerviminna eru samræmdar með `hio_buf::LocalBuf`; skjaldu reitir og rammaþol bendu beint í sendiráðgerðarglugga án endurhópunar. Birgðir eru aðskiljanlegar og boðendur innihalda aðeins þær hluti sem þörf er á.

## H aðatriði

- HPACK fasta borð er framleitt við upprunaleika. Forritun algengra reita krefst aðeins eina leit í borðið, án skoðunar eða höpunar.
- Huffman borð kemur úr `hio_http_base`; skjalning notar 12-bita fljótborð til að skjala ein til tveimur tákn í einu, löng kóða hliðrun í frumstæða bitaskjalningu; fylgibitir, innfelld EOS og þenslustörð eru öll staðfest.
- Virkni borð hleypur skrárbita í eina `LocalBufMut` og viðheldur aðeins hringvísun fyrir lýsara; nafnhöskja-keðja gerir bæði nákvæma samsvörun og nafsamtök aðeins einu skrefi.
- Skjalari notar allt höfuðhlutverk jafnvel þó boðandi takmark sé yfir, til að halda sameiginlegu virknu borði samfærar við mótmót; yfir takmiði fallir aðeins samsvarandi straumur.
- Rammalesari endurnýtar sama lestarglugga; fullir rammar skrunaðir beint sem gluggasýn, lítil rammar bæta ekki fjöldi lestra, hvorki er einhópa höpun gerð.
- Kynslóðarútsendingargátt notar `Cell<u64>` til að skrá kynslóð; biðendur skipta fyrst kynslóð og skrá síðan, ástandsbreyting milli skoðunar og skráningar tapar ekki vakningu.
- Hver bið eigir sjálfstæðan hnút; margar biðir sem deila sama verkefnisvakara vakka eða hætta ekki hverja annars vegu.
- Eigengir aðeins `hio_buf`, `hio_sync` og `hio_trait`, ekki tengdur tiltekinni sendingu eða atburðahlóði.

## Notkun

Þrír birgðir er hægt að innihalda einstaklega. Lestu ramma:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx er hvað sem er AsyncReadRent sending.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id og frame.payload
}
```

Skjal óskað höfuðhlutverk:

```rust
use hio_h2::hpack::HpackDecoder;

// raw er fullt höfuðhlutverk LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size er höfuðlistastærð samkvæmt RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name og field.val eru LocalBuf sýnir.
  }
}
```

Forrita reit:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Bíð eftir samfelldri ástandsbreytingu:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Gengi

- `frame`: `Frame` og `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, auk rammategunda, boða, villukóta, stillingsauða og stærðfastmál.
- `head`: `PendingHead`, `HeadFragErr` og `MAX_EMPTY_FRAG`, skrunandi samþætting hausahluta yfir `CONTINUATION` samkvæmt byltamörkum og auðlögum tóma ramma.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` og `ENTRY_OVERHEAD`, eftirlýsingsstaðfesting `trailer_ok`, Huffman forritun og skjalning endurgögnun frá `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` og `wait`.
- `mux`: tengismargföldunarástandsvél sem notandi og þjónn deila (`conn::{Conn, Slot, Role, Fail}`), móttökugluggi og lánamæling (`flow::{ConnFlow, StreamFlow}`), sviðsauðkennisrúm (`id::StreamId`), útgangsröð ramma (`out::{Out, MAX_PENDING_CTRL}`), hóppritunartaskar (`pump::{Writer, write_pump}`, styður sjálfvirka röðunarafturköllun við `Unsupported`) og sending hlutdeils með flæðisstjórnun (`send::{Env, SendSlot, SendEnd, send_body}`).
