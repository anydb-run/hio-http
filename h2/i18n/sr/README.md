[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engleski](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Kineski (jednostavni)](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitivi HTTP/2 formatu linije koji zajedno koriste klijent i server hio.

Okuplja delove koje obe strane moraju da usklade: RFC 7541 HPACK, RFC 9113 kodiranje i dekodiranje okvira, kao i generacijski broadcast-gate na jednoj jezgri. Baferi se ujednačeno koriste preko `hio_buf::LocalBuf`; dekodirana polja i teret okvira ukazuju na prozor za čitanje prenosa, bez dodatnog kopiranja. Moduli su međusobno nezavisni, pa pozivači uvoze samo ono što im treba.

## Ključne karakteristike

- Statička tabela HPACK-a generiše se u vreme kompajliranja; kodiranje često korišćenih polja zahteva samo jedno pretraživanje tabele — bez skeniranja i alokacije.
- Huffman-ova tabela potiče iz `hio_http_base`; dekodiranje pomoću 12-bitne brze tabele otkriva odjednom jedan do dva simbola, dok se za duže kodove prelazi na standardno po-bitno dekodiranje; proveravaju se popunjavajući bitovi, ugrađeni EOS i gornja granica ekspanzije.
- Dinamička tabela drži bajtove stavki u jednom `LocalBufMut`, a za deskriptore održava samo kružni indeks; lanac heširanja imena omogućava da i potpno podudaranje i podudaranje samo po imenu zahtevaju samo jedan prolazak.
- Dekoder, čak i kada prekorači granicu koju je postavio pozivač, konzumira ceo blok zaglavlja, čime se osigurava sinhronizacija deljene dinamičke tabele sa drugom stranom; prekoračenje dovodi samo do neuspeha odgovarajućeg toka.
- Čitač okvira ponovo koristi isti prozor za čitanje; ceo okvir se direktno seče u prikaz prozora, a mali okviri ne povećavaju broj čitanja niti zahtevaju zasebnu alokaciju.
- Generacijski broadcast-gate koristi `Cell<u64>` za beleženje generacije; čekaoci najpre zamenjuju generaciju, a zatim se registruju, pa se promene stanja između provere i registracije ne gube — buđenje nije izbačeno.
- Svako čekanje drži nezavisan čvor, pa više čekanja koja dele isti budič zadatka neće se međusobno buđiti ni otkaživati.
- Zavisnosti su isključivo `hio_buf`, `hio_sync` i `hio_trait`, bez vezivanja za konkretan prenos niti petlju događaja.

## Korišćenje

Sva tri modula mogu se uvoziti pojedinačno. Čitanje jednog okvira:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx je proizvoljan AsyncReadRent prenos.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id i frame.payload
}
```

Dekodiranje bloka zahtevnog zaglavlja:

```rust
use hio_h2::hpack::HpackDecoder;

// raw je ceo blok zaglavlja kao LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size odgovara header list size iz RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name i field.val su prikazi LocalBuf.
  }
}
```

Kodiranje jednog polja:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Čekanje na promenu deljenog stanja:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Interfejs

- `frame`: `Frame` i `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, kao i konstante za tip okvira, zastavicu, kod greške, identifikator podešavanja i veličine.
- `head`: `PendingHead`, `HeadFragErr` i `MAX_EMPTY_FRAG` — inkrementalno spajanje bloka zaglavlja koji prelaze preko `CONTINUATION` kadrova, prema gornjem bajtnom limitu i budžetu praznih kadrova.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` i `ENTRY_OVERHEAD`; provera repa `trailer_ok`; Huffman kodiranje i dekodiranje se ponovo izvoze iz `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` i `wait`.
- `mux`: mašina stanja multiplexinga konekcije zajednička za klijenta i server (`conn::{Conn, Slot, Role, Fail}`), primarni prozor i merenje kredita (`flow::{ConnFlow, StreamFlow}`), prostor identifikatora tokova (`id::StreamId`), red izlaznih kadrova (`out::{Out, MAX_PENDING_CTRL}`), zadataci za grupisano pisanje (`pump::{Writer, write_pump}`, sa automatskim redoslednim povlačenjem prilikom `Unsupported`) i slanje sadržaja uz kontrolu toka (`send::{Env, SendSlot, SendEnd, send_body}`).
