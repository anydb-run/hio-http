[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engelska](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Förenklad kinesiska](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

HTTP/2-linjeprotokollprimitiver som delas mellan hio-klient och hio-server.

Den samlar de delar som båda parter måste hålla synkroniserade: RFC 7541 HPACK, RFC 9113-ramkodning och -avkodning samt generationsbaserade broadcast-gates på en enda kärna. Buffertar använder enhetligt `hio_buf::LocalBuf`; avkodade fält och ramnyttolaster pekar direkt mot överföringens läsningfönster utan kopiering. Modulerna är oberoende av varandra, och anroparen inkluderar endast de delar som behövs.

## Huvuddrag

- HPACK:s statiska tabell genereras vid kompilering. Kodning av vanliga fält kräver en enda tabellsökning utan skanning eller allokering.
- Huffman-tabellen kommer från `hio_http_base`; avkodningen använder en 12-bitars snabbtabell för att lösa upp ett till två symboler i ett steg, medan långa koder faller tillbaka på specifikationsenlig bitvis avkodning. Fyllnadsbitar, inbäddad EOS och expansionsgränser valideras alla.
- Dynamiska tabellen samlar posternas bytes i en enda `LocalBufMut` och upprätthåller endast ett cirkulärt index för deskriptorer. Namnens hashkedjor gör att både exakta matchningar och matchningar enbart på namn kräver en enda genomgång.
- Avkodaren konsumerar hela headerblocket även om anroparens gräns överskrids, vilket säkerställer att den delade dynamiska tabellen förblir synkroniserad med den andra parten. Överskridande gör endast att den aktuella strömmen misslyckas.
- Ramavläsaren återanvänder samma läsningfönster. Hela ramar delas direkt upp i vyer av fönstret; små ramar ökar inte antalet läsningar och allokeras inte separat.
- Generationsbaserade broadcast-gates använder `Cell<u64>` för att spåra generationer. Väntande processer ersätter först generationen och registrerar sig sedan; statusändringar som inträffar mellan kontrollen och registreringen missas inte och utlöser väckning.
- Varje väntan innehar en egen nod. Flera väntande processer som delar samma uppgiftsväckare väcker eller avbryter inte varandra.
- Beroende enbart av `hio_buf`, `hio_sync` och `hio_trait`, ej bundet till någon specifik överföring eller händelseloop.

## Användning

De tre modulerna kan inkluderas separat. För att läsa en ram:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx är vilken AsyncReadRent-överföring som helst.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id och frame.payload
}
```

För att avkoda ett begäransheaderblock:

```rust
use hio_h2::hpack::HpackDecoder;

// raw är en komplett LocalBuf med headerblocket.
let mut dec = HpackDecoder::new();
// max_list_size motsvarar header list size i RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name och field.val är LocalBuf-vyer.
  }
}
```

För att koda ett fält:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

För att vänta på en ändring i delad status:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Gränssnitt

- `frame`: `Frame` och `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame` samt konstanter för ramtyper, flaggor, felkoder, inställningsidentifierare och storlekar.
- `head`: `PendingHead`, `HeadFragErr` och `MAX_EMPTY_FRAG`, inkrementell sammansättning av huvudblock över `CONTINUATION` enligt bytegräns och budget för tomma ramar.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` och `ENTRY_OVERHEAD`. Kontroll av efterföljande segment via `trailer_ok`. Huffman-kodning och -avkodning exporteras om från `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` och `wait`.
- `mux`: anslutningsmultiplexerings tillståndsmaskin gemensam för klient och server (`conn::{Conn, Slot, Role, Fail}`), mottagningsfönster och kreditmätning (`flow::{ConnFlow, StreamFlow}`), strömidentifieringsutrymme (`id::StreamId`), utgående ramkö (`out::{Out, MAX_PENDING_CTRL}`), uppgifter för bulkutskrift (`pump::{Writer, write_pump}`, med automatisk sekventiell nedgradering vid `Unsupported`) och flödeskontrollerad kroppssändning (`send::{Env, SendSlot, SendEnd, send_body}`).
