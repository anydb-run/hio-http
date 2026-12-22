[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Béarla](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Sínis Shimplí](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Príomhshaighdreacha cruthlíne HTTP/2 a roinneann cliant agus freastalaí hio.

Cuardaíonn sé na codanna a chaithfidh an dá leath a bheith comhsyncrithe le chéile: HPACK RFC 7541, códec frámacha RFC 9113, agus gata braistilite gine ar an gcró amháin. Úsáidtear `hio_buf::LocalBuf` go comhtháthach do bhufróin; tagraíonn réimsí dhechódáilte agus uirlisí frámacha don fhuinneog léamha iompráidh, gan aon chopaíocht. Tá na móidreacha neamhspleách ar a chéile, agus ní bhaineann gairmitheoir ach na codanna atá de dhíth.

## Príomghnéithe

- Ginntear cláir staiticiúla HPACK ag am cóimeála; níl ach comhcheangal ceann amháin sa chláir riachtanach do chódú réimsí coitianta — gan scanrú, gan alocáil.
- Tagann cláir Huffman ó `hio_http_base`; i ndíchódú, úsáidear clár tapa 12 n-ghlúin chun a shuíomh amháin nó dhó a dhíchódú i mbuaine amháin, agus téann códanna faide ar aghaidh chuig díchódú caighdeánach glúin ar ghluin; deimhnítear bithanna líonáin, EOS isteach agus teorainn fhorluite.
- Díríonn an chláir dhinimiciúil bithanna ionaid i `LocalBufMut` amháin, agus ní coinníonn sí ach trasnú ciorclach do dhírthéidíní; ligfidh slabhra haicheacha ainmneacha comhcheangal cruinn agus comhcheangal ainm amháin araon a dhéanamh i mbuaine amháin.
- Ach fiú nuair a sháraíonn an t-éagán teorainn an ghairmitheora, úsáideann sé an bhloc ceanntais iomlán, ag cinneadh go gcoinníonn an chláir dhinimiciúil chomhroinnte in eangal leis an gcomhghuaill; ní dhéanann sáraíocht ach an sruth comhfhreagraíoch a theip.
- Athúsáideann léitheoir frámacha an fhuinneog léamha chéanna; gearraíonn framaí iomlána díreach i bhfeicseanna fuinneoige, ní mhéadaíonn framaí beaga líon na n-ghlúint, agus ní dhéantar alocáil ar leith.
- Úsáidtear `Cell<u64>` ag gata braistilite gine chun na ginearálta a thaifead; ghlacann fanthóir an ginearál ardtuathar sula n-ghástaíonn sé/í, agus ní dhíláitrítear dearomad nuair a athraíonn staid idir seiceáil agus ábhairt.
- Coinníonn gach fanacht nód neamhspleách; ní dhearmóidh ná ní chealaíonn fanachtanna ilchúighe a roinneann dearomóir tasc chéanna a chéile.
- Níl ach spleách ar `hio_buf`, `hio_sync` agus `hio_trait`; gan nasc le hiomparáid ar leith ná le lúib theacsa.

## Úsáid

Is féidir na trí mhodúil a chur isteach go neamhspleách. Léamh frama:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// is é rx iomparáid AsyncReadRent ar bith.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id agus frame.payload
}
```

Díchódú bloc ceanntais iarratais:

```rust
use hio_h2::hpack::HpackDecoder;

// is é raw LocalBuf na bloice ceanntais iomláine.
let mut dec = HpackDecoder::new();
// is é max_list_size méid liosta ceanntais RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // is field.name agus field.val feicseanna LocalBuf.
  }
}
```

Códú réimse amháin:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Fanacht le hathrú staid chomhroinnte:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Comhéagáin

- `frame`: `Frame` agus `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, ina leith céideanna frámacha, bratacha, cóid earráide, aicmhí theacsa agus tairisigh mhéide.
- `head`：`PendingHead`、`HeadFragErr` agus `MAX_EMPTY_FRAG` — comhcheanglaítear bloic cheannais ar fud `CONTINUATION` go treáiteach de réir uasteorainn baithe agus buiséid frámaí folmha.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` agus `ENTRY_OVERHEAD`, deimhniú trasna `trailer_ok`, díghabháil Huffman ó `hio_http_base` a athchur: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` agus `wait`.
- `mux`：meaisín stádais iolraithe nasc a roinntear idir an cliant agus an freastalaí (`conn::{Conn, Slot, Role, Fail}`), fuinneog ghlacaithe agus tomhas creidmheasa (`flow::{ConnFlow, StreamFlow}`), spás aithintithe srutha (`id::StreamId`), cúlra frámaí amach (`out::{Out, MAX_PENDING_CTRL}`), tascanna scríbhneoireachta buaice (`pump::{Writer, write_pump}`, ag tacú le cúlú uathoibríoch ordaithe i gcás `Unsupported`) agus seoladh choirp rialaithe srutha (`send::{Env, SendSlot, SendEnd, send_body}`).
