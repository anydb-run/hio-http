[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Hrvatski](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitivi HTTP/2 žičanog formata zajednički za klijentsku i poslužiteljsku stranu hio-a.

Zbira dijelove koje obije strane moraju održati konzistentnost: RFC 7541 HPACK, kodiranje/dekodiranje okvira po RFC 9113 te generacijska broadcast vrata na jezgri. Buferski prostori uniformno koriste `hio_buf::LocalBuf`; dekodirani polja i opterećenje okvira upućuju na prozor za čitanje prijenosa, bez dodatnog kopiranja. Moduli su međusobno neovisni; pozivač uvozi samo potrebne dijelove.

## Ključne značajke

- HPACK statična tablica generira se u vremenu kompilacije; kodiranje često korištenih polja zahtijeva samo jednu pretragu tablice – bez skeniranja ni dodjele.
- Huffmanove tablice dolaze iz `hio_http_base`; dekodiranje koristi 12-bitnu brzu tablicu koja u jednom potezu dekodira jedan do dva simbola, a dugi kodovi vraćaju se na standardno bit-po-bit dekodiranje; popunjavanje, ugrađeni EOS i gornja granica raspakivanja provjeravaju se.
- Dinamična tablica centralizira bajtove stavki u jedinstvenom `LocalBufMut`-u i održava samo prstenasti indeks za deskriptore; hash lanac imena omogućuje da točno podudarenje i podudarenje samo imena zahtijevaju jednu pretragu.
- Dekoder konzumira cjeloviti blok zaglavlja čak i ako premaši gornju granicu pozivača, čime se osigurava sinhronizacija zajedničke dinamične tablice s drugom stranom; prelazak granice uzrokuje samo neuspjeh odgovarajućeg toka.
- Čitač okvira ponovno koristi isti prozor za čitanje; cjeloviti okvirovi izravno se isjeku kao pregledi prozora, a manji okvirovi ne povećavaju broj očitavanja niti zahtijevaju zasebnu dodjelu.
- Generacijska broadcast vrata koriste `Cell<u64>` za bilježenje generacije; čekatelji prvo zamijene generaciju pa se registriraju, pri čemu promjene stanja između provjere i registracije ne gube buđenje.
- Svakog čekanja drži neovisni čvor; višestruka čekanja koja dijele isti probuđivač zadataka ne bude ni ne poništavaju jedno drugo.
- Ovisi samo o `hio_buf`, `hio_sync` i `hio_trait`, bez veze s konkretnim prijenosom ni petljom događaja.

## Uporaba

Tri modula mogu se uvesti odvojeno. Očitavanje jednog okvira:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx je proizvoljan AsyncReadRent prijenos.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id i frame.payload
}
```

Dekodiranje zaglavljskog bloka zahtjeva:

```rust
use hio_h2::hpack::HpackDecoder;

// raw je cjeloviti zaglavljski blok LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size je veličina liste zaglavlja iz RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name i field.val su pregledi LocalBuf-a.
  }
}
```

Kodiranje jednog polja:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Čekanje na promjenu zajedničkog stanja:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Sučelje

- `frame`: `Frame` i `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, te tipovi okvira, zastavice, kodovi grešaka, identifikatori postavki i konstante dimenzija.
- `head`: `PendingHead`, `HeadFragErr` i `MAX_EMPTY_FRAG`; postepeno spaja zaglavljske blokove preko `CONTINUATION` okvira u skladu s gornjom granicom po bajtovima i kvotom praznih okvira.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` i `ENTRY_OVERHEAD`, provjera zadnjeg dijela `trailer_ok`, Huffmanovo kodiranje/dekodiranje ponovno izvozeno iz `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` i `wait`.
- `mux`: strojevi stanja za multipleksiranje veza zajednički klijentu i poslužitelju (`conn::{Conn, Slot, Role, Fail}`), prozori primanja i mjerenje kredita (`flow::{ConnFlow, StreamFlow}`), prostor identifikatora tokova (`id::StreamId`), redovi izlaznih okvira (`out::{Out, MAX_PENDING_CTRL}`), zadaci grupnog ispisivanja (`pump::{Writer, write_pump}`, s automatskim redoslijednim povlačenjem za `Unsupported`) te slanje sadržaja uz kontrolu protoka (`send::{Env, SendSlot, SendEnd, send_body}`).
