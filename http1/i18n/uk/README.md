[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Англійська](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Китайська (спрощена)](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Байтове фреймування HTTP/1.1, спільне для клієнта та сервера hio.

Обидва напрямки розбирають один і той самий формат ліній, тому ядро розбору, чутливе до безпеки, зберігається лише в одній копії: розбиття рядків полів, вікно попереднього читання, декодування передавання chunked та згортання полів з'єднання/фреймування. Таблиця токенів RFC 9110 і сканування контрольних байтів беруться з [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) і є спільними для HTTP/2 та HTTP/3. Кожен рівень протоколу зберігає лише власний початковий рядок, стратегію напрямку та відображення помилок.

## Основні особливості

- Спільне сканування контрольних байтів за один машинний слів одночасно перевіряє вісім байтів; таблиця токенів генерується на етапі компіляції.
- Імена та значення полів є діапазонами байтів у вікні читання; розбиття полів не копіює вміст.
- Вікно читання лише просунує спожиту позицію, не переміщуючи байти; повний заголовок безпосередньо розбивається на перегляди з нульовим копіюванням у межах того самого блоку.
- Єдиний інкрементальний сканер заголовків зберігає курсор рядка, визначення CRLF і порожніх рядків, лічильник полів та два верхні ліміти; клієнт і сервер надають лише початковий рядок, стратегію напрямку та побудову помилок.
- Згортання полів `Connection`, `Content-Length` і `Transfer-Encoding` реалізується в цьому crate лише один раз; обидва боки лише обирають стратегію для повторюваних довжин і невідомого кодування.
- Декодер chunked зберігає лише автомат зі станами; вікно читання, передавання та таймаути надає з'єднання.
- Єдиний тип помилки розрізняє контрабанду, помилки протоколу, полів, перевищення лімітів, EOF, таймаути та збої передавання; кожен бік відображає їх у власні помилки.
- Залежить лише від `hio_buf`, `hio_exec` і `hio_trait`, без прив'язки до конкретного механізму передавання або циклу подій.

## Використання

Розбити рядок із полями:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name і field.val позичають байти з вхідних даних.
```

Прочитати заголовок з будь-якого пристрою, що реалізує `AsyncReadRent`, а потім — тіло chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Постійно заповнювати вікно читання, доки воно не міститиме повний заголовок, а потім виділити заголовок.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Передати байти викликачеві, а потім спожити їх.
  body.consume(cnt);
}
```

## Інтерфейси

- Граматики: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Діапазони: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Згортання фреймування: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Вікно читання: `Recv`.
- Сканування заголовків: `HeadScan`, `HeadLine`.
- Тіло: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Помилки: `FrameErr`, `TXT_BARE_LF`, а також спільні для клієнта та сервера текстові повідомлення `text`.
