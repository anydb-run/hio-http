[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angol](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Egyszerűsített kínai](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

A hio kliens és szerver által közösen használt HTTP/2 sorkialakítási primitívjei.

Egy helyen gyűjti mindkét fél számára kötelezően azonos részeket: az RFC 7541 HPACK-ot, az RFC 9113 keretkódolását és -dekódolását, valamint az egymagos generációs broadcast kaput. A puffereléshez egységesen a `hio_buf::LocalBuf` szolgál; a dekódolt mezők és a keretterhek a továbbítási olvasási ablakra mutatnak, így nincs szükség további másolásra. A modulok egymástól függetlenek, a hívó fél csak az igényelt részeket vonja be.

## Főbb jellemzők

- A HPACK statikus táblázata fordításkor generálódik; a gyakran használt mezők kódolásához mindössze egyetlen táblázat-keresési egyeztetés szükséges, szkennelés és allokáció nélkül.
- A Huffman-táblázat a `hio_http_base` modulból származik; a dekódoláshoz használt 12 bites gyors táblázat egyszerre egy vagy két szimbólumot old fel, a hosszú kódoknál pedig szabványos bitenkénti dekódolásra tér vissza. A kitöltőbitek, a beágyazott EOS és a kibontási felső határ ellenőrzésre is kerül.
- A dinamikus táblázat az összes bejegyzésbájtot egyetlen `LocalBufMut`-ben tartja, és csak a leírókhoz vezet körkörös indexet; a nevek hash-lánca miatt mind a pontos egyeztetés, mind a kizárólag név szerinti egyeztetés mindössze egyetlen átvizsgálást igényel.
- A dekódoló a hívó fél által megszabott felső határ túllépése esetén is elfogyasztja a teljes fejlécblokkot, így biztosítva a megosztott dinamikus táblázat szinkronban maradását a másik oldallal; a határ túllépése csak az érintett áramlatot teszi sikertelenné.
- A keretolvasó ugyanazt az olvasási ablakot használja újra: a teljes kereteket közvetlenül az ablak nézeteire bontja, így a kis keretek nem növelik az olvasások számát, és nem igényelnek külön allokációt.
- A generációs broadcast kapu a generációs számot `Cell<u64>`-ben tartja; a várakozók előbb frissítik a generációs számot, majd regisztrálnak, így a regisztráció és az ellenőrzés között bekövetkező állapotváltozásoknál a felébresztés nem marad el.
- Minden várakozás külön csomópontot tart; ugyanazt a feladatfelébresztőt használó több várakozás sem ébreszti fel, sem nem törli egymást.
- Csak a `hio_buf`, a `hio_sync` és a `hio_trait` modulokra támaszkodik, nem kötődik konkrét hálózati továbbításhoz vagy eseményhurokhoz.

## Használat

A három modul külön-külön is bevonható. Egy keret olvasása:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// Az rx tetszőleges AsyncReadRent továbbítási eszköz.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id és frame.payload
}
```

A kérés fejlécblokkjának dekódolása:

```rust
use hio_h2::hpack::HpackDecoder;

// A raw a teljes fejlécblokk LocalBuf tartalma.
let mut dec = HpackDecoder::new();
// A max_list_size megegyezik az RFC 9113 6.5.2 pontján szereplő header list size értékkel.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // A field.name és a field.val LocalBuf nézetek.
  }
}
```

Egy mező kódolása:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Megosztott állapotváltozás várakozása:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Interfészek

- `frame`: `Frame` és `FrameReader`, valamint `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, továbbá a kerettípusok, jelzők, hibakódok, beállítási azonosítók és méretállandók.
- `head`: a `PendingHead`, a `HeadFragErr` és a `MAX_EMPTY_FRAG` – a bájtkorlát és az üres keret-keret alapján fokozatosan összekapcsolt, `CONTINUATION`-okon átterjedő fejlécblokkok.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` és `ENTRY_OVERHEAD`; a zárószakasz ellenőrzése: `trailer_ok`; a Huffman-kódolást és -dekódolást a `hio_http_base` exportálja újra: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` és `wait`.
- `mux`: az ügyfél és a szerver által közösen használt kapcsolati multiplexáló állapotgép (`conn::{Conn, Slot, Role, Fail}`), a fogadóablak és a kreditmérés (`flow::{ConnFlow, StreamFlow}`), az áramazonosító-terület (`id::StreamId`), a kimeneti keretsor (`out::{Out, MAX_PENDING_CTRL}`), a tömeges írófeladatok (`pump::{Writer, write_pump}`, az `Unsupported` automatikus sorozatos visszalépésének támogatásával), valamint az áramirányítású törzsküldés (`send::{Env, SendSlot, SendEnd, send_body}`).
