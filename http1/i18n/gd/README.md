[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Beurla](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Sìneach shìmplidh](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Roinneadh frèamachaidh sreath bhìotais HTTP/1.1 a tha co-roinnte eadar neach-dèiligidh agus frithealaiche hio.

Tha an dà thaobh a' mìneachadh an aon fhoirmat sreatha, agus mar sin chan eil ach aon chridhe mìneachaidh a tha cugallach a thaobh tèarainteachd air fhàgail: sgoltadh shreathan-raoin, uinneag ro-leughaidh, dì-chòdachadh gluasaid chunked agus dì-chruinneachadh raointean ceangail/frèamachaidh. Tha clàr token RFC 9110 agus sgrùdadh bhìotan-smachd bho [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), air an co-roinn le HTTP/2 agus HTTP/3. Chan eil gach sreath-phròtacail a' cumail ach a sreath-tòiseachaidh fhèin, a phoileasaidh stiùiridh fhèin agus a mhapadh mearachdan fhèin.

## Prìomh fheartan

- Tha an sgrùdadh co-roinnte air bhìotan-smachd a' dearbhadh ochd bhìotan aig an aon àm a rèir facal-inneil, agus thèid clàr token a gineadh aig àm compaileachaidh.
- Tha ainmean raoin agus luachan raoin le chèile nan eadar-amais bhìotan air an uinneag leughaidh; chan eil sgoltadh raoin a' dèanamh leth-bhreac den t-susbaint.
- Chan eil an t-uinneag leughaidh ach a' gluasad air adhart chun an t-suidheachaidh a chaidh a chaitheamh, gun bhìotan a ghluasad; thèid an ceann-lìn iomlan a sgoltadh gu seallaidhean gun leth-bhreac anns an aon bhloighe.
- Tha an aon sgrùdaiche ceann-lìn àrdachail a' cumail suidheachadh-sreath, dearbhadh CRLF agus loidhne fhalamh, àireamh raoin agus dà chrìoch; chan eil neach-dèiligidh is frithealaiche a' solarachadh ach an sreath-tòiseachaidh, a phoileasaidh stiùiridh agus togail mearachdan.
- Tha dì-chruinneachadh raointean `Connection`, `Content-Length` agus `Transfer-Encoding` air a choileanadh aon uair sa crate seo; chan eil an dà thaobh ach a' taghadh poileasaidh airson fad dùblaichte agus coding neo-aithnichte.
- Chan eil an dì-chòdaiche chunked a' cumail ach an inneal-staid; tha uinneag leughaidh, gluasad agus àm-sgaoilte air an solarachadh leis a' cheangal.
- Tha aon sheòrsa mearachd a' dèanamh eadar-dhealachadh eadar smùid, pròtacal, raon, crìoch-sàrachadh, EOF, àm-sgaoilte agus teip-gluasaid; tha gach taobh gan mapadh gu na mearachdan aca fhèin.
- Chan eil e an urra ach ri `hio_buf`, `hio_exec` agus `hio_trait`, gun a bhith ceangailte ri gluaisad no lùb thachartasan sònraichte.

## Cleachdadh

Sgar na fiolan aon loidhne:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// Bidh field.name agus field.val a' toirt iasaid de bhaithean ion-chuir.
```

Leugh na ceannachdan air gluaisad `AsyncReadRent` sam bith, an uair sin leugh a' chorp chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Lìon an uinneag-lughaidh gus am bi an ceannachd slàn ann, an uair sin sgaraich e.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Thoir na baithean don neach-gairm, an uair sin cleachd iad.
  body.consume(cnt);
}
```

## Eadar-aghaidh

- Gràmar: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Raon: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Laghachadh fhrèam: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Uinneag-lughaidh: `Recv`.
- Sganaig cheannachdan: `HeadScan`, `HeadLine`.
- Prìomh-chorp: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Mearachdan: `FrameErr`, `TXT_BARE_LF`, agus an teacsa `text` a th' aig an neach-cleachdaidh is an frithealaiche còmhla.
