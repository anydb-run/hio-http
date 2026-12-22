[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engelska](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Förenklat kinesiska](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Byte- och frameskikt för HTTP/1.1, gemensamt för klient och server i hio.

I båda riktningarna parsas samma trådformat, varmed den säkerhetskänsliga parserkärnan behålls som en enda kopia: fält- och raduppdelning, föräsningsfönster, chunked-överföringsavkodning samt hopfällning av anslknings- och frameskiktsfält. RFC 9110 token-tabell och kontrollbyteskaning hämtas från [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) och delas med HTTP/2 och HTTP/3. Varje protocolskikt behåller endast sin startrad, riktningstrategi och felmappning.

## Huvudfunktioner

- Den gemensamma kontrollbyteskaningen bedömer åtta byte per maskinord, och token-tabellen genereras vid kompileringssteg.
- Fältnamn och fältvärden är byteintervall på läsfönstret; fältuppdelning kopierar inte innehållet.
- Läsfönstret avancerar endast den konsumerade positionen utan att flytta byte; en komplett header delas direkt upp i nollkopia-vyer över samma block.
- Den enda inkrementella headerskanneren innehåller radpekare, CRLF- och tomradavgränsning, fältantal samt två gränser; klient och server tillhandahåller bara startrad, riktningstrategi och felkonstruktion.
- Hopfällning av fälten `Connection`, `Content-Length` och `Transfer-Encoding` implementeras en gång i detta crate; båda endar väljer bara strategi för upprepad längd och okänd coding.
- Chunked-avkodatoren lagrar endast tillståndsmaskinen; läsfönster, överföring och tidsgräns tillhandahålls av anslutningen.
- En enda feltyp skiljer på smuggling, protokoll, fält, gränsöverskridande, EOF, tidsgräns och överföringsfel; varje sida mappar till sitt eget fel.
- Beroende endast av `hio_buf`, `hio_exec` och `hio_trait`; ingen koppling till specifik överföring eller evenemangsslinga.

## Användning

Dela upp fält i en rad:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name och field.val lånar in byte från indata.
```

Läs header på valfri `AsyncReadRent`-överföring, läs sedan chunked brödtext:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Fortsätt fylla läsfönstret tills det innehåller en komplett header, sedan kliv ur headern.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Överlämna byte till anroparen och konsumer sedan.
  body.consume(cnt);
}
```

## Gränssnitt

- Grammatik: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Intervall: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Frameskikts-hopfällning: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Läsfönster: `Recv`.
- Headerskanning: `HeadScan`, `HeadLine`.
- Brödtext: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Fel: `FrameErr`, `TXT_BARE_LF`, samt gemensam `text`-meddelandetext för klient och server.
