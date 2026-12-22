[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Англис](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Жөнөкөй кытайча](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio кардары менен сервери орток колдонгон HTTP/1.1 байттык катмарынын кадрларга бөлүнүшү.

Эки багыт тең бирдей сызык форматын талдайт, ошондуктан коопсуздукка сезимтал талдоо өзөгүнүн бир гана нускасы сакталат: талаа саптарын бөлүү, алдын ала окуу терезеси, chunked берүүнү чечмелөө жана байланыш/кадрлоо талааларын кысуу. RFC 9110 token таблицасы жана контролдук байттарды сканерлөө [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) долбоорунан алынган жана HTTP/2, HTTP/3 менен бирге колдонулат. Ар бир протоколдук катмар өзүнүн баштапкы сабын, багыт стратегиясын жана ката карталоосун гана сактайт.

## Негизги өзгөчөлүктөрү

- Орток колдонулган контролдук байттарды сканерлөө машина сөзү боюнча сегиз байтты бир убакта аныктайт, ал эми token таблицасы компиляция учурунда түзүлөт.
- Талаа аттары да, талаа маанилери да окуу терезесиндеги байт аралыктары болуп саналат; талааларды бөлүүдө мазмун көчүрүлбөйт.
- Окуу терезеси байттарды жылдырбай, тек колдонулган позицияны алдыга жылдырат; толук башкача бир эле блоктон нөл көчүрүү менен көрүнүштөргө бөлүнөт.
- Бирден-бир инкременттик башкача сканери сап курсорун, CRLF жана бош сапты аныктоону, талаалардын санын жана эки чекти сактайт; кардар менен сервер болсо баштапкы сапты, багыт стратегиясын жана ката түзүүнү гана камсыздайт.
- `Connection`, `Content-Length` жана `Transfer-Encoding` талааларын кысуу ушул crate ичинде бир жолу ишке ашырылат; эки тарап болсо кайталануучу узундукту жана белгисиз coding стратегиясын гана тандайт.
- chunked декодери болгону абал машинасын сактайт; окуу терезесин, берүүнү жана таймерди байланыш камсыздайт.
- Бир гана ката түрү контрабанда, протокол, талаа, чектен ашуу, EOF, таймер жана берүүнүн ишке ашпаганын айырмалайт; эки тарап аларды өз каталарына өзүнчө карталайт.
- Болгону `hio_buf`, `hio_exec` жана `hio_trait`ке көз каранды; конкреттүү берүү же окуялар циклине байланбайт.

## Колдонуу

Бир саптагы талааларды бөлүү:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name жана field.val киргизилген байттарды карызга алат.
```

Кандай гана `AsyncReadRent` берүүсүндө болбосун башкачаны окуу, андан соң chunked денени окуу:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Окуу терезесин толук башкачаны камтыганга чейин толтурууну улантып, андан соң башкачаны бөлүп чыгаруу.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Байттарды чакыруучу тарапка берип, андан соң колдонуу.
  body.consume(cnt);
}
```

## Интерфейстер

- Грамматика: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Аралыктар: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Кадрлоо кысуу: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Окуу терезеси: `Recv`.
- Башкача сканерлөө: `HeadScan`, `HeadLine`.
- Дене: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Каталар: `FrameErr`, `TXT_BARE_LF`, ошондой эле кардар менен сервер орток колдонгон `text` тексттери.
