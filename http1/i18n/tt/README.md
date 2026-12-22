[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Гадилештерелгән чинә](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio клиент һәм сервер өчен уртак HTTP/1.1 байт катламын кадрларга бүлү.

Ике юнәлештә дә бер үк сызык форматы аңлап алына, шуңа күрә иминлеккә сизгер аңлап алу өзәге бер генә күчермәдә саклана: кыр юлларын бүлү, алдан уку тәрәзәсе, chunked күчерүне декодлау һәм тоташу/кадрлау кырларын кысу. RFC 9110 токеннар таблицасы белән контроль байтларны сканерлау [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) проектыннан килә һәм HTTP/2, HTTP/3 белән уртак кулланыла. Һәр протокол катламы үзенең башлангыч юлын, юнәлеш стратегиясен һәм хаталар картасын гына саклый.

## Төп үзенчәлекләр

- Уртак контроль байтларны сканерлау машина сүзе буенча берьюлы сигез байтны тикшерә, токеннар таблицасы исә компиляция вакытында төзелә.
- Кыр исеме дә, кыр кыйммәте дә уку тәрәзәсендәге байтлар диапазоны булып тора; кырларны бүлгәндә эчтәлек күчерелми.
- Уку тәрәзәсе байтларны күчермичә, кулланылган урынга гына алга күчә; тулы башлык биредән бер үк өлешкә нуль күчерүле күренешләр итеп бүленә.
- Бердәнбер инкременталь башлык сканеры юл курсорын, CRLF һәм буш юлны билгеләүне, кырлар санын һәм ике максималь чикне саклый; клиент белән сервер башлангыч юлны, юнәлеш стратегиясен һәм хаталарны төзү ысулын гына бирә.
- `Connection`, `Content-Length` һәм `Transfer-Encoding` кырларын кысу бу crate эчендә бер тапкыр гына гамәлгә ашырыла, ике як та кабатланган озынлык белән билгесез coding өчен стратегияне генә сайлый.
- chunked декодеры хәл машинасын гына саклый; уку тәрәзәсен, күчерүне һәм вакыт чиген тоташу тәэмин итә.
- Бер генә хата төре контрабанда, протокол, кыр, чиктән ашу, EOF, вакыт чиге һәм күчерү уңышсызлыгын аера; ике як та аларны үз хаталарына карталаштыра.
- `hio_buf`, `hio_exec` һәм `hio_trait` гына таяна, конкрет күчерү яки вакыйгалар циклына бәйләнми.

## Куллану

Бер юл кырларын бүлү:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name белән field.val кереш байтларын кәрәзлек итеп куллана.
```

Теләсә нинди `AsyncReadRent` күчерүеннән башлыкны укып, аннары chunked тәнне уку:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Тулы башлык булганчы уку тәрәзәсен тутыру, аннары башлыкны аерып алу.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Байтларны чакыручы якка биреп, аннары аларны кулланып бетерү.
  body.consume(cnt);
}
```

## Интерфейслар

- Грамматика：`is_tchar`、`is_token`、`field_split`、`trim_ows`、`check_trailer`、`has_bad_ctl`、`has_bad_field_ctl`、`find_byte`、`find_lf`、`find_colon`。
- Аралыклар：`Span`、`HeaderSpan`、`HeaderView`、`Field`、`INLINE_SPAN_CNT`。
- Кадерләп җыеп кую：`Framing`、`FramingErr`、`ContentLenPolicy`。
- Укыу тәрәзәсе：`Recv`。
- Башбелгечне сканерлау：`HeadScan`、`HeadLine`。
- Төп өлеш：`BodyMode`、`BodyReader`、`H1Cfg`、`DEFAULT_MAX_HEAD_LEN`。
- Хаталар：`FrameErr`、`TXT_BARE_LF`，клиент һәм сервер өчен уртак `text` мәтене。
