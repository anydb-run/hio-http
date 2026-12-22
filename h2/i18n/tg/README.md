[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Хинии содда](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Примитивҳои формати хаттии HTTP/2, ки муштари ва сервери hio муштаракам.

Ҷузъёте, ки ҳар ду тараф бояд нисбат ба онҳо якҷоя бошанд, дар як ҷо ҷамъ шудаанд: HPACK-и RFC 7541, рамзгузорӣ ва рамзкушоии кадрҳои RFC 9113, инчунин дарвозаи паҳншавии наслӣ дар як ядро. Барои тамоми буферҳо `hio_buf::LocalBuf` истифода мешавад; майдонҳои рамзкушошуда ва борҳои кадрҳо ба тирезаи хондани интиқол ишора мекунанд ва дубора нусхабардорӣ намешаванд. Модулҳо аз ҳам мустақиланд ва тарафи даъваткунанда танҳо қисмҳои заруриро ворид мекунад.

## Хусусиятҳои асосӣ

- Ҷадвали статикии HPACK дар давраи таркиб сохта мешавад; барои рамзгузории майдонҳои серистифода танҳо як мутобиқсозӣ аз ҷадвал кофӣ аст, сканкунӣ ва ҷудокунии хотира нест.
- Ҷадвали Huffman аз `hio_http_base` гирифта мешавад; ҳангоми рамзкушоӣ ҷадвали тези 12-битӣ якбора аз як то ду рамзро мекушояд, рамзҳои дароз ба рамзкушоии стандартӣ бит ба бит мегузаранд; битҳои пуркунанда, EOS-и ҷойгиршуда ва ҳадди болои кушодан ҳама санҷида мешаванд.
- Ҷадвали динамикӣ байтҳои сабтҳоро дар як `LocalBufMut` ҷамъ мекунад, танҳо барои дескрипторҳо индекси ҳалқавӣ нигоҳ медорад; занҷири хешоти номҳо ҳам барои мутобиқати дақиқ ва ҳам барои мутобиқати танҳо ба ном танҳо як гузаришро талаб мекунад.
- Ҳатто агар аз ҳадди болоии тарафи даъваткунанда гузарад, рамзкушо блоки пурраи сарлавҳаро мехӯрад, то ҷадвали динамии муштарак бо тарафи муқобил ҳамҳамонӣ боқӣ монад; гузаштан аз ҳад танҳо ҷараёни дахлдорро ноком мекунад.
- Хонандаи кадрҳо ҳамон тирезаи хонданро дубора истифода мебарад; кадрҳои пурра мустақиман ба дидгоҳҳои тиреза ҷудо мешаванд, кадрҳои хурд шумораи хонданро зиёд намекунанд ва барои онҳо хотираи алоҳида ҷудо намешавад.
- Дарвозаи паҳншавии наслӣ `Cell<u64>`-ро барои сабти насл истифода мебарад; интизоркунандагон аввал наслро иваз карда, баъд сабт мешаванд; тағйироти ҳолате, ки байни санҷиш ва сабт рух медиҳад, бедоршавиро гум намекунад.
- Ҳар бор ҳангоми интизорӣ гиреҳи алоҳида нигоҳ дошта мешавад; чанд интизоркунандае, ки як бедоркунандаи муштараки вазифаро мутталиқанд, якдигарро бедор ё бекор намекунанд.
- Танҳо ба `hio_buf`, `hio_sync` ва `hio_trait` такя мекунад, ба интиқол ё даври ҳодисаҳои мушаххас вобаста нест.

## Истифода

Се модулро метавон алоҳида ворид кард. Хондани як кадр:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx ягон интиқоли AsyncReadRent аст.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id ва frame.payload
}
```

Рамзкушоии блоки сарлавҳаи дархост:

```rust
use hio_h2::hpack::HpackDecoder;

// raw блоки пурраи сарлавҳа дар LocalBuf аст.
let mut dec = HpackDecoder::new();
// max_list_size ба header list size дар банди 6.5.2-и RFC 9113 баробар аст.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name ва field.val дидгоҳҳои LocalBuf мебошанд.
  }
}
```

Рамзгузории як майдон:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Интизор шудан ба тағйироти ҳолати муштарак:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Интерфейсҳо

- `frame`: `Frame` ва `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, инчунин константаҳои навъи кадр, аломатҳо, кодҳои хато, шиносаҳои танзимот ва андозаҳо.
- `head`: `PendingHead`, `HeadFragErr` ва `MAX_EMPTY_FRAG` — блокҳои сарлавҳаи мунтакири `CONTINUATION`-ро вобаста ба ҳадди максималии байтҳо ва буҷаи кадрҳои холӣ ба таври афзоянда мепайвандад.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` ва `ENTRY_OVERHEAD`; санҷиши қисми поёнӣ бо `trailer_ok`, рамзгузорӣ ва рамзкушоии Huffman аз `hio_http_base` дубора бароварда мешаванд: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` ва `wait`.
- `mux`: машинаи ҳолати мультиплексии пайвастшавӣ, ки муштарику сервер якҷоя истифода мекунанд (`conn::{Conn, Slot, Role, Fail}`), тирезаи қабул ва ченаки кредит (`flow::{ConnFlow, StreamFlow}`), фазои рамзҳои ҷараён (`id::StreamId`), навбати кадрҳои баромада (`out::{Out, MAX_PENDING_CTRL}`), вазифаҳои навиштани дастаҷамъона (`pump::{Writer, write_pump}`, бо дастгирии баргардонии худкори пайдарпай барои `Unsupported`) ва фиристодани матни асосӣ бо идоракунии ҷараён (`send::{Env, SendSlot, SendEnd, send_body}`).
