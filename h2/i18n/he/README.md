[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![אנגלית](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![סינית פשוטה](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

פרימיטיבי פורמט קו HTTP/2 המשותפים ללקוח ולשרת של hio.

הוא מאגד יחד את החלקים שבהם שני הצדדים חייבים להישאר תואמים: HPACK לפי RFC 7541, קידוד ופיענוח מסגרות לפי RFC 9113, ודלת שידור דורית על ליבה יחידה. המערכים משתמשים באופן אחיד ב-`hio_buf::LocalBuf`, והשדות והטענים שפוענחו מצביעים ישירות על חלון הקריאה של התעבורה, ללא העתקה נוספת. המודולים עצמאיים זה מזה, והקורא מביא רק את החלקים הדרושים לו.

## מאפיינים מרכזיים

- הטבלה הסטטית של HPACK מיוצרת בשלב הקומפילציה; קידוד שדות נפוצים דורש רק התאמה אחת בטבלה, ללא סריקה וללא הקצאה.
- טבלת האופמן נלקחת מ-`hio_http_base`; הפיענוח משתמש בטבלה מהירה בת 12 סיביות כדי לפענח סימן אחד או שניים בבת אחת, ואילו קודים ארוכים חוזרים לפיענוח סימן־בסימן לפי התקן; סיבי מילוי, EOS משובץ וגבול ההרחבה כולם נבדקים.
- הטבלה הדינמית מאגדת את בתים הפריטים ב-`LocalBufMut` אחד, ומחזיקה אינדקס מעגלי רק עבור המתארים; שרשרת ה־Hash של השמות מאפשרת הן התאמה מדויקת והן התאמה לפי שם בלבד באמצעות עוברת אחת בלבד.
- גם אם חוצה את הגבול שהציב הקורא, המפענח צורך את כל בלוק הכותרת כדי להבטיח שהטבלה הדינמית המשותפת תישאר מסונכרנת עם הצד השני; חריגה מן הגבול גורמת לכישלון בזרם המתאים בלבד.
- קורא המסגרות משתמש שוב באותו חלון קריאה; מסגרת שלמה מופרדת ישירות לתצוגה של החלון, ומסגרות קטנות אינן מגדילות את מספר הקריאות ואינן מקבלות הקצאה נפרדת.
- דלת השידור הדורית משתמשת ב-`Cell<u64>` כדי לרשום את הדור; המתחכים מחליפים תחילה את הדור ורק לאחר מכן נרשמים, כך ששינויי מצב המתרחשים בין הבדיקה לרישום אינם מאבדים את ההתעוררות.
- כל המתחך מחזיק צומת נפרד; המתחכים רבים המשתפים את אותו ממריץ משימות אינם מעוררים או מבטלים זה את זה.
- הוא תלוי רק ב-`hio_buf`, `hio_sync` וב-`hio_trait`, ואינו כבול לתעבורה או למעגל אירועים מסוים.

## שימוש

ניתן להביא את שלושת המודולים בנפרד. קריאת מסגרת אחת:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx הוא כל ערוץ AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id ו־frame.payload
}
```

פיענוח חלק הראש של הבקשה:

```rust
use hio_h2::hpack::HpackDecoder;

// raw הוא LocalBuf של חלק הראש המלא.
let mut dec = HpackDecoder::new();
// max_list_size הוא גודל רשימת הראש (header list size) לפי RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name ו־field.val הם תצוגות של LocalBuf.
  }
}
```

קידוד שדה:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

המתנה לשינוי במצב משותף:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## ממשק

- `frame`: `Frame` ו־`FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, וכן סוגי פריים, דגלים, קודי שגיאה, מזהי הגדרות וקבועי גודל.
- `head`：`PendingHead`、`HeadFragErr` ו־`MAX_EMPTY_FRAG` – צירוף גובר של גושי ראש חוצי `CONTINUATION` לפי גבול הבתים ותקציב המסגרות הריקות。
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` ו־`ENTRY_OVERHEAD`, אימות חלקי trailer: `trailer_ok`, קידוד ופיענוח Huffman מועברים מחדש מ־`hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` ו־`wait`.
- `mux`：מכונת מצבים משותפת לרב־ערוץ חיבורים של הלקוח והשרת (`conn::{Conn, Slot, Role, Fail}`), חלון קליטה וחשבון אשראי (`flow::{ConnFlow, StreamFlow}`), מרחב מזהות זרמים (`id::StreamId`), תור מסגרות יוצאות (`out::{Out, MAX_PENDING_CTRL}`), משימות כתיבה גושניות (`pump::{Writer, write_pump}`, עם חזרה אוטומטית לסדר עבור `Unsupported`) ושליחת גוף בשליטת זרימה (`send::{Env, SendSlot, SendEnd, send_body}`).
