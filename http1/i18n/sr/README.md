[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![енглески](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![поједностављени кинески](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio — заједнички бајтовни слој за фракционисање HTTP/1.1 за клијент и сервер.

Оба смера парсе исти формат линија, па се безбедносно осетљиво језгро парсања чува само једном: раздвајање поља у линијама, прозор за претходно читање, декодирање chunked преноса и спајање поља везе/фракционисања. Табела токена из RFC 9110 и скенирање контролних бајтова потичу из [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) и деле се са HTTP/2 и HTTP/3. Сваки слој протокола задржава само своју почетну линију, стратегију смера и мапирање грешака.

## Кључне карактеристике

- Заједничко скенирање контролних бајтова проверава по осам бајтова у једном кораку машинске речи; табела токена генерише се при компајлирању.
- И имена поља и вредности поља представљају интервале бајтова у прозору за читање; раздвајање поља не копира садржај.
- Прозор за читање само помера позицију потрошеног без премештања бајтова; цело заглавље се директно раздваја у приказ без копирања унутар истог блока.
- Једини инкрементални скенер заглавља држи курсор линије, одређивање CRLF-а и празних линија, бројач поља и два горња ограничења; клијент и сервер пружају само почетну линију, стратегију смера и конструисање грешака.
- Спајање поља `Connection`, `Content-Length` и `Transfer-Encoding` реализује се једном у овом crate-у; обе стране само бирају стратегију за дуплиране дужине и непознато кодирање.
- chunked декодер чува само стање машине; прозор за читање, пренос и истекање времена обезбеђује веза.
- Једна врста грешке разликује кријумчарење, грешке протокола, поља, прекорачење ограничења, EOF, истекање времена и неуспех преноса; обе стране сопствено мапирају на своје грешке.
- Зависи само од `hio_buf`, `hio_exec` и `hio_trait`, без везивања за конкретан пренос или циклус догађаја.

## Употреба

Раздвајање поља из једне линије:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name и field.val позајмљују улазне бајтове.
```

Читање заглавља преко било ког преноса који реализује `AsyncReadRent`, а затим читање chunked тела:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Наставите да попуњавате прозор за читање док не садржи цело заглавље, а затим га издвојите.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Предајте бајтове позивачу, а затим их потрошите.
  body.consume(cnt);
}
```

## Интерфејси

- Грамматика: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Интервали: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Спајање фракционисања: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Прозор за читање: `Recv`.
- Скенирање заглавља：`HeadScan`、`HeadLine`。
- Тело：`BodyMode`、`BodyReader`、`H1Cfg`、`DEFAULT_MAX_HEAD_LEN`。
- Грешке：`FrameErr`、`TXT_BARE_LF`，као и заједнички текстуални садржај `text` за клијент и сервер。
