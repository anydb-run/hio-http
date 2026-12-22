[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Чинии сода](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Фреймбандии қабати байтии HTTP/1.1-и муштараки муштарӣ ва сервери hio.

Ҳар ду самт як формати хаттиро таҳлил мекунанд, бинобар ин ядрои таҳлили ҳассос ба амният танҳо як нусҳа нигоҳ дошта мешавад: ҷудокунии сатрҳои майдон, равзанаи пешхонӣ, декодкунии интиқоли chunked ва фишурдани майдонҳои пайвастшавӣ/фреймбандӣ. Ҷадвали token ва сканкунии байтҳои идоракунии RFC 9110 аз [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) гирифта шуда, бо HTTP/2 ва HTTP/3 муштарак аст. Ҳар як қабати протокол танҳо сатри ибтидоӣ, стратегияи самт ва ҳамворсозии хатоҳои худро нигоҳ медорад.

## Хусусиятҳои асосӣ

- Сканкунии байтҳои идоракунии муштарак бо як калимаи мошинӣ ҳашт байтро дар як вақт месанҷад, ҷадвали token дар давраи компиллятсия тавлид мешавад.
- Номи майдон ва қимати майдон ҳарду фосилаи байтҳо дар равзанаи хондананд; ҳангоми ҷудо кардани майдон муҳтаво нусхабардорӣ намешавад.
- Равзанаи хондан танҳо мавқеи истеъмолшударо пеш мебарад ва байтҳоро некуҷонад; сари пурра бевосита ба диди нул-кӯчбандии ҳамон блок ҷудо карда мешавад.
- Ягона сканкунандаи иловагии сар курсори сатр, муайянкунии CRLF ва сатри холӣ, шумораи майдонҳо ва ду ҳадди болоиро нигоҳ медорад; муштарӣ ва сервер танҳо сатри ибтидоӣ, стратегияи самт ва сохтори хатоҳоро пешниҳод мекунанд.
- Фишурдани майдонҳои `Connection`, `Content-Length` ва `Transfer-Encoding` дар ҳамин crate як бор амалӣ карда мешавад; ҳар ду тараф танҳо стратегияи дарозии такрорӣ ва coding-и номаълумро интихоб мекунанд.
- Декодкунандаи chunked танҳо автомати ҳолатиро нигоҳ медорад; равзанаи хондан, интиқол ва муҳлати интизориро пайвастшавӣ таъмин мекунад.
- Як навъи хато ғораткунӣ, протокол, майдон, гузариш аз ҳад
- Танҳо ба `hio_buf`, `hio_exec` ва `hio_trait` такя мекунад, ба интиқоли мушаххас ё даврии ҳодисаҳо пайваст намешавад.

## Истифода

Тақсим кардани майдонҳо дар як сатр:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name ва field.val байтҳои вурудро ғароз мегиранд.
```

Дар ҳар гуна интиқоли `AsyncReadRent` сарлавҳаро хондан, баъдан бадани chunked-ро хондан:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Тирезаи хонданро пайдарпай пур кардан, то сарлавҳаи пурра дар яг ҷойгир шавад, баъдан сарлавҳаро ҷудо кардан.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Байтҳоро ба тарафи даъваткунанда супоридан, баъдан истеъмол кардан.
  body.consume(cnt);
}
```

## Интерфейсҳо

- Грамматика: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Диапазонҳо: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Чорчӯбабандӣ ва ҷамъшавӣ: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Тирезаи хондан: `Recv`.
- Ҷустуҷӯи сарлавҳа: `HeadScan`, `HeadLine`.
- Бадан: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Хатоҳо: `FrameErr`, `TXT_BARE_LF`, инчунин матнҳои `text`, ки барои муштарӣ ва сервер муштараканд.
