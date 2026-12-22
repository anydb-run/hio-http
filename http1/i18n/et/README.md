[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Lihtsustatud hiina keel](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio kliendi ja serveri ühine HTTP/1.1 baititasandi raamimine.

Mõlemad suunad tõlgendavad sama joonformaati, seega hoiatakse turvasensitiivset tõlgendamistuumi ainult ühes eksemplaris: väljade ridade lõhestamine, eelloenguaken, chunked edastuse dekodeerimine ning ühenduse ja raamimise väljade kokkupanek. RFC 9110 tokenite tabel ja kontrollbaitide skaneerimine pärinevad moodulist [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) ning on ühised HTTP/2 ja HTTP/3 protokollidega. Iga protokollikiht hoiab ainult oma algusrea, suunapoliitikat vea mappimist.

## Põhijooned

- Ühine kontrollbaitide skaneerimine hindab masinasõna põhjal korraga kaheksat baiti; tokenite tabel genereeritakse kompilatsiooni ajal.
- Nii väljanimed kui väljaväärtused on loendusakasnal asuvad baitide vahemikud; väljade lõhestamisel sisu ei kopeerita.
- Loendusaken nihutab ainult juba tarbitud positsiooni ega teisalda baite; täielik päis lõhestatakse otse ühe ja sama mälu ploki nullkopeerimisvaateks.
- Ainus inkrementaalne päiseskanner hoiab rea kursorit, CRLF-i ja tühja rea tuvastamist, väljade loendit ning kahte ülempiiri; klient ja server pakuvad ainult algusrea, suunapoliitika vea konstrueerimise.
- `Connection`-, `Content-Length`- ja `Transfer-Encoding`-väljade kokkupanek realiseeritakse selles crate'is üksnes korra; mõlemad pooled valivad ainult korduvate pikkuste ja tundmatute kodeeringute poliitika.
- Chunked dekodeerija salvestab ainult olekumasina; loendusaken, edastus ja aegumisaeg tulevad ühendusest.
- Üksainus veatüüp eristab salajast edastamist, protokoli-, välja- ja ülempiirivead, EOF-i, aegumist ja edastusetõrkeid; mõlemad pooled mappivad need omale vastavatele veadel.
- Sõltub ainult `hio_buf`-ist, `hio_exec`-ist ja `hio_trait`-ist, ilma konkreetse edastusmeetodi või sündmustsükliga sidumata.

## Kasutamine

Ühe rea väljade lõhestamine:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name ja field.val laenavad sisendbaitidest.
```

Päise lugemine mis tahes `AsyncReadRent` edastuskanalil ja seejärel chunked keha lugemine:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Täida järjepidevalt loendusakasnet, kuni see sisaldab täielikku päist, ja lõhesta seejärel päis välja.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Anna baitid kutsele üle ja tarbi need seejärel.
  body.consume(cnt);
}
```

## Liidesed

- Süntaks: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Vahemikud: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Raamimise kokkupanek: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Loendusaken: `Recv`.
- Päiseskaneerimine: `HeadScan`, `HeadLine`.
- Keha: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Vead: `FrameErr`, `TXT_BARE_LF` ning kliendi ja serveri ühised `text` tekstid.
