[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engelsk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Kinesisk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

HTTP/1.1-inndeling på byttenivå som deles mellom klient og server i hio.

Begge retninger tolker samme linjeformat, og derfor beholdes det kun én sikkerhetssensitiv parserkjerne: feltdeling av linjer, forhåndsting-vindu, chunket overføringsdekoding og fold av tilkoblings-/inndelingsfelt. RFC 9110 token-tabell og skanning av kontrollbyte kommer fra [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) og deles med HTTP/2 og HTTP/3. Hvert protokollnivå beholder kun sin egen startlinje, retningsstrategi og feiltilordning.

## Kjerneegenskaper

- Den felles skanningen av kontrollbyte vurderer åtte byte per maskinord, og token-tabellen genereres ved kompileringstid.
- Feltnavn og feltverdier er begge byteintervall i lesevinduet; feltdeling kopierer ikke innhold.
- Lesevinduet framskytter kun posisjonen for forbrukt data uten å flytte byte; et komplett hode deles direkte inn i nullkopierings-visninger i samme blokk.
- Den eneste inkrementelle hodeskanneren beholder linjekursor, CRLF- og tomrute-bestemmelse, felttellere og to grenser; klient og server tilfører kun startlinje, retningsstrategi og feilkonstruksjon.
- Fold av `Connection`, `Content-Length` og `Transfer-Encoding` implementeres én gang i denne crateen; begge endene velger kun strategier for gjentatte lengder og ukjente kodinger.
- Chunket-dekoderen lagrer kun tilstandsmaskinen; lesevinde, overføring og tidsutløp leveres av tilkoblingen.
- Én feiltype skiller mellom smuggling, protokoll, felt, overskridelse, EOF, tidsutløp og overføringsfeil; hver side tilordner til sine egne feiltyper.
- Avhenger kun av `hio_buf`, `hio_exec` og `hio_trait`; ingen binding til spesifikk overføring eller hendelseløkke.

## Bruk

Dele en linje med felter:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name og field.val låner inndata-byte.
```

Les hode på en vilkårlig `AsyncReadRent`-overføring, deretter chunket brødtekst:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Fortsett å fyll lesevinduet til det inneholder et komplett hode, deretter dele ut hodet.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Håndover byte til kalleren og forbruk deretter.
  body.consume(cnt);
}
```

## Grensesnitt

- Grammatikk: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Intervall: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Inndelingsfold: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Lesevinde: `Recv`.
- Hodeskan: `HeadScan`, `HeadLine`.
- Brødtekst: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Feil: `FrameErr`, `TXT_BARE_LF`, samt felles `text`-tekster for klient og server.
