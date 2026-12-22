[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engelsk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Simplificeret kinesisk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

HTTP/1.1-byteafgrænsning på bytelag, som hio-klienten og -serveren deler.

Begge retninger parser samme lineformat, derfor opbevares den sikkerhedskritiske parserkerne kun én gang: opdeling af feltlinjer, forudlæsningsvindue, chunked-overførselsafkodning og sammenfoldning af forbindelses-/afgrænsningsfelter. RFC 9110-token-tabellen og kontrolbyte-scanning stammer fra [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) og deles med HTTP/2 og HTTP/3. Hvert protokollag opbevarer kun sin egen startlinje, retningsstrategi og fejlkortlægning.

## Kernegenskaber

- Den fælles kontrolbyte-scanning checker otte byte ad gangen pr. maskinord, og token-tabellen genereres ved kompileringstid.
- Både felt- og værdinavne er byteintervaller i læsevinduet, og opdelingen af felter kopierer ikke indholdet.
- Læsevinduet flyttes kun frem til den forbrugte position uden at flytte bytes, så hele overskriften opdeles direkte som zero-copy-visninger af den samme blok.
- Den eneste inkrementelle overskriftsscanner gemmer linjekursor, afgørelse af CRLF og tomme linjer, feltantal samt to grænser; klienten og serveren leverer kun startlinje, retningsstrategi og fejlkonstruktion.
- Feltfoldningen af `Connection`, `Content-Length` og `Transfer-Encoding` implementeres kun én gang i denne crate; begge sider vælger kun strategi for gentagen længde og ukendte codinger.
- Chunked-afkoderen gemmer kun tilstandsmaskinen; læsevinduet, overførslen og time-out leveres af forbindelsen.
- En enkelt fejltype skelner mellem smuggling, protokolfel, feltfejl, overskridelse, EOF, time-out og overførselsfejl; begge sider kortlægger dem til deres respektive fejl.
- Afhænger kun af `hio_buf`, `hio_exec` og `hio_trait`, og binder sig ikke til en bestemt overførsel eller eventloop.

## Brug

Opdel en linje med felter:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name og field.val låner bytes fra indgangen.
```

Læs overskriften over enhver `AsyncReadRent`-overførsel, og læs derefter chunked-kroppen:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Fyld løbende læsevinduet, indtil det indeholder hele overskriften, og udskær derefter overskriften.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Overgiv bytes til kaldende kode, og forbrug dem derefter.
  body.consume(cnt);
}
```

## Grænseflader

- Grammatik: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Intervaller: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Afgrænsningsfoldning: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Læsevindue: `Recv`.
- Overskriftsscanning: `HeadScan`, `HeadLine`.
- Krop: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Fejl: `FrameErr`, `TXT_BARE_LF` samt den fælles `text`-tekst for klient og server.
