# hio_h3

HTTP/3 ו-QPACK המומשים על בסיס שכבת התעבורה [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

ה-Crate מיישם את המסגרות, זרימות הבקרה וזרימות הבקשה הדו-כיווניות לפי RFC 9114, וכן את הטבלה הסטטית ואת הטבלה הדינמית המוגבלת המשותפת לכל הבקשות באותו חיבור, לפי QPACK של RFC 9204. כל חיבור תופס חיבור QUIC אחד בלבד, כל הזרימות נשארות בליבה ששייכות להן, ובמסלול הבקשה אין `Arc`, נעילים, אובייקטים מסוג `dyn` או future ארוז.

## הערכת ביצועים

השוואה מקצה לקצה באמצעות השרת דו-סטאק של [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). ריצה במכונה המקומית; כל המספרים בתצוגה הופעלו מדידות אמיתיות:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## מאפיינים מרכזיים

- מימוש מסגרות `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` ו-`MAX_PUSH_ID` לפי RFC 9114.
- המסגרת הראשונה בזרימת הבקרה חייבת להיות `SETTINGS`; זרימות חד-כיווניות קריטיות חוזרות נדחות, ובקשות חדשות נדחות בהתאם למספר הזרימה שב-`GOAWAY`.
- הלקוח לעולם אינו מצהיר על `MAX_PUSH_ID`; קבלת `PUSH_PROMISE` או זרימת דחיפה גורמת לסגירת החיבור באמצעות `H3_ID_ERROR`. השרת, גם כשמקבל `PUSH_PROMISE`, דוחה באמצעות `H3_FRAME_UNEXPECTED`.
- סוגי מסגרות לא ידועים, סוגי מסגרות GREASE ופריטי הגדרה לא ידועים מותעלים בבטחה; מספרי מסגרות שמורים של HTTP/2 נדחים באמצעות `H3_FRAME_UNEXPECTED`.
- טבלה סטטית של QPACK, מספרים שלמים לקידומת, מחרוזות Huffman המשותפות דרך [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), זרימות חד-כיווניות של המקודד והמפענח, הזרקה לטבלה דינמית, העתקה, החלפה מעגלית, אישור מקטעים, ביטול זרימה והגדלת ספירת ההזרקות. שמות שדות ארוכים שאינם Huffman וערכי שדות מופנים ישירות לרזרבת מסגרת ה-HEADERS, ללא העתקה שדה-שדה.
- כאשר ספירת ההזרקות הנדרשת לקטעי השדות טרם הושגה, מחכים לזרימת המקודד של הצד השני; ברגע שהרישום מגיע הוא מפוענח מיד, תוך ציות למגבלה שהוצהרה על מספר הזרימות החסומות.
- המקודד מעדכן את ספירת ההזנות שהתקבלה בהתאם לאישור הקטעים, ואינו מוסיף עוד רשומות לטבלה הדינמית לאחר שסכום הספירה עם חלון רשומות הטבלה הדינמית מתמלא; Required Insert Count לא יתפרש על ידי הצד הנגדי כערך שהתעגל.
- סוגי החיבור בשרת ובלקוח מספקים כותרות בקשה, גוף בקשה בזרימה, trailer, תגובה בזרימה ו-`GOAWAY`.
- השרת מנתח את כותרות הבקשה בנפרד לכל זרימת בקשה; כותרות בקשה איטיות אינן חוסמות זרימות שהתקבלו לאחר מכן.
- כאשר גוף בקשה או תגובה שלא נקראו עד תומו נזרקים, נשלח לצד השני `STOP_SENDING` ושורקת הזרימה ומכסת בקרת התנועה של החיבור.
- `read_timeout` מגביל רק את שלב הידור הזרימה החד-כיוונית ואת קריאה יחידה מזרימת בקשה או תגובה; זרימות בקרה וזרימות QPACK שכבר הוקמו יכולות להישאר שקטות לאורך זמן, ולכן מדובר בהיגיון, לא בפרק זמן פג תוקף לחוסר פעילות בחיבור.
- `head_timeout` מגביל את משך הזמן הכולל של כותרת שלמה, מתחילת הקריאה (כולל המתנה לבית הראשון) ועד להשלמת פיענוח השדות, כולל המתנה לחסימת QPACK; כותרות איטיות או חסומות אינן תופסות את משימת הכותרות לאורך זמן. קריאת ה-body עדיין כפופה רק ל-`read_timeout`.
- כתיבת התגובה מפקחת במקביל על `STOP_SENDING` מהצד השני בעודה מחכה לקטע הבא; כשהזרימה מבוטלת, מפעיל המוצר מתעורר מיד ויוצא.
- כותרות הבקשה נבדקות לפי RFC 9114: שמות כותרות חייבים להיות באותיות קטנות, ערכי שדות אינם רשאים להתחיל או להסתיים ב-SP או HTAB, כותרות מזויפות חייבות להופיע לפני השדות הרגילים, אין לחזור על כותרות מזויפות, שדות hop-by-hop אסורים, ונבדק גם `content-length`.

## שימוש

דוגמה מלאה ופעילה ב-`examples/echo.rs`: היא מפעילה נקודת קצה QUIC חתומה באופן עצמאי, מעבדת בקשה אחת ומדפיסה את התגובה.

השרת לאחר השלמת ידור ה-QUIC:

```rust
use hio_h3::{H3ConnCfg, H3ServerConn, ResponseHead};

let mut h3 = H3ServerConn::accept(conn, H3ConnCfg::default()).await?;
while let Some(req) = h3.accept_request().await? {
  let (head, mut body, writer) = req.into_part();
  let data = body.read_all(1 << 20).await?;
  writer
    .write_head(ResponseHead::new(200), false)
    .await?;
  writer.write_chunk(&data, true).await?;
}
```

הלקוח:

```rust
use hio_h3::{H3ClientConn, H3ConnCfg, HeaderField, RequestHead};
use hio_buf::LocalBuf;

let h3 = H3ClientConn::connect(conn, H3ConnCfg::default()).await?;
let resp = h3
  .request(
    RequestHead {
      method: LocalBuf::from_static(b"POST"),
      scheme: Some(LocalBuf::from_static(b"https")),
      authority: Some(LocalBuf::from_static(b"localhost")),
      path: Some(LocalBuf::from_static(b"/echo")),
      field_li: vec![HeaderField::new(b"x-trace".to_vec(), b"demo".to_vec())],
      content_length: None,
    },
    b"hello",
  )
  .await?;
```

תצורת ה-TLS של QUIC חייבת לכלול את `hio_h3::ALPN_H3` ברשימת `alpn_protocols`.

## ממשקים

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: ההגדרות ממסגרת ה-`SETTINGS` של הצד השני.
- `QpackEncoder` ו-`QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` ו-`static_entry`: הטבלה הדינמית והרישומים הסטטיים של RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` ו־`validate_field`: סוגי כותרות מפוצרות ובדיקת תחילת שדות.
- `response_from_field` ו-`trailer_from_field`: מנתחים את קטע ראשי התגובה וקטע ה-trailer; כל שדה עובר סריקה תחבירית פעם אחת בלבד, ו-`content-length` מנותח באותה סריקה.
- `Error`, `Result`, `code` ו־`ALPN_H3`: סוגי שגיאות וקבועי פרוטוקול.
