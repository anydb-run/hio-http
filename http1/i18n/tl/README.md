[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Ingles](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Simpleng Tsino](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Hio: byte-layer framing na pinagbabahagian ng client at server sa HTTP/1.1.

Pinapaparsing sa parehong direksyon ang iisang line format, kaya isang kopya lamang ang pinapanatili sa security-sensitive na parsing kernel: paghihiwalay ng field line, pre-read window, chunked transfer decoding, at pag-fold ng connection/framing fields. Ang RFC 9110 token table at control-byte scanning ay galing sa [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), at pinagbabahagian ng HTTP/2 at HTTP/3. Ang bawat protocol layer ay nagpapanatili lamang ng sarili nitong start line, direksyon policy, at error mapping.

## Mga Pangunahing Katangian

- Ang pinagbabahagiang control-byte scanning ay sumusuri ng walong byte sa isang machine word, at ang token table ay nabubuo sa compile time.
- Ang field name at field value ay mga byte range sa read window; hindi kinokopya ang nilalaman kapag hinahati ang mga field.
- Ang read window ay sumusulong lamang sa consumed position at hindi inililipat ang mga byte; ang buong header ay direktang nahahati sa zero-copy view ng iisang block.
- Ang nag-iisang incremental header scanner ay may hawak na line cursor, CRLF at blank line detection, field count, at dalawang limit; ang client at server ay nagbibigay lamang ng start line, direksyon policy, at error construction.
- Ang field folding ng `Connection`, `Content-Length`, at `Transfer-Encoding` ay isang beses na ipinapatupad sa crate na ito; sa magkabilang dulo, pinipili lamang ang policy para sa duplicated length at unknown coding.
- Ang chunked decoder ay nag-iimbak lamang ng state machine; ang read window, transfer, at timeout ay ibinibigay ng connection.
- Isang error type ang naghihiwalay sa smuggling, protocol, field, limit exceeded, EOF, timeout, at transfer failure; ang magkabilang panig ay nagmamapa nito sa sarili nilang error.
- Uumaasa lamang sa `hio_buf`, `hio_exec`, at `hio_trait`; hindi nakatali sa partikular na transfer o event loop.

## Paggamit

Paghihiwalay ng isang linya ng mga field:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// Ang field.name at field.val ay naghihiram sa input bytes.
```

Basahin ang header sa anumang `AsyncReadRent` transfer, tapos basahin ang chunked body:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Patuloy na punan ang read window hanggang sa maglaman ito ng buong header, tapos hiwalayin ang header.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Ibigay ang mga byte sa caller, tapos i-consume.
  body.consume(cnt);
}
```

## Mga Interface

- Grammar: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Range: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Framing fold: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Read window: `Recv`.
- Header scan: `HeadScan`, `HeadLine`.
- Body: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Error: `FrameErr`, `TXT_BARE_LF`, at ang `text` na mensaheng pinagbabahagian ng client at server.
