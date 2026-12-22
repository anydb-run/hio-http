[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angličtina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Zjednodušená čínština](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitíva formátu linky HTTP/2 spoločné pre klienta aj server hio.

Zoskupuje časti, ktoré musia byť na oboch stranách konzistentné: HPACK podľa RFC 7541, kódovanie a dekódovanie rámikov podľa RFC 9113 a generátorové brány s generáciami na jednom jadre. Na vyrovnávacie pamäte sa jednotne používa `hio_buf::LocalBuf`; dekodované polia a nálož rámikov odkazujú na okno čítania prenosu, takže sa už nekopírujú. Moduly sú navzájom nezávislé a volajúci importuje iba potrebné časti.

## Hlavné vlastnosti

- Statická tabuľka HPACK sa generuje v čase kompilácie; kódovanie bežných polí vyžaduje iba jedno dohľadanie v tabuľke, bez skenovania ani alokácie.
- Tabuľka Huffmanovho kódovania pochádza z `hio_http_base`; pri dekódovaní 12-bitová rýchla tabuľka dekoduje naraz jeden až dva symboly, pri dlhých kódoch sa prechádza na štandardné dekódovanie po bitoch. Doplňovacie bity, vložený EOS a horná hranica rozbaľovania sa všetky overujú.
- Dynamická tabuľka sústreďuje bajty položiek do jedného `LocalBufMut` a iba pre deskriptory udržiava kruhový index. Reťazec hashov názvov umožňuje, aby presné aj len menové zhody prebehli iba jednou iteráciou.
- Dekodér spotrebuje celý blok hlavičiek aj pri prekročení horného limitu stanoveného volajúcim, čím zabezpečuje synchronizáciu zdieľanej dynamickej tabuľky s druhou stranou; prekročenie limitu spôsobí zlyhanie iba príslušného toku.
- Čítačka rámikov opakovane používa rovnaké okno čítania; úplné rámiky sa priamo rozdelia na pohľady do okna, malé rámiky nezvyšujú počet čítaní ani si nevyžadujú samostatnú alokáciu.
- Generátorová brána používa `Cell<u64>` na zaznamenanie generácie; čakajúci najprv nahradí generáciu a potom sa zaregistruje, takže zmeny stavu medzi kontrolou a registráciou nestratia prebudenie.
- Každé čakanie si uchováva samostatný uzol; viaceré čakania zdieľajúce rovnaký prebúdzací prostriedok úloh sa navzájom neprebúdzajú ani nezrušujú.
- Spolieha sa iba na `hio_buf`, `hio_sync` a `hio_trait` a nie je viazaný na konkrétny prenos ani eventový cyklus.

## Použitie

Tieto tri moduly možno importovať samostatne. Čítanie jedného rámika:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx je ľubovoľný prenos implementujúci AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id a frame.payload
}
```

Dekódovanie bloku požiadavkových hlavičiek:

```rust
use hio_h2::hpack::HpackDecoder;

// raw je úplný blok hlavičiek typu LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size zodpovedá hodnote header list size z RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name a field.val sú pohľady typu LocalBuf.
  }
}
```

Kódovanie poľa:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Čakanie na zmenu zdieľaného stavu:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Rozhranie

- `frame`: `Frame` a `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, ako aj konštanty typov rámikov, príznakov, kódov chýb, identifikátorov nastavení a veľkostí.
- `head`：`PendingHead`, `HeadFragErr` a `MAX_EMPTY_FRAG`, podľa limitu v bajtoch a rozpočtu na prázdne rámce postupne spájajú bloky hlavičiek cez `CONTINUATION`.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` a `ENTRY_OVERHEAD`; overovanie koncového segmentu `trailer_ok`. Huffmanovo kódovanie a dekódovanie sa reexportujú z `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` a `wait`.
- `mux`：spoločný pre klienta a servera stavový automat multipleksovania pripojenia (`conn::{Conn, Slot, Role, Fail}`), príjmové okno a meranie kreditov (`flow::{ConnFlow, StreamFlow}`), priestor identifikátorov tokov (`id::StreamId`), front odchozích rámcov (`out::{Out, MAX_PENDING_CTRL}`), úlohy hromadného zápisu (`pump::{Writer, write_pump}`, s automatickým postupným prechodom na `Unsupported`) a odosielanie obsahu s riadením toku (`send::{Env, SendSlot, SendEnd, send_body}`).
