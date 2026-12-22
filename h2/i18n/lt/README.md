[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Anglų](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Paprastasis kinų](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

HTTP/2 laidų formato primityvos, bendrai naudojamos hio klientui ir serveriui.

Ji sujungia tas dalis, kuriomis abi pusės privalo sutarti: RFC 7541 HPACK, RFC 9113 kadrų kodavimą ir dekodavimą bei vieno branduolio kartos transliacijos vartus. Buferiams vienodai naudojamas `hio_buf::LocalBuf`, dekoduoti laukai ir kadrų naudingoji apkrova nurodo į perdavimo skaitymo langą, todėl papildomo kopijavimo nebereikia. Moduliai yra tarpusavyje nepriklausomi, kviečiantysis kodas įtraukia tik reikiamas dalis.

## Pagrindinės savybės

- HPACK statinė lentelė generuojama kompiliacijos metu; dažniausiai naudojamų laukų kodavimui pakanka vieno lentelės paieškos žingsnio – skenuoti ar skirstyti atminties nereikia.
- Huffman lentelė gaunama iš `hio_http_base`; dekodavimui naudojama 12 bitų spartoji lentelė, vienu kartu išskirianti vieną arba du simbolius, o ilgiems kodams grįžtama prie standartinio po bitų dekodavimo; patikrinami papildymo bitai, įterptas EOS ir išplėtimo riba.
- Dinaminėje lentelėje įrašų baitai sutelkiami viename `LocalBufMut`, o žiedinis indeksas prižiūrimas tik deskriptoriui; pavadinimų maišos grandinė leidžia ir tikslią, ir tik pavadinimo atitiktį nustatyti atlikus vieną apėjimą.
- Dekoderis, net viršijęs kviečiančiojo kodo nustatytą ribą, vis tiek perskaito visą antraščių bloką, kad bendra dinaminė lentelė išliktų sinchronizuota su priešinga puse; viršijus ribą žlunga tik atitinkamas srautas.
- Kadrų skaitytuvas naudoja tą patį skaitymo langą: pilnas kadras tiesiog suskaidomas į lango vaizdus, o maži kadrai nepadidina skaitymo kartų skaičiaus ir jiems nereikia atskiro skyrimo.
- Kartos transliacijos vartai naudoja `Cell<u64>` kartos numeriui registruoti; laukiantysis pirmiausia pakeičia kartos numerį, o tada užsiregistruoja, todėl per tarpą tarp patikros ir registracijos įvykęs būsenos pokytis nepraleidžiamas.
- Kiekvienas laukiantysis turi savarankišką mazgą, todėl keli laukiantieji, bendrinantys tą patį užduočių sužadintuvą, nesužadina ir neatšaukia vienas kito.
- Priklauso tik nuo `hio_buf`, `hio_sync` ir `hio_trait`, nesusiejamas su konkrečiu perdavimo mechanizmu ar įvykių ciklu.

## Naudojimas

Trys moduliai gali būti įtraukti atskirai. Kadro skaitymas:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx – bet koks AsyncReadRent perdavimas.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id ir frame.payload
}
```

Prašymo antraščių bloko dekodavimas:

```rust
use hio_h2::hpack::HpackDecoder;

// raw – visas antraščių blokas LocalBuf pavidalu.
let mut dec = HpackDecoder::new();
// max_list_size – tai antraščių sąrašo dydis (header list size) pagal RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name ir field.val yra LocalBuf vaizdai.
  }
}
```

Koduoti lauką:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Laukti bendrosios būsenos pasikeitimo:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Sąsaja

- `frame`: `Frame` ir `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, taip pat kadrų tipai, vėliavos, klaidos kodai, nustatymų identifikatoriai ir dydžio konstantos.
- `head`: `PendingHead`, `HeadFragErr` ir `MAX_EMPTY_FRAG`, inkrementalviai sujungti per `CONTINUATION` antraščių blokus pagal baitų ribą ir tuščių kadrų biudžetą.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` ir `ENTRY_OVERHEAD`, trailerio segmento patikra `trailer_ok`, Huffman kodavimas ir dekodavimas perkeliami iš `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` ir `wait`.
- `mux`: kliento ir serverio bendras ryšio multipleksavimo būsenų automatas (`conn::{Conn, Slot, Role, Fail}`), priėmimo langas ir kredito skaičiavimas (`flow::{ConnFlow, StreamFlow}`), srautų identifikatorių erdvė (`id::StreamId`), išeinančių kadrų eilė (`out::{Out, MAX_PENDING_CTRL}`), masinio rašymo užduotys (`pump::{Writer, write_pump}`, palaikantys automatinį `Unsupported` grįžimą prie sekos) ir srauto valdymo kūno siuntimas (`send::{Env, SendSlot, SendEnd, send_body}`).
