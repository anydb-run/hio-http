[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engels](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Eenvoudige Chinees](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Die HTTP/1.1-obyeklaagraamdeling wat deur hio se kliënt- en bedienerkant gedeel word.

Albei rigtings ontleed dieselfde lynformaat, en daarom word die veiligheidsensitiewe ontleedingskern net een keer behou: veldlynsegmentering, voorafleesvenster, chunked-oordragdekodering en die saamvou van verbindings-/raamvelds. Die RFC 9110-token-tabel en beheerbyte-skandering kom van [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) en word met HTTP/2 en HTTP/3 gedeel. Elke protokolvlak behou slegs sy eie beginlyn, rigtingstrategie en fouttoewysing.

## Kernkenmerke

- Die gedeelde beheerbyte-skandering bepaal agt byte per masjiinwoord; die token-tabel word tydens kompilasie gegenereer.
- Sowel veldname as veldwaardes is byteintervalle op die leesvenster; veldsegmentering kopieer nie inhoud nie.
- Die leesvenster bevorder slegs die verbruikte posisie en verskuif nie bytes nie; die volledige kop word direk in nul-kopie-aansigte van dieselfde blok opgesny.
- Die enigste inkrementele kopscanner hou die lynkursor, CRLF- en leëlynbesluite, veldtelling en twee maksimumlimiete by; die kliënt en bediener verskaf slegs die beginlyn, rigtingstrategie en foutkonstruksie.
- Die saamvou van `Connection`, `Content-Length` en `Transfer-Encoding` word een keer in hierdie crate geïmplementeer; albei kante kies slegs strategieë vir herhalende lengtes en onbekende koderings.
- Die chunked-dekoderer behou slegs die toestandsmasjien; die leesvenster, oordrag en timeout word deur die verbinding verskaf.
- Enkele fouttipe onderskei smugelaarstryk, protokol-, veld- en limietfoute, EOF, timeout en oordragfoute; elke kant map dit na sy eie foute.
- Hang slegs af van `hio_buf`, `hio_exec` en `hio_trait`; is nie aan 'n spesifieke oordrag- of gebeurtenislus gekoppel nie.

## Gebruik

Sny 'n veldlyn op:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name en field.val leen die invoerbytes.
```

Lees die kop oor enige `AsyncReadRent`-oordrag en lees daarna die chunked-lyf:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Vul die leesvenster voortdurend totdat dit die volledige kop bevat, en sny dan die kop uit.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Gee die bytes aan die aanroeper en verbruik dit dan.
  body.consume(cnt);
}
```

## Koppelvlak

- Grammatika: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Intervalle: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Raamdeling en saamvou: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Leesvenster: `Recv`.
- Kopscanner: `HeadScan`, `HeadLine`.
- Lyf: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Foute: `FrameErr`, `TXT_BARE_LF`, asook die `text`-teks wat deur die kliënt en bediener gedeel word.
