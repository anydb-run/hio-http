[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engelsk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![forenkla kinesisk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Felles HTTP/1.1-bytelagsramming for klient og tenar i hio.

Begge retningane analyserer same linjeformat, slik at den tryggleikskritiske analysekjernen finst berre éin gong: oppdeling av feltlinjer, førelesevindauge, chunked-overføringsdekoding og samantrekking av tilkoplings- og rammingsfelt. Token-tabellen og skanninga av kontrollbyte frå RFC 9110 kjem frå [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) og blir delte med HTTP/2 og HTTP/3. Kvart protokollag beheld berre sin eigen startlinje, retningsstrategi og feilkartlegging.

## Hovudtrekk

- Den felles skanninga av kontrollbyte vurderer åtte byte om gongen i maskinord; token-tabellen genererast under kompilering.
- Både feltname og feltverdi er byteintervall i lesevindauget; oppdeling av felt kopierer ikkje innhaldet.
- Lesevindauget flyttar berre fram den konsumerte posisjonen utan å flytte byte; heile hovudet blir delt opp direkte til nullkopi-vyar i same blokk.
- Den einaste inkrementelle hovudskannaren held orden på linjekursor, avgjerdar for CRLF og tomme linjer, felttal og to grenseverdiar. Klient og tenar leverer berre startlinje, retningsstrategi og feilkonstruksjon.
- Feltsamantrekking for `Connection`, `Content-Length` og `Transfer-Encoding` blir utført éin gong i denne crate-en; begge endar vel berre strategi for duplisert lengd og ukjend coding.
- Chunked-dekodaren lagrar berre tilstandsautomaten; lesevindauge, overføring og tidsavbrot blir levert av tilkoplinga.
- Éin feiltype skil mellom smuggling, protokollfeil, feltfeil, overskriding av grenser, EOF, tidsavbrot og overføringsfeil; kvar side kartlegg feila til sine eigne feiltypar.
- Berre avhengig av `hio_buf`, `hio_exec` og `hio_trait`, utan binding til ein bestemt overføring eller hendingssløyfe.

## Bruk

Del opp ei feltlinje:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name og field.val lånar byte frå inndata.
```

Les hovudet frå ein vilkårleg `AsyncReadRent`-overføring, og les deretter chunked-liknaren:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Fyll lesevindauget kontinuerleg til det inneheld heile hovudet, og del deretter ut hovudet.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Gje bytea til kallaren, og konsumér dei deretter.
  body.consume(cnt);
}
```

## Grensesnitt

- Grammatikk: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Intervall: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Rammingsamantrekking: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Lesevindauge: `Recv`.
- Hovudskanning: `HeadScan`, `HeadLine`.
- Liknar: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Feil: `FrameErr`, `TXT_BARE_LF` og den felles `text`-teksten for klient og tenar.
