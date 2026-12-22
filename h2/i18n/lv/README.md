[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angļu](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Vienkāršotā ķīniešu](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio klienta un servera kopīgās HTTP/2 līnijas formāta primitīvas.

Tā apvieno tās daļas, kurām abām pusēm jābūt vienādām: RFC 7541 HPACK, RFC 9113 kadru kodēšana un dekodēšana, kā arī viena kodla paaudžu apraides vārti. Buferiem visur tiek izmantots `hio_buf::LocalBuf`; dekodētie lauki un kadru lietderīgā slodze norāda uz pārraides lasīšanas logu, vairs neveicot kopēšanu. Moduļi ir savstarpēji neatkarīgi, un izsaukējs importē tikai nepieciešamās daļas.

## Galvenās īpašības

- HPACK statiskā tabula tiek ģenerēta kompilācijas laikā; bieži lietoto lauku kodēšanai nepieciešama tikai viena tabulas atbilstība, bez skenēšanas vai atmiņas piesaistes.
- Huffman tabula tiek ņemta no `hio_http_base`; dekodēšanā 12 bitu ātrā tabula vienā reizē atšifrē vienu vai divus simbolus, bet garajiem kodiem tiek izmantota standarta dekodēšana pa bitiem; tiek pārbaudīti pildījuma biti, iekļautais EOS un izvērsuma robežas.
- Dinamiskajā tabulā ierakstu baiti tiek koncentrēti vienā `LocalBufMut`, un tikai deskriptoriem tiek uzturēts cilindrisks indekss; nosaukumu hasha ķēde ļauj gan precīzai atbilstībai, gan atbilstībai tikai pēc nosaukuma veikt tikai vienu apgājienu.
- Dekodētājs pat tad, ja tiek pārsniegts izsaukēja ierobežojums, patērē pilnu galvenes bloku, nodrošinot kopīgās dinamiskās tabulas sinhronizāciju ar pretējo pusi; pārsniegums izraisa neveiksmi tikai attiecīgajā plūsmā.
- Kadru lasītājs izmanto vienu un to pašu lasīšanas logu; pilni kadri tiek tieši sadalīti loga skatos, bet mazi kadri nepalielina lasīšanas reižu skaitu un neprasa atsevišķu atmiņas piesaisti.
- Paaudžu apraides vārti izmanto `Cell<u64>`, lai reģistrētu paaudzi; gaidītāji vispirms nomaina paaudzi un pēc tam reģistrējas, tāpēc stāvokļa izmaiņas, kas notiek starp pārbaudi un reģistrāciju, neizraisa modinājuma zudumu.
- Katrs gaidītājs patur neatkarīgu mezglu, tāpēc vairāki gaidītāji, kas kopīgi izmanto vienu uzdevuma modinātāju, neizraisa savstarpēju modināšanu vai atcelšanu.
- Tas balstās tikai uz `hio_buf`, `hio_sync` un `hio_trait`, nevis ir piesaistīts konkrētai pārraidei vai notikumu cilpai.

## Izmantošana

Visus trīs moduļus var importēt atsevišķi. Kadra lasīšana:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx ir jebkura AsyncReadRent pārraide.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id un frame.payload
}
```

Lūguma galvenes bloka dekodēšana:

```rust
use hio_h2::hpack::HpackDecoder;

// raw ir pilns galvenes bloks LocalBuf formātā.
let mut dec = HpackDecoder::new();
// max_list_size atbilst RFC 9113 6.5.2 sadaļā definētajam galvenes saraksta izmēram.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name un field.val ir LocalBuf skati.
  }
}
```

Lauka kodēšana:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Gaidīšana, līdz mainās kopīgais stāvoklis:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Saskarnes

- `frame`: `Frame` un `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, kā arī kadru veidu, karogu, kļūdu kodu, iestatījumu identifikatoru un izmēra konstantes.
- `head`: `PendingHead`, `HeadFragErr` un `MAX_EMPTY_FRAG` — saskaņā ar baitu ierobežojumu un tukšo kadru kvotu pakāpeniski apvienojot galvenes blokus, kas strājas cauri `CONTINUATION`.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` un `ENTRY_OVERHEAD`; pēdējās daļas validācija `trailer_ok`; Huffman kodēšanu un dekodēšanu no jauna eksportē `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` un `wait`.
- `mux`: klienta un servera kopīgais savienojuma multipleksēšanas stāvokļu automāts (`conn::{Conn, Slot, Role, Fail}`), saņemšanas logs un kredīta aprēķins (`flow::{ConnFlow, StreamFlow}`), plūsmu identifikatoru telpa (`id::StreamId`), izejošo kadru rinda (`out::{Out, MAX_PENDING_CTRL}`), masveida rakstīšanas uzdevums (`pump::{Writer, write_pump}`, ar automātisku secīgu atkāpšanos pie `Unsupported`) un plūsmas vadības sūtījuma ķermeņa nosūtīšana (`send::{Env, SendSlot, SendEnd, send_body}`).
