[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angleščina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Preproščena kitajščina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitivi za obliko podatkovnih linij HTTP/2, ki jih skupaj uporabljata odjemalec in strežnik hio.

Na enem mestu združuje dele, ki morajo biti pri obeh straneh enaki: HPACK iz RFC 7541, kodiranje in dekodiranje okvirjev iz RFC 9113 ter generacijska oddajna vrata na enem jedru. Za medpomnilnike se enotno uporablja `hio_buf::LocalBuf`, dekodirana polja in koristna telesa okvirjev pa kažejo na okno za branje prenosa, zato se ne kopirajo več. Moduli so med seboj neodvisni, klicalec pa vključi le tiste dele, ki jih potrebuje.

## Ključne značilnosti

- Statična tabela HPACK se ustvari že med prevajanjem, zato je za kodiranje pogosto uporabljenih polj potrebna le ena poizvedba v tabeli, brez pregledovanja in alokacij.
- Tabela Huffman izvira iz `hio_http_base`; dekodiranje z 12-bitno hitro tabelo naenkrat razreši en do dva simbola, za dolge kode pa se preklopi na standardno dekodiranje po bitih. Preverjajo se dodatni bit, vgrajeni EOS in zgornja meja razširjanja.
- Dinamična tabela zbirka bajtov zapisov shrani v en sam `LocalBufMut`, pri čemer se za deskriptorje vzdržuje le krožni indeks; verige hashov imen omogočajo, da tako natančno ujemanje kot ujemanje samo po imenu zahtevata le en prehod.
- Tudi če dekodirnik preseže omejitev, ki jo določi klicalec, prebere celoten blok glavne glave, s čimer zagotovi sinhronizacijo skupne dinamične tabele s pošiljateljem; prekoračitev povzroči neuspeh le ustreznega toka.
- Bralnik okvirjev ponovno uporablja isto okno za branje; popolni okvir se neposredno razdeli na poglede okna, majhni okvirji pa ne povečajo števila branj niti ne zahtevajo ločenih alokacij.
- Generacijska oddajna vrata z `Cell<u64>` beležijo generacijo; čakajoči najprej prevzamejo generacijo in se nato registrirajo, zato spremembe stanja, ki se zgodijo med preverjanjem in registracijo, ne povzročijo izgube prebujanja.
- Vsako čakanje uporablja lasten vozel, zato več čakanj, ki skupaj uporabljajo isti prebujalec nalog, ne prebudi ali prekliče drug drugega.
- Odvisen je le od `hio_buf`, `hio_sync` in `hio_trait`, ne pa tudi od določenega prenosa ali cikla dogodkov.

## Uporaba

Tri module je mogoče vključiti ločeno. Branje enega okvirja:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx je poljuben prenos, ki implementira AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id in frame.payload
}
```

Dekodiranje bloka zahtevkovne glave:

```rust
use hio_h2::hpack::HpackDecoder;

// raw je celoten blok glavne glave v LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size ustreza vrednosti header list size iz RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name in field.val sta pogleda na LocalBuf.
  }
}
```

Kodiranje polja:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Čakanje na spremembo skupnega stanja:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Vmesniki

- `frame`: `Frame` in `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame` ter konstante za vrste okvirjev, zastavice, kode napak, oznake nastavitev in velikosti.
- `head`：`PendingHead`, `HeadFragErr` in `MAX_EMPTY_FRAG`, postopno sestavljanje blokov glavnic, ki presegajo okvire `CONTINUATION`, po omejitvi v bajtih in proračunu praznih okvirjev.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` in `ENTRY_OVERHEAD`; preverjanje končnega dela `trailer_ok`, kodiranje in dekodiranje Huffman pa sta ponovno izvožena iz `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` in `wait`.
- `mux`：stanje multipleksiranja povezav, skupno za odjemalca in strežnika (`conn::{Conn, Slot, Role, Fail}`), sprejemno okno in merjenje kredita (`flow::{ConnFlow, StreamFlow}`), prostor identifikatorjev tokov (`id::StreamId`), čakalna vrsta izhodnih okvirjev (`out::{Out, MAX_PENDING_CTRL}`), opravila množičnega pisanja (`pump::{Writer, write_pump}`, samodejni zaporedni povratek pri `Unsupported`) ter pošiljanje vsebine s kontrolo pretoka (`send::{Env, SendSlot, SendEnd, send_body}`).
