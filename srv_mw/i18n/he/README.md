[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![אנגלית](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![סינית פשוטה](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

המנגנון האמצעי הכללי ל-HTTP של [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): כתובות IP של לקוחות אמינים, CORS, הגבלת גודל גוף הבקשה ולוגי זמן ביצוע הבקשות.

המיינפריימר קורא רק את כותרות הבקשה, את קצה הקישור ואת מאפייני הבקשה; הוא אינו מזהה פיצול־פריים RPC, קובצי cookie של התקנים או קודי CAPTCHA, ולכן יישומי שרת רגילים וליבת RPC יכולים לשתף את אותה שכבה.

## תכונות

- `RealIp` מנתח את כתובת הלקוח לפי הסדר מ־`CF-Connecting-IP`, מ־`X-Real-IP` ומפריט האחרון ב־`X-Forwarded-For`, ותומך ב־`ip:port` וב־`[ipv6]:port`. קריאת כותרות פרוקסי מתבצעת רק כאשר האמון מופעל במפורש; כותרת בעלת ערך יחיד חייבת להופיע פעם אחת בדיוק ולהינתח כערך שלם – כפילות או פסיק גורמים בדחייה. הכותרת הראשונה הקיימת לפי הסדר הנ"ל תופסת את הניתוח בלבד; בהיעדר כותרת מועמדת או בכישלון ניתוחה, חוזרים לקצה הקישור. כדי לנתח כותרת בנפרד, קוראים ל־`RealIp::parse_head`.
- `set_real_ip` כותב את `IpAddr` שנותח למאפייני הבקשה; `real_ip_of` / `real_ip_of_attr` קוראים ומחזירים לקצה במידת הצורך. `Ip` אורז את הכתובת כערך בקשה.
- `Cors` מגיב ב־`204` לבקשות `OPTIONS` מקדימות המכילות `Access-Control-Request-Method` ומפרסם את השיטות וכותרות הבקשה המותרות; `OPTIONS` רגילות ממשיכות כרגיל אל הנתיב; `Cors::new` מרשה ברירת מחדש כל מקור ללא אישורי סוכן, ולכן התגובה נושאת `*` ואינה כוללת שדה אישור; אישורים מופעלים במפורש באמצעות `with_credential(true)`, ומאז מדיניות הברירה־מחדל תחזיר את מקור הבקשה במקום `*`. מדיניות המבוססת על מקור הבקשה שולחת תמיד `Vary: Origin` גם אם הבקשה אינה כוללת מקור. `Origin` חוזר יידחה: אינו משתתף בבדיקה המקדימה ואינו מוחזר. `CorsOrigin` תומך בכל מקור, בהחזרת המקור וברשימה קבועה. ברירת המחדל מאפשרת ככותרת בקשה רק `content-type`; כותרות אחרות נוספות במפורש באמצעות `allow_header`.
- `BodyLimit` דוחה ב־`413` כאשר האורך המוצהר או גוף הבקשה שנוסף חורגים מהמגבלה.
- `TraceLog` משמשת את `log` להפלטת השיטה, הנתיב, קוד הסטטוס הסופי, כתובת הלקוח לאחר הפירוק וזמן הביצוע על היעד `hio_srv_mw::trace`, וכן מצרפת במבנה kv מובנה את מספר הבתים של התגובה `byte` ואת תוצאת הסיום הלא תקינה של הזרימה `outcome`. בתגובות מאוחסנות לא-זורמות, `byte` לוקח את ערך `Response::body_len` בעת חזרת המנגנון האמצעי, לפני הדחיסה המובנית בצד השרת והקידוד בשלב הכתיבה של `CompressLayer::new` / `with_cfg`; אם משתמשים בערימה מותאמת אישית `CompressLayer::with_stack` ורוצים לכלול את האורך של התגובה המאוחסנת לאחר קידוד, יש להציב את `CompressLayer::with_stack` בתוך `TraceLog`. בתגובות זורמות רגילות ובתגובות שבהן כתיבת הכותרת באיחור, הלוג נדחה עד לסיום הזרימה או ביטולה, וזמן הביצוע, קוד הסטטוס ו-`byte` נרשמים לפי מספר הבתים בפועל שנכתבו על הקו לאחר הדחיסה; רמת הלוג נקבעת אוטומטית לפי קוד הסטטוס ותוצאת הזרימה: `Info`, `Warn` (4xx או `aborted`) או `Error` (5xx או `io_err`); אם היעד לא מופעל ברמת `Error`, זמן הביצוע אינו נמדד.

## שימוש

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // מקורות עם אימות וכותרות קוד אימות דורשים היתר מפורש
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // שכבות שנרשמו מאוחר יותר נמצאות בחוץ; RealIp מנתח תחילה את הכתובת, וכך TraceLog יכול לרשום את כתובת הלקוח האמיתית
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

ניתן גם לתלות שכבות אלה ישירות על הנתב של `hio_srv`.

`Ip` מתחבר לגרעין ה-RPC באמצעות מפיק:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## ממשקים

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`, ומיישם `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: פונקציות כתיבה וקריאה ממותגות; מפתח התכונה הוא קבוע פנימי, וניתן לאחסן בו רק `IpAddr`.
- `Ip`: `get`, וכן שדות הכתובת הציבוריים; מיישם את `hix::Extract`, כך שפונקציות העסק מקבלות `Ext<Ip>`.
- `Cors` ו-`CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
