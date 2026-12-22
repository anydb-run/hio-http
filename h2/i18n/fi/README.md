[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Englanti](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Yksinkertaiskiina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio:n asiakkaan ja palvelimen yhteiset HTTP/2:n viivamuotojen alkeisoperaatiot.

Se kokoaa yhteen osat, joiden molempien osapuolten on oltava yhdenmukaisia: RFC 7541:n HPACK, RFC 9113:n kehyksien koodaus ja dekoodaus sekä yhden ytimen sukupolvilähetysportti. Puskureina käytetään yhtenäisesti `hio_buf::LocalBuf`-tyyppiä; dekoodatut kentät ja kehyksen hyötykuorma viittaavat suoraan siirron lukuintervalliin ilman kopiointia. Moduulit ovat toisistaan riippumattomia, joten kutsuja voi tuoda käyttöön vain tarvitsemansa osat.

## Keskeiset ominaisuudet

- HPACK:n staattinen taulukko generoidaan käännösvaiheessa. Tavallisimpien kenttien koodaukseen tarvitaan vain yksi taulukon haku – ei skannausta eikä allokointia.
- Huffman-taulukko tulee moduulista `hio_http_base`; dekoodauksessa 12-bittinen pikataulukko purkaa kerralla yhden tai kaksi symbolia, ja pitkille koodeille käytetään standardin mukaista bitikohtaista dekoodausta. Täytteen bitit, sisäänrakennetut EOS-merkit ja purkamisen ylärajat tarkistetaan.
- Dynaamisessa taulukossa kaikki tietueiden tavut keskitetään yhteen `LocalBufMut`-puskuriin, ja vain kuvauksille ylläpidetään rengasindeksiä. Nimien hashilista mahdollistaa sekä täsmä- että pelkän nimivertailun yhdellä läpikäynnillä.
- Dekooderi kuluttaa kokonaisen otsikkopalstan myös silloin, kun se ylittää kutsujan asettaman rajan, jotta jaettu dynaaminen taulukko pysyy synkronissa vastaanottajan kanssa. Rajan ylittyminen aiheuttaa ainoastaan kyseisen virran epäonnistumisen.
- Kehyksenlukija käyttää samaa lukuintervallia uudelleen. Täydelliset kehykset jaetaan suoraan intervallin näkymiksi, joten pienet kehykset eivät lisää lukukertoja eivätkä vaadi erillistä allokointia.
- Sukupolvilähetysportti tallentaa sukupolven `Cell<u64>`-kentässä. Odottajat päivittävät ensin sukupolven ja rekisteröityvät vasta sen jälkeen, joten tarkistuksen ja rekisteröinnin välillä tapahtuneet tilamuutokset eivät aiheuta herätysten menettämistä.
- Jokainen odotus pitää hallussaan oman solmun, joten useat odottajat, jotka jakavat saman tehtävän herättimen, eivät herätä tai keskeytä toisiaan.
- Riippuu ainoastaan moduuleista `hio_buf`, `hio_sync` ja `hio_trait` eikä sido itseään tiettyyn siirrotapaan tai tapahtumakierteeseen.

## Käyttö

Kolmea moduulia voidaan tuoda käyttöön erikseen. Kehyksen lukeminen:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx on mikä tahansa AsyncReadRent-siirto.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id ja frame.payload
}
```

Pyyntöotsikkopalstan dekoodaus:

```rust
use hio_h2::hpack::HpackDecoder;

// raw on kokonainen otsikkopalsta LocalBuf-tyypissä.
let mut dec = HpackDecoder::new();
// max_list_size vastaa RFC 9113:n kohdan 6.5.2 otsikkolistan kokoa.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name ja field.val ovat LocalBuf-näkymiä.
  }
}
```

Kentän koodaus:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Jaetun tilan muutoksen odotus:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Rajapinnat

- `frame`：`Frame` ja `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame` sekä kehysten tyypit, liput, virhekoodit, asetustunnisteet ja koon vakiot.
- `head`: `PendingHead`, `HeadFragErr` ja `MAX_EMPTY_FRAG` yhdistävät asteittain päällysteblokit yli `CONTINUATION`-kehysten bittimääräisen ylärajan ja tyhjien kehysten budjetin mukaisesti.
- `hpack`：`HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` ja `ENTRY_OVERHEAD`, trailerin tarkistus `trailer_ok`, Huffman-koodaus ja -purku uudelleeneksportoidaan moduulista `hio_http_base`：`huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`：`Gate::new`, `ver`, `bump` ja `wait`.
- `mux`: Yhteinen yhteyden monikanavaisuuden tilakone asiakkaalle ja palvelimelle (`conn::{Conn, Slot, Role, Fail}`), vastaanottoikkuna ja luottomäärän seuranta (`flow::{ConnFlow, StreamFlow}`), virtatunnisten tila (`id::StreamId`), lähtevien kehysten jono (`out::{Out, MAX_PENDING_CTRL}`), eräkirjoitustehtävät (`pump::{Writer, write_pump}`, tukee automaattista järjestyspalautusta tilassa `Unsupported`) ja virtakontrollin sisältöviestien lähetys (`send::{Env, SendSlot, SendEnd, send_body}`).
