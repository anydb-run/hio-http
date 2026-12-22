[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Kurdî](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Çarçovekirina qata byte-ê ya HTTP/1.1 ku ji bo client û servera hio bi hevpar tê bikaranîn.

Her du alî heman formata xêzan şîrove dikin; ji ber vê yekê ji bo navoka şîrovekirinê ya ewlehî-hesasker tenê yek guhertoyê tê parastin: parçekirina rêzên qadan, pencereya xwendina pêşîn, şîfrekirina veguhastina chunked û kurtkirina qadên girêdanê/çarçovekirinê. Tabloya tokenan a RFC 9110 û skanekirina byte-ên kontrolê ji [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) tên standin û bi HTTP/2 û HTTP/3 re tên parvekirin. Her qata protokolê tenê rêza destpêkê, stratejiya aliyê û nexşandina xeletiyên xwe diparêze.

## Taybetmendiyên bingehîn

- Skankirina bi hevpar a byte-ên kontrolê li gorî peyva makîneyê di carekê de heşt bytean dinirxîne; tabloya tokenan di dema derxistina kodê de tê çêkirin.
- Navê qadê û nirxa qadê her du jî navberên byte-ê yên li ser pencereya xwendinê ne; dema qad tên parçekirin naverok nayê kopîkirin.
- Pencereya xwendinê tenê cihê xerckirî pêş dibe û bytean naşîne; serlêdana temam rasterast wekî dîtinên sifir-kopî yên heman parçeyê tê parçekirin.
- Skankerekî yekane yê zêdekirina serlêdanê kursora rêzê, diyarkirina CRLF û rêza vala, hejmara qadan û du sînoran dihewîne; client û server tenê rêza destpêkê, stratejiya aliyê û avakirina xeletiyê peyda dikin.
- Kurtkirina qadên `Connection`、`Content-Length` û `Transfer-Encoding` di vê crate-ê de tenê carekê tê pêkanîn; her du alî tenê stratejiyên ji bo dirêjahiya dubare û coding-ên nenas hilbijêrin.
- Şîfrekera chunked tenê makîneya rewşê diparêze; pencereya xwendinê, veguhastin û dema bendê ji aliyê girêdanê ve tên peyda kirin.
- Tîpêkeke yekane ya xeletiyê cudahiya veşartina veqetandî, protokol, qad, derbasbûna sînor, EOF, dema bendê û têkçûna veguhastinê nîşan dide; her du alî wan li gorî xeletiyên xwe dinexşînin.
- Tenê bi `hio_buf`、`hio_exec` û `hio_trait` ve girêdayî ye û bi veguhastineke taybet an çerxa bûyeran re nayê girêdan.

## Bikaranîn

Parçekirina qadên rêzekê:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name û field.val byte-ên têketinê deyn dikin.
```

Li ser her veguhastineke `AsyncReadRent` serlêdanê bixwînin, paşê naveroka chunked bixwînin:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Pencereya xwendinê bi berdewamî tijî bikin heta ku serlêdana temam tê de be, paşê serlêdanê derxin.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Byte-an bidin aliyê bangker û paşê wan xerckirin.
  body.consume(cnt);
}
```

## Navgîn

- Dengbêjî: `is_tchar`、`is_token`、`field_split`、`trim_ows`、`check_trailer`、`has_bad_ctl`、`has_bad_field_ctl`、`find_byte`、`find_lf`、`find_colon`。
- Navber: `Span`、`HeaderSpan`、`HeaderView`、`Field`、`INLINE_SPAN_CNT`。
- Parçebûna çarçoveyan: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Penceraya xwendinê: `Recv`.
- Skankirina serlêdanê: `HeadScan`, `HeadLine`.
- Laşê naverokê: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Xeletî: `FrameErr`, `TXT_BARE_LF`, herwiha nivîsên `text` ên ku client û server bi hev re bi kar tînin.
