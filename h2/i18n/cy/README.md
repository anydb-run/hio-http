[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Saesneg](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Tsieinëeg Syml](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitifau ffurf llinell HTTP/2 a rennir rhwng y cleient a'r gweinydd hio.

Mae'n casglu at ei gilydd yr elfennau y rhaid i'r ddwy ochr eu cadw'n gyson: HPACK (RFC 7541), codio a dadgodio fframiau (RFC 9113), a'r drws darlledu cenedlaethau ar un craidd. Defnyddir `hio_buf::LocalBuf` yn unedig ar gyfer y byfferiadau; mae'r meysydd a ddeodwyd a phwythau'r ffram yn cyfeirio at y ffenestr ddarllen trosglwyddo, heb gopïo. Mae'r modiwlau'n annibynnol ar eu gilydd, ac mae galwyr yn mewnforio dim ond yr elfennau sydd eu hangen.

## Prif nodweddion

- Cynhyrchir y tabl sefydlog HPACK ar y cyfnod cyfieithu; dim ond un cyferbyniad tabl sydd ei angen i godio meysydd a ddefnyddir yn aml, heb sganio na neilltuo.
- Mae'r tabl Huffman yn dod o `hio_http_base`; mae'r ddeoder yn defnyddio tabl cyflym 12-did i ddeod un i ddau symbol ar unwaith, gan dychwelyd at ddeoder rheolyddol nod wrth nod ar gyfer codau hir; gwirir bitiau llenwi, EOS mewnbeddedig a'r terfyn estyniad.
- Mae'r tabl deinamig yn canolbwyntio baidiau'r cofnodion mewn un `LocalBufMut`, gan gynnal mynegai cylchdroi ar gyfer disgrifwyr yn unig; mae cadwyn hash enwau'n gwneud i gydweddiad cywir a chydweddiad enwau yn unig darostyng i un tringo.
- Hyd yn oed os croesi tair y terfyn y galwr, mae'r ddeoder yn bwyta'r bloc penodol cyfan, gan sicrhau bod y tabl deinamig a gyfrannir yn gyson â'r pen arall; dim ond y llif cyfatebol sy'n methu pan fydd y terfyn yn cael ei groesi.
- Mae'r darllenydd fframiau yn aildefnyddio'r un ffenestr ddarllen; mae fframiau cyfan yn cael eu torio'n uniongyrchol yn farnau o'r ffenestr, heb gynyddu nifer y darlleniadau na neilltuo ar wahân ar gyfer fframiau bach.
- Mae'r drws darlledu cenedlaethau yn defnyddio `Cell<u64>` i gofnodi'r genhedlaeth; mae arosrwyr yn codi'r genhedlaeth yn gyntaf ac yna'n cofrestru, fel nad yw newidiadau cyflwr rhwng gwirio a chofrestru yn colli ysgogiad.
- Mae pob aros yn dal nod annibynnol; ni ysgogir na chanelir arosiadau aml sy'n rhannu'r un ysgogwr tasg â'i gilydd.
- Dim ond `hio_buf`, `hio_sync` a `hio_trait` y mae'n dibynnu arnynt, heb ymgorffori i drosglwyddiad penodol na chylch digwyddiadau.

## Defnydd

Gellir mewnforio'r tri modiwl ar wahân. Darllen un ffram:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// Mae rx yn unrhyw drosglwyddiad AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id a frame.payload
}
```

Dadcodi bloc penodol gofyniad:

```rust
use hio_h2::hpack::HpackDecoder;

// Mae raw yn LocalBuf sy'n cynnwys y bloc penodol cyfan.
let mut dec = HpackDecoder::new();
// max_list_size yw maint rhestr penodol yn ôl RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // Mae field.name a field.val yn farnau LocalBuf.
  }
}
```

Codio maes:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Aros am newid yn y cyflwr a gyfrannir:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Rhyngwynebau

- `frame`: `Frame` a `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, ynghyd â chysonion mathau ffram, arwyddion, codau gwall, dynwyr gosod a maint.
- `head`: `PendingHead`, `HeadFragErr` a `MAX_EMPTY_FRAG`, gan gyfuno blociau pen `CONTINUATION` ar draws yn gynyddol yn ôl uchafswm bytedau a chyfradd fframiau gwag.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` a `ENTRY_OVERHEAD`, gwiriad driler `trailer_ok`, mae codio a dadgodio Huffman yn cael eu hailallforio gan `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` a `wait`.
- `mux`: peiriant cyflwr amlddefnyddio cysylltiad a ddefnyddir gan y cleient a'r gweinydd (`conn::{Conn, Slot, Role, Fail}`), y ffenestr derbyn a chyfrif credydau (`flow::{ConnFlow, StreamFlow}`), gofod nodiannu llifau (`id::StreamId`), y ciw fframiau allforio (`out::{Out, MAX_PENDING_CTRL}`), y dasg ysgrifennu ar y cyd (`pump::{Writer, write_pump}`, sy'n cefnogi ôl-droli drefnol awtomatig ar gyfer `Unsupported`) a anfon cyfandestun dan reol llif (`send::{Env, SendSlot, SendEnd, send_body}`).
