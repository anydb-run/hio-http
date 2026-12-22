[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Vereenvoudigd Chinees](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

HTTP/1.1-byte-laagframe-indeling die door hio-client en -server wordt gedeeld.

Beide richtingen analyseren hetzelfde draadformaat, waardoor de beveiligingsgevoelige analysekern slechts één keer wordt bijgehouden: opsplitsing van veldregels, voorleesvenster, chunked-overdrachtsdecodering en inklapen van verbins- en framevelden. De token-tabel en de scan op besturingsbytes uit RFC 9110 komen van [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) en worden gedeeld met HTTP/2 en HTTP/3. Elke protocollenlaag houdt alleen haar eigen startregel, richtingsbeleid en foutenmapping.

## Kernkenmerken

- De gedeelde scan op besturingsbytes controleert per machine-woord acht bytes tegelijk; de token-tabel wordt op compileertijd gegenereerd.
- Zowel veldnamen als veldwaarden zijn byte-intervallen op het leesvenster; bij het opsplitsen van velden wordt geen inhoud gekopieerd.
- Het leesvenster verschuift alleen de reeds verwerkte positie zonder bytes te verplaatsen; een volledige kop wordt rechtstreeks opgesplitst in zero-copy-weergaven van hetzelfde blok.
- De enige incrementele kopscanner beheert de regelcursor, CRLF- en lege-regeldetektie, het veldtelling- en de twee limieten; client en server leveren alleen de startregel, het richtingsbeleid en de foutconstructie.
- Het inklappen van de velden `Connection`, `Content-Length` en `Transfer-Encoding` wordt in deze crate één keer geïmplementeerd; beide kanten kiezen alleen een beleid voor herhaalde lengtes en onbekende coderingen.
- De chunked-decoder bewaart alleen de toestandsmachine; leesvenster, transport en time-outs worden door de verbinding geleverd.
- Eén fouttype onderscheidt smuggling, protocol-, veld- en limietfouten, EOF, time-out en transportmislukking; beide kanten mappen deze naar hun eigen fouten.
- Vertrouwt alleen op `hio_buf`, `hio_exec` en `hio_trait`; niet gekoppeld aan een specifiek transport of event loop.

## Gebruik

Een veldregel opsplitsen:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name en field.val lenen de invoerbytes.
```

Koppen lezen via een willekeurige `AsyncReadRent`-transport, daarna de chunked-body:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Het leesvenster continu vullen totdat de volledige kop aanwezig is, daarna de kop eruit snijden.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // De bytes aan de aanroeper doorgeven en daarna verwerken.
  body.consume(cnt);
}
```

## Interfaces

- Grammatica: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Intervallen: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Frame-inklapen: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Leesvenster: `Recv`.
- Kopscan: `HeadScan`, `HeadLine`.
- Body: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Fouten: `FrameErr`, `TXT_BARE_LF`, en de door client en server gedeelde `text`-teksten.
