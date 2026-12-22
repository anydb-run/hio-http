[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Қытайша (жеңілдетілген)](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio клиенті мен сервері ортақ пайдаланатын HTTP/1.1 байттық қабатының фреймдерге бөлінуі.

Екі бағытта да бірдей сызық форматы талданады, сондықтан қауіпсіздікке сезімтал талдау ядросының бір ғана нұсқасы сақталады: өріс жолдарын бөлу, алдын ала оқу терезесі, chunked тасымалдауды декодтау және байланыс/фреймдеу өрістерін қысқарту. RFC 9110 токендер кестесі мен басқару байттарын сканерлеу [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) модулінен алынған және HTTP/2, HTTP/3-пен ортақ пайдаланылады. Әрбір протокол қабаты тек өзіне тән бастапқы жолды, бағыт стратегиясын және қателерді карталауды сақтайды.

## Негізгі ерекшеліктері

- Ортақ басқару байттарын сканерлеу машина сөзі бойынша сегіз байтты бір уақытта тексереді, ал токендер кестесі компиляция кезінде жасалады.
- Өріс атауы да, өріс мәні де оқу терезесіндегі байт аралығы болып табылады; өрістерді бөлу кезінде деректер көшірілмейді.
- Оқу терезесі тек тұтынылған позицияны алға жылжытады, бірақ байттарды көшірмейді; толық басқоса бір блоктың нөлдік көшірме көрінісі ретінде тікелей бөлінеді.
- Бір ғана инкременттік басқоса сканері жол курсорын, CRLF мен бос жолды анықтауды, өрістер санын және екі шектік мәнді ұстайды; клиент пен сервер тек бастапқы жолды, бағыт стратегиясын және қателерді құруды қамтамасыз етеді.
- `Connection`, `Content-Length` және `Transfer-Encoding` өрістерін қысқарту осы crate ішінде бір рет іске асырылады; екі жақ тек қайталанатын ұзындық пен белгісіз coding бойынша стратегияны таңдайды.
- chunked декодері тек машина күйін сақтайды; оқу терезесі, тасымалдау және таймер шектеуін байланыс қамтамасыз етеді.
- Бір ғана қате түрі контрабанда, протокол, өріс, шектен асу, EOF, таймер шектеуі және тасымалдау сәтсіздігін ажыратады; екі жақ оларды өз қателеріне карталайды.
- Тек `hio_buf`, `hio_exec` және `hio_trait` модульдеріне сүйенеді; нақты тасымалдау немесе оқиғалар цикліне байланбайды.

## Пайдалану

Бір жолдағы өрістерді бөлу:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name және field.val кіріс байттарына сілтеме жасайды.
```

Кез келген `AsyncReadRent` тасымалдауынан басқосаны оқып, содан кейін chunked денені оқу:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Оқу терезесін толық басқоса сыйатынша толықтыра беру, содан кейін басқосаны бөліп алу.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Байттарды шақырушыға беріп, содан кейін тұтыну.
  body.consume(cnt);
}
```

## Интерфейстер

- Грамматика: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Аралықтар: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Фреймдеуді қысқарту: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Оқу терезесі: `Recv`.
- Басқоса сканерлеу: `HeadScan`, `HeadLine`.
- Дене: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Қателер: `FrameErr`, `TXT_BARE_LF`, сондай-ақ клиент пен сервер ортақ пайдаланатын `text` мәтіні.
