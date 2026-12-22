[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angļu valoda](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Vienkāršotā ķīniešu valoda](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio klienta un servera kopīgā HTTP/1.1 baitu slāņa sadalīšana kadros.

Abos virzienos tiek analizēts viens un tas pats datu plūsmas formāts, tāpēc drošībai jutīgais analīzes kodols saglabāts tikai vienā eksemplārā: lauku rindu sadalīšana, iepriekšizlasīšanas logs, chunked pārraides dekodēšana un savienojuma/kadru lauku saīsināšana. RFC 9110 tokenu tabula un kontrolbaitu skenēšana ir pārņemta no [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) un koplietojama ar HTTP/2 un HTTP/3. Katra protokola slānis saglabā tikai savu sākuma rindu, virziena politiku un kļūdu kartējumu.

## Galvenās iezīmes

- Kopīgā kontrolbaitu skenēšana ar mašīnvārda izmēru vienlaikus pārbauda astoņus baitus, bet tokenu tabula tiek ģenerēta kompilācijas laikā.
- Lauku nosaukumi un lauku vērtības ir baitu intervāli lasīšanas logā; sadalot laukus, saturs netiek kopēts.
- Lasīšanas logs tikai virza pa priekšā jau patērēto pozīciju, nepārvietojot baitus; pilnīgs virsraksts tiek tieši sadalīts tajā pašā blokā kā nulles kopēšanas skats.
- Eдинственais inkrementālais virsraksta skeneris glabā rindas kursoru, CRLF un tukšas rindas noteikšanu, lauku skaitītāju un divus robežrādītājus; klients un serveris nodrošina tikai sākuma rindu, virziena politiku un kļūdu konstruēšanu.
- `Connection`, `Content-Length` un `Transfer-Encoding` lauku saīsināšana šajā crate tiek realizēta tikai vienreiz; abās pusēs tiek izvēlēta tikai atkārtota garuma un nezināmas kodēšanas politika.
- Chunked dekodētājs glabā tikai stāvokļu automātu; lasīšanas logu, pārraidi un laika limitu nodrošina savienojums.
- Viena kļūdu tipa sistēma atšķir kontrabandu, protokola kļūdas, lauku kļūdas, robežas pārsniegšanu, EOF, laika limitu un pārraides neveiksmi; abas puses katras kartē savas kļūdas.
- Atkarīgs tikai no `hio_buf`, `hio_exec` un `hio_trait`; nav piesaistīts konkrētai pārraidei vai notikumu cilpai.

## Lietošana

Sadalīt rindu ar laukiem:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name un field.val aizņemas no ieejas baitiem.
```

Izlasi virsrakstu no jebkuras `AsyncReadRent` pārraides, pēc tam izlasi chunked ķermeni:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Turpini papildināt lasīšanas logu, līdz tas satur pilnīgu virsrakstu, un tad izvelc virsrakstu.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Nodod baitus izsaukējam un pēc tam tos patērē.
  body.consume(cnt);
}
```

## Saskarnes

- Gramatika: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Intervāli: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Kadru saīsināšana: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Lasīšanas logs: `Recv`.
- Virsraksta skenēšana: `HeadScan`, `HeadLine`.
- Ķermenis: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Kļūdas: `FrameErr`, `TXT_BARE_LF`, kā arī klientam un serverim kopīgais `text` teksts.
