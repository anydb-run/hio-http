[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Anglisht](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Kinezisht e thjeshtuar](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitiva të formatit të linjës HTTP/2 të përbashkëta për klientin dhe serverin hio.

Ajo i mbledh së bashku pjesët që të dyja palët duhet t'i mbajnë të njëjta: HPACK sipas RFC 7541, kodim dhe dekodim i kuadrove sipas RFC 9113, si dhe portë e transmetimit me breza në një bërthamë të vetme. Për tamponët përdoret në mënyrë të unifikuar `hio_buf::LocalBuf`; fushat e dekoduara dhe ngarkesa e kuadrit i referohen dritares së leximit të transmetimit, pa kopjim të mëtejshëm. Modulat janë të pavarura nga njëra-tjetra dhe thirrësi përfshin vetëm pjesët e nevojshme.

## Karakteristikat kryesore

- Tabela statike e HPACK-ut gjenerohet gjatë kohës së kompilimit; kodimi i fushave të përdorura shpesh kërkon vetëm një kërkim në tabelë, pa skanim dhe pa alokim.
- Tabela Huffman vjen nga `hio_http_base`; gjatë dekodimit, tabela e shpejtë 12-bitëshe dekodon një ose dy simbole me një hap, ndërsa kodet e gjata kthehen te dekodimi standard bit për bit; verifikohen edhe bitët e mbushjes, EOS-ja e integruar dhe kufiri i zgjerimit.
- Tabela dinamike i përqendron bajtet e hyrjeve në një `LocalBufMut` të vetëm dhe mban vetëm një indeks rrethor për deskriptorët; zinxhiri i hash-eve të emrave bën që si përputhja e saktë, ashtu edhe përputhja vetëm me emrin të kërkojnë vetëm një përcjellje.
- Edhe kur e tejkalon kufirin e vendosur nga thirrësi, dekoduesi konsumon bllokun e plotë të kokës, duke garantuar që tabela dinamike e përbashkët të mbetet në sinkronizim me palën tjetër; tejkalimi i kufirit shkakton dështim vetëm të rrjedhës përkatëse.
- Lexuesi i kuadrove ripërdor të njëjtën dritare leximi; kuadrot e plota ndahen drejtpërdrejt në pamje të dritares, ndërsa kuadrot e vogla nuk shtojnë numrin e leximeve dhe nuk kërkojnë alokim të veçantë.
- Porta e transmetimit me breza përdor `Cell<u64>` për të ruajtur numrin e brezit; pritësit e marrin fillimisht numrin e brezit dhe pastaj regjistrohen, kështu që ndryshimet e gjendjes që ndodhin midis kontrollit dhe regjistrimit nuk humbasin zgjimin.
- Cdo pritës mban një nyje të pavarur; pritësit e shumtë që ndajnë të njëjtin zgjues detyre nuk i zgjojnë apo anulojnë njëri-tjetrin.
- Varet vetëm nga `hio_buf`, `hio_sync` dhe `hio_trait`, pa u lidhur me një transmetim ose cikël ngjarjesh konkret.

## Përdorimi

Tres modula mund të përfshihen veçmas. Leximi i një kuadri:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx është çdo transmetim AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id dhe frame.payload
}
```

Dekodimi i bllokut të kokës së kërkesës:

```rust
use hio_h2::hpack::HpackDecoder;

// raw është LocalBuf-ja e plotë e bllokut të kokës.
let mut dec = HpackDecoder::new();
// max_list_size është header list size sipas RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name dhe field.val janë pamje LocalBuf.
  }
}
```

Kodimi i një fushe:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Pritja e ndryshimit të gjendjes së përbashkët:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Interfaçat

- `frame`: `Frame` dhe `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, si dhe konstantet për llojin e kuadrit, shenjat, kodet e gabimit, identifikuesit e cilësimeve dhe madhësitë.
- `head`: `PendingHead`, `HeadFragErr` dhe `MAX_EMPTY_FRAG`, bashkon inkremental blloqet e kokave të zbarkuara nëpër `CONTINUATION`, sipas kufirit të biteve dhe buxhetit të kuadrove bosh.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` dhe `ENTRY_OVERHEAD`; verifikimi i pjesës së fundit `trailer_ok`; kodimi dhe dekodimi Huffman ri-eksportohen nga `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` dhe `wait`.
- `mux`: makina e gjendjes së multipleksimit të lidhjeve, e përbashkët nga klienti dhe serveri (`conn::{Conn, Slot, Role, Fail}`), dritarja e marrjes dhe matja e kredive (`flow::{ConnFlow, StreamFlow}`), hapësira e identifikuesve të rrjedhave (`id::StreamId`), radha e kuadrove dalëse (`out::{Out, MAX_PENDING_CTRL}`), detyrat e shkrimit në grupe (`pump::{Writer, write_pump}`, me kthim automatik në rendi për `Unsupported`) dhe dërgimi i trupit të dhënave me kontroll rrjedhe (`send::{Env, SendSlot, SendEnd, send_body}`).
