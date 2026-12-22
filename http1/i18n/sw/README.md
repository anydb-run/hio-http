[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Kiingereza](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Kichina Kiarahisi](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Fremu ya tabaka la baiti la HTTP/1.1 inayotumika kwa pamoja na mteja na seva za hio.

Upande wote wawili huchanganua mfumo uleule wa uandishi wa mistari, hivyo kiini cha uchanganuzi chenye usalama muhimu hushikiliwa kwa nakala moja tu: ugawaji wa mistari ya viwango, dirisha la kusoma mapema, utenganishaji wa uhamishaji wa chunked, na upangaji wa viwango vya muunganisho/fremu. Orodha ya tokeni za RFC 9110 na ukaguzi wa baiti za udhibiti hutokana na [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), na hutumiwa kwa pamoja na HTTP/2 na HTTP/3. Kila tabaka la itifaki hushikilia tu mstari wake wa kuanzia, sera ya mwelekeo, na uunganishaji wa makosa.

## Sifa kuu

- Ukaguzi wa pamoja wa baiti za udhibiti huhitimisha baiti nane kwa wakati mmoja kulingana na ukubwa wa neno la mashine, na orodha ya tokeni hutengenezwa wakati wa uundaji.
- Jina la kiwango na thamani yake vyote ni vipindi vya baiti kwenye dirisha la kusoma; ugawaji wa viwango haubadilishi maudhui.
- Dirisha la kusoma linasogea tu kuelekea sehemu iliyotumiwa bila kuhamisha baiti, na kichwa kikamilifu hugawanywa moja kwa moja kuwa maoni ya zero-copy ya sehemu moja.
- Changanuzi pekee cha kuongeza cha kichwa hushikilia alama ya mstari, uamuzi wa CRLF na mstari mtupu, idadi ya viwango, na mipaka miwili; mteja na seva hutoa tu mstari wa kuanzia, sera ya mwelekeo, na uundaji wa makosa.
- Upangaji wa viwango vya `Connection`, `Content-Length` na `Transfer-Encoding` hutekelezwa mara moja ndani ya crate hii; pande zote mbili huchagua tu sera ya urefu unaojirudia na coding isiyojulikana.
- Utenganishaji wa chunked huhifadhi tu mashine ya hali; dirisha la kusoma, uhamishaji na muda wa kusubiri hutolewa na muunganisho.
- Aina moja ya kosa hutofautisha upandikizaji, itifaki, kiwango, kupita kikomo, EOF, muda wa kusubiri na kushindwa kwa uhamishaji; kila upande huunganisha kosa hilo na la yake mwenyewe.
- Hutegemea tu `hio_buf`, `hio_exec` na `hio_trait`, na haiunganishwi na uhamishaji mahususi au mzunguko wa matukio.

## Matumizi

Kugawanya mstari wa viwango:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name na field.val vinakopa baiti za ingizo.
```

Soma kichwa kwenye uhamishaji wowote wa `AsyncReadRent`, kisha soma mwili wa chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Endelea kujaza dirisha la kusoma hadi liwe na kichwa kikamilifu, kisha toa kichwa hicho.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Peleka baiti kwa mteja, kisha zitumie.
  body.consume(cnt);
}
```

## Vizio

- Utungaji: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Vipindi: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Upangaji wa fremu: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Dirisha la kusoma: `Recv`.
- Ukaguzi wa kichwa: `HeadScan`, `HeadLine`.
- Mwili: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Makosa: `FrameErr`, `TXT_BARE_LF`, pamoja na maandishi ya `text` yanayotumika kwa pamoja na mteja na seva.
