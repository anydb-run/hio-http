[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![סינית מפושטת](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

חלוקת בתים של שכבת HTTP/1.1 המשותפת ללקוח ולשרת של hio.

שני הכיוונים מנתחים את אותו פורמט קו, ולכן ליבת הניתוח הרגישה לסיכוני אבטחה נשמרת בגרסה יחידה: חלוקת שורות שדות, חלון קריאה מוקדמת, פענוח העברת chunked וכיווץ שדות חיבור/מסגור. טבלת ה-Token של RFC 9110 וסריקת בתים שליטה מגיעות מ-[hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), ומשותפות ל-HTTP/2 ול-HTTP/3. כל שכבת פרוטוקול שומרת רק את שורת ההתחלה שלה, את מדיניות הכיוון ואת מיפוי השגיאות.

## מאפיינים מרכזיים

- סריקת בתים שליטה משותפת בודקת שמונה בתים בו-זמנית לפי מילת מכונה, וטבלת ה-Token נוצרת בשלב התרגום.
- שמות שדות וערכיהם הם טווחי בתים בחלון הקריאה; חלוקת שדות אינה מעתיקה תוכן.
- חלון הקריאה מתקדם רק למיקום הצריכה ללא הזזת בתים; כותרת מלאה נחלקת ישירות לתצוגות ללא העתקה מאותו גוש.
- סורק הכותרות האינקרמנטלי היחיד מחזיק בסמן שורה, בקביעת CRLF ושורה ריקה, במניין שדות ובשתי גבולות עליונות; הלקוח והשרת מספקים רק את שורת ההתחלה, מדיניות כיוון ובניית שגיאות.
- כיווץ שדות של `Connection`, `Content-Length` ו-`Transfer-Encoding` מיושם פעם אחת ב-crate זה; שני הצדדים בוחרים רק במדיניות לאורך חוזר ול-coding לא-ידוע.
- מפענח ה-chunked שומר רק על מכונת מצבים; חלון קריאה, העברה ו-timeout מסופקים על ידי החיבור.
- סוג שגיאה יחיד מבחין בין הברחה, פרוטוקול, שדה, חריגת גבול, EOF, timeout וכישלון העברה; כל צד ממיין אותם לשגיאותיו.
- תלוי רק ב-`hio_buf`, `hio_exec` ו-`hio_trait`, ללא קשירות להעברה או ללולאת אירועים ספציפית.

## שימוש

חלוקת שורת שדות:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name ו-field.val שואבים בתים מהקלט.
```

קריאת כותרת על כל העברת `AsyncReadRent`, ולאחריה קריאת גוף chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// ממלאים את חלון הקריאה עד שמופיעה בו כותרת מלאה, ואז חולקים את הכותרת.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // מוסרים את הבתים לקורא, ואז צורכים אותם.
  body.consume(cnt);
}
```

## ממשקים

- תחביר: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- טווחים: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- קיפול פיירמינג: `Framing`, `FramingErr`, `ContentLenPolicy`.
- חלון קליטה: `Recv`.
- סריקת כותרות: `HeadScan`, `HeadLine`.
- גוף: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- שגיאות: `FrameErr`, `TXT_BARE_LF`, וכן טקסטי ה־`text` המשותפים ללקוח ולשרת.
