[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angličtina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Zjednodušená čínština](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitivy formátu linky HTTP/2 sdílené klientem a serverem hio.

Sdružuje části, které musí být na obou stranách shodné: HPACK podle RFC 7541, kódování a dekódování rámů podle RFC 9113 a generátor generací na jednom jádře. Pro vyrovnávací paměť se jednotně používá `hio_buf::LocalBuf`; dekodovaná pole a náplň rámů odkazují na okno pro čtení přenosu a již se nekopírují. Moduly jsou na sobě nezávislé a volající importuje pouze potřebné části.

## Klíčové vlastnosti

- Statická tabulka HPACK se generuje během kompilace; kódování běžně používaných polí vyžaduje pouze jediné vyhledání v tabulce, bez skenování ani alokace.
- Tabulka Huffmanových kódů pochází z `hio_http_base`; při dekódování 12bitová rychlá tabulka najednou dekoduje jeden až dva symboly, u dlouhých kódů se přechází na standardní dekódování po jednotlivých bitech. Kontrolují se doplňovací bity, vložený EOS i horní mez pro rozbalení.
- Dynamická tabulka soustřeďuje bajty položek do jediného `LocalBufMut` a pouze pro deskriptory udržuje kruhový index; řetězec hashů názvů umožňuje přesnou shodu i shodu pouze podle názvu jediným průchodem.
- Dekodér spotřebuje celý blok hlaviček, i když překročí limit stanovený volajícím, čímž zajišťuje synchronizaci sdílené dynamické tabulky s protějškem; překročení limitu způsobí selhání pouze příslušného toku.
- Čtečka rámů znovu využívá stejné okno pro čtení; úplné rámce se přímo rozdělí na pohledy do okna, malé rámce nezvyšují počet čtení ani nevyžadují samostatnou alokaci.
- Generátor generací zaznamenává generaci pomocí `Cell<u64>`; čekající nejprve nahradí generaci a poté se zaregistrují, takže změny stavu mezi kontrolou a registrací neztratí probuzení.
- Každé čekání si udržuje vlastní uzel; více čekajících, kteří sdílejí stejný probouzeč úloh, se navzájem nebudou probouzet ani rušit.
- Spoléhá se pouze na `hio_buf`, `hio_sync` a `hio_trait` a není vázán na konkrétní přenos ani smyčku událostí.

## Použití

Tři moduly lze importovat samostatně. Čtení jednoho rámce:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx je libovolný přenos implementující AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id a frame.payload
}
```

Dekódování bloku požadavkových hlaviček:

```rust
use hio_h2::hpack::HpackDecoder;

// raw je úplný blok hlaviček uložený v LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size odpovídá hodnotě header list size z RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name a field.val jsou pohledy do LocalBuf.
  }
}
```

Kódování jednoho pole:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Čekání na změnu sdíleného stavu:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Rozhraní

- `frame`: `Frame` a `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame` a konstanty pro typy rámů, příznaky, kódy chyb, identifikátory nastavení a velikosti.
- `head`: `PendingHead`, `HeadFragErr` a `MAX_EMPTY_FRAG`, podle maximální velikosti v bytech a rozpočtu prázdných rámů postupně skládají bloky hlaviček přesahující `CONTINUATION`.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` a `ENTRY_OVERHEAD`; ověření koncové části provádí `trailer_ok`. Huffmanovo kódování a dekódování jsou znovu exportovány z `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len` a `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` a `wait`.
- `mux`: společný stavový automat multipleksování spojení pro klienta i server (`conn::{Conn, Slot, Role, Fail}`), přijímací okno a měření úvěru (`flow::{ConnFlow, StreamFlow}`), prostor identifikátorů toků (`id::StreamId`), fronta odchozích rámů (`out::{Out, MAX_PENDING_CTRL}`), úlohy hromadného zápisu (`pump::{Writer, write_pump}`, s automatickým postupným přechodem na `Unsupported`) a odesílání těles toků s řízením toku (`send::{Env, SendSlot, SendEnd, send_body}`).
