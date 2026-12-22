[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Cineg Symleiddiedig](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Rhaniad byte-lefel HTTP/1.1 a rennir rhwng cleient a gweinydd hio.

Dadansoddir yr un fformat llinellau ym mhob cyfeiriad, felly dim ond un copi o'r craidd dadansoddi sy'n sensitif i ddiogelwch a ddelir: rhannu llinellau maes, ffenestr rhagddarllen, dadgodiad trosglwyddo chunked a chryno meysydd cysylltiad/rhaniad. Daw tabl tocynnau RFC 9110 ac arolygu byteiau rheoli o [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), ac maent yn cael eu rhannu â HTTP/2 a HTTP/3. Dim ond ei linell gychwyn, ei strategaeth cyfeiriadol a'i mapio gwallau ei hun y mae pob haen protocol yn eu cadw.

## Nodweddion craidd

- Mae'r arolygu byteiau rheoli a rennir yn gwirio wyth byte ar y tro yn unigol, ac mae'r tabl tocynnau yn cael ei gynhyrchu yn ystod cyfieithu.
- Mae enwau maes a gwerthoedd maes ill dau yn gyfyngiadau byteiau ar y ffenestr ddarllen; nid yw rhannu meysydd yn copïo'r cynnwys.
- Mae'r ffenestr ddarllen yn symud ymlaen i'r safle a ddefnyddiwyd yn unig heb symud byteiau; mae'r penodau cyfan yn cael eu rhannu'n uniongyrchol yn olygfeydd sero-gopïo o'r un darlled.
- Mae'r unig arolygydd penodau cynyddol yn dal cyfrifiadur llinell, canfod CRLF a llinellau gwag, cyfrif meysydd a dau derfyn; dim ond y llinell gychwyn, y strategaeth cyfeiriadol a'r adeiladu gwallau y mae'r cleient a'r gweinydd yn eu darparu.
- Mae cryno meysydd `Connection`, `Content-Length` a `Transfer-Encoding` yn cael ei weithredu unwaith yn y crate hwn; dim ond y strategaeth ar gyfer hydau ailadroddus a chodio anhysbys y mae'r ddwy ochr yn eu dewis.
- Mae'r dadgodydd chunked yn cadw'r peiriant cyflwr yn unig; y ffenestr ddarllen, y trosglwyddiad a'r amserorau yn cael eu darparu gan y cysylltiad.
- Mae un math o wall yn gwahaniaethu rhwng smyglu, protocol, maes, gorbeniad, EOF, amseror a methiant trosglwyddo; mae pob ochr yn mapio hynny i'w gwallau ei hun.
- Nid yw'n dibynnu ond ar `hio_buf`, `hio_exec` a `hio_trait`, heb gysylltu ag unrhyw drosglwyddiad neu gylch digwyddiadau penodol.

## Defnydd

Rhannu llinell o feysydd:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// Mae field.name a field.val yn benthyg o'r byteiau mewnbwn.
```

Darllen y penodau ar unrhyw drosglwyddiad `AsyncReadRent`, yna darllen y corff chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Parhau i lenwi'r ffenestr ddarllen nes bod y penodau cyfan ynddi, yna tynnu'r penodau allan.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Rhoi'r byteiau i'r galwch, yna eu defnyddio.
  body.consume(cnt);
}
```

## Rhyngwynebau

- Gramadeg: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Cyfyngiadau: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Cryno rhaniad: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Ffenestr ddarllen: `Recv`.
- Arolygu penodau: `HeadScan`, `HeadLine`.
- Corff: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Gwallau: `FrameErr`, `TXT_BARE_LF`, a'r testun `text` a rennir rhwng y cleient a'r gweinydd.
