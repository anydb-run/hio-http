[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angleze](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Kinezisht e thjeshtë](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Stratifikimi i shtresës së byte-ve HTTP/1.1, i përbashkët klientit dhe serverit të hio.

Anët e dyja analizojnë të njëjtin format të rrjetit, prandaj bërthama e analizës, e ndjeshme ndaj sigurisë, mbahet vetëm një herë: ndarja e rreshtave të fushave, dritarja e leximit paraprak, dekodimi i transmetimit chunked dhe bashkimi i fushave të lidhjes/stratifikimit. Tabella e token-eve sipas RFC 9110 dhe skanimi i byte-ve kontrolluese vijnë nga [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), të përbashkëta me HTTP/2 dhe HTTP/3. Çdo shtresë protokollit mban vetëm rreshtin e vet fillestar, strategjinë e drejtimit dhe hartimin e gabimeve.

## Karakteristikat kryesore

- Skanimi i përbashkët i byte-ve kontrolluese vlerëson tetë byte njëherësh sipas fjalës së makinës; tabela e token-eve gjenerohet në kohën e kompilimit.
- Emrat dhe vlerat e fushave janë intervale byte-ash mbi dritaren e leximit; ndarja e fushave nuk kopjon përmbajtjen.
- Dritarja e leximit zhvendos vetëm pozicionin e konsumuar pa zhvendosur byte-at; koka e plotë ndahet drejtpërdrejt në pamje zero-kopjim të të njëjtit bllok.
- Skeneri i vetëm incremental i kokës mban kursoren e rreshtit, përcaktimin e CRLF dhe rreshtit bosh, numërimin e fushave dhe dy kufijtë; klienti dhe serveri ofrojnë vetëm rreshtin fillestar, strategjinë e drejtimit dhe ndërtimin e gabimeve.
- Bashkimi i fushave `Connection`, `Content-Length` dhe `Transfer-Encoding` zbatohet një herë brenda këtij crate; të dyja anët zgjedhin vetëm strategjinë për gjatësinë e përsëritur dhe kodimin e panjohur.
- Dekoduesi chunked mban vetëm makinën e gjendjeve; dritarja e leximit, transmetimi dhe skadencia ofrohen nga lidhja.
- Një lloj i vetëm gabimi dallon kontrabandimin, protokollin, fushën, tejkalimin e kufirit, EOF-në, skadencën dhe dështimin e transmetimit; secila anë i harton ato në gabimet e veta.
- Varet vetëm nga `hio_buf`, `hio_exec` dhe `hio_trait`, pa u lidhur me një transmetim ose cikël eventesh konkret.

## Përdorimi

Ndarja e fushave të një rreshti:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name dhe field.val huazojnë byte-at e hyrjes.
```

Leximi i kokës mbi çdo transmetim `AsyncReadRent`, pastaj leximi i trupit chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Mbush vazhdimisht dritaren e leximit derisa të përmbajë kokën e plotë, pastaj nxirr kokën.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Dërgo byte-at te thirrësi, pastaj konsumoji.
  body.consume(cnt);
}
```

## Interfaçat

- Gramatika: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Intervalet: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Bashkimi i stratifikimit: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Dritarja e leximit: `Recv`.
- Skanimi i kokës: `HeadScan`, `HeadLine`.
- Trupi: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Gabimet: `FrameErr`, `TXT_BARE_LF`, si dhe teksti i përbashkët `text` për klientin dhe serverin.
