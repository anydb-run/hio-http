# hio_req

לקוח HTTP מקומי-לרדד של hio.

מציב את URL, את בריכת החיבורים, חבילות HTTP/1.1, ריבוי-מסלול HTTP/2, HPACK, DNS, TLS ו-JSON באותה שכבה, אך כל רכיב עצמאי: כל חיבור שייך לליבה בלעדית, והמחזיק מנוהל על ידי `Rc`, `RefCell` ו-`Cell`; בנתיב החם אין נעילות או פעולות אטומיות.

שכבת העל כותבת `get`, `post` ו-`.await` בדומה ללקוחות נפוצים; השכבה התחתונה עדיין מחדשת את בריכת החיבורים לליבה-יחידה ואת חיבורי ריבוי-מסלול; המדיא-וור משתלב באמצעות `AsyncFn` של Rust 2024, וכל השרשרת עוברת מונומורפיזציה בזמן התרגום, ללא יצירת `Box<dyn ...>`.

## בדיקות ביצועים

${ ./bench.md }

## מאפיינים מרכזיים

- ליבה-יחידה ללא נעילה: בריכת החיבורים, טבלת הזרמים וחדרי התזרים ממוגדרים על פי בעלות לינייה, ואינם משותפים בין ליבות.
- שימוש חוזר בחיבורים: חיבורי HTTP/1.1 פנויים נאספים על פי אתר, ותגובות `keep-alive` חוזרות אוטומטית לבריכה לאחר שהתרוקנו; חיבורי HTTP/2 נשארים תמיד על פי אתר ומונצלים שוב.
- משא ומתן אוטומטי של פרוטוקול: TLS מציע `h2` ו-`http/1.1` לפי `AlpnPolicy`, ולאחר המעטפת נבחר ריבוי-מסלול או חיבור חבילות לפי `alpn_protocol`; בטקסט רגיל ניתן להשתמש ישירות ב-H2 Prior Knowledge.
- העלאה ללא העתקה: `.body_file(file, offset, len)` עובר דרך `send_file` בחיבורי טקסט-רגיל או בהעברה לגרעין; ב-TLS בצד המשתמש חוזרים אוטומטית לקריאה/כתיבה מוצפנים, ולעולם אינם עוקפים את הגנת ההרשמים.
- קבלה ללא העתקה: `chunk_managed` ב-HTTP/2 מחזיר ישירות חלקי פריימים מהבריכה; ב-HTTP/1.1 נעתיקה מהחלון הקורא של החיבור ומיד החלון מוחזר.
- מדיא-וור ממונומורפ: `AsyncFn`, `Next`, `pipe` ו-`Middleware` יוצרים צינור ללא אריזה; ניסיון-חזרה, זמן-תפוגה וכותרות מصادה נכתבים בתרגום.
- הגנה קפדנית על חבילות: סתירות ב-`Content-Length`, קיום `Transfer-Encoding` ו-`Content-Length` במקביל, obs-fold וסיכונים אחרים של "סחיפת בקשות" נדחים.
- JSON אופציונלי: `sonic-rs` נכלל רק כאשר מאופשרת התכונה `json`; בבניית ברירת-המחדר אין תלות ב-JSON.
- משא ומתן תוכן כברירת מחדל ופירוק דחיסה בזרימה: כאשר הצד הקורא אינו מצהיר במפורש על `accept-encoding` ואינו משתמש ב-`Range`/`HEAD`, שולח אוטומטית `zstd, br, gzip`; גוף התגובה מפורק באופן אינקרמנטלי ב-`chunk_managed`, `into_buf` ו-`json`; `auto_decompress(false)` שומר על הבתים הדחוסים המקוריים, וכישלון בפירוק הדחיסה מולל את החיבור ולא מחזיר אותו למאגר. תכונת `compress` מופעלת כברירת מחדל.

## שימוש וממשק

הדוגמה להלן מתאימה ל-`examples/req_basic.rs`, מריצה שרת keep-alive על מודול הדמייה דטרמיניסטי, ומדגימה לפי סדר: מדיא-וור של ניסיון-חזרה, מדיא-וור של כותרת מصادה, `get`/`post` מקומי-לינייה ו-`into_buf`.

```rust
//! הדגמת HTTP/1.1 הרצה על מודול הדמייה דטרמיניסטי.
//!
//! התוכנה מריצה תחילה שרת keep-alive בתוך התהליך, ומקצרת מכוון את התגובה הראשונה כדי שיהיה לעבוד המדיא-וור של ניסיון-חזרה,
//! ואז שולחת בקשות דרך לקוח מתוגג ודרך פונקציות עזר מקומיות-לינייה.
//! לא נוגעים בשוקטים אמיתיים כלל, ולכן ניתן להריץ בכל פלטפורמה מיד.

use std::{
  cell::Cell,
  io::{Error as IoError, ErrorKind, Result as IoResult},
  net::Ipv4Addr,
  rc::Rc,
  time::Duration,
};

use hio_buf::{LocalBuf, LocalBufMut, WriteRentExt};
use hio_exec::{Executor, spawn_local};
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_req::mid::{RetryCfg, bearer_auth_mid, header_mid, retry_mid};
use hio_req::{ClientBuilder, get, install_default_client, post};
use hio_tcp::TcpListener;
use hio_trait::{AsyncReadRent, AsyncWriteRent, Clock, DriverCfg};

/// מספר הבייטים המרבי לקריאה יחידה של שרת ההדגמה.
const READ_CHUNK: usize = 4096;

/// גוף התגובה שהשרת מחזיר לאחר שהחיבור תקין.
const BODY: &[u8] = b"hello from hio_req";

fn main() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("listener address");
    let first = Rc::new(Cell::new(true));
    let _server = spawn_local(async move {
      loop {
        let Ok((stream, _peer)) = listener.accept().await else {
          return;
        };
        let flag = Rc::clone(&first);
        drop(spawn_local(serve(stream, flag)));
      }
    });

    let client = ClientBuilder::new(Rc::clone(&driver))
      .with_clock(Rc::clone(&driver))
      .build()
      .expect("client");
    let url = format!("http://127.0.0.1:{}/demo", addr.port());

    // הבקשה הראשונה נתקלת בתגובה מקוצרת; המדיא-וור של ניסיון-חזרה פותח חיבור חדש ומצליח.
    let resp = client
      .get(url.clone())
      .send_with(retry_mid(
        RetryCfg::new().with_delay(Duration::from_millis(1)),
      ))
      .await
      .expect("retried request");
    println!("retry status: {}", resp.status());
    let body = resp.into_buf().await.expect("retry body");
    println!("retry body: {}", String::from_utf8_lossy(body.as_slice()));

    // מדיא-וור של כותרות מזרים שדה לבקשה רגילה.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // מסלול העזר משתמש בלקוח ברירת-המחדר המקומי-לינייה.
    install_default_client(client);
    let body = get(url.clone())
      .header("x-demo", "convenience")
      .send()
      .await
      .expect("default get")
      .into_buf();
    println!("default get: {}", String::from_utf8_lossy(body.as_slice()));

    let body = post(url)
      .body_buf(b"payload".as_slice())
      .send()
      .await
      .expect("default post")
      .into_buf();
    println!("default post: {}", String::from_utf8_lossy(body.as_slice()));

    // פונקציית בניית המדיא-וור היא ערך רגיל; השורה הזו מדגימה שניתן לבנות ערך עזר לכותרות גם ללא החזקת לקוח.
    let _mid = header_mid("x-example", "value");
  });
}

/// להמשיך לקרוא בייטים נוספים ולהעתיק ל-`buf`; בסיום הקלט להחזיר `false`.
async fn fill<S: AsyncReadRent>(stream: &mut S, buf: &mut Vec<u8>) -> bool {
  let chunk = LocalBufMut::with_cap(READ_CHUNK);
  let (res, chunk) = stream.read(chunk).await;
  match res {
    Ok(0) => false,
    Ok(cnt) => {
      buf.extend_from_slice(&chunk.as_slice()[..cnt]);
      true
    }
    Err(_) => false,
  }
}

/// לקרוא כותרת בקשה אחת ולהחזיר את אורכה.
async fn read_head<S: AsyncReadRent>(stream: &mut S, buf: &mut Vec<u8>) -> IoResult<usize> {
  loop {
    if let Some(pos) = buf.windows(4).position(|win| win == b"\r\n\r\n") {
      return Ok(pos + 4);
    }
    if !fill(stream, buf).await {
      return Err(IoError::from(ErrorKind::UnexpectedEof));
    }
  }
}

/// לספק שירות לבקשות keep-alive; התגובה הראשונה מקוצרת מכוון.
async fn serve<S: AsyncReadRent + AsyncWriteRent>(mut stream: S, first: Rc<Cell<bool>>) {
  let mut buf = Vec::new();
  loop {
    let Ok(head_end) = read_head(&mut stream, &mut buf).await else {
      return;
    };
    buf.drain(..head_end);
    if first.replace(false) {
      let _ = stream
        .write_all(LocalBuf::from_static(b"HTTP/1.1 200 OK\r\nContent-Len"))
        .await;
      return;
    }
    let mut out = format!(
      "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nX-Demo: yes\r\n\r\n",
      BODY.len()
    )
    .into_bytes();
    out.extend_from_slice(BODY);
    if stream
      .write_all(LocalBuf::copy_from_slice(&out))
      .await
      .0
      .is_err()
    {
      return;
    }
    let _ = stream.flush().await;
  }
}
```

## שעורי תכונות

כברירת-המחדר לא מאופשרות תלויות אופציונליות.

- `json`: מאפשר קידוד/פיענוח עם `sonic-rs`, מוסיף `.json_body()`, `Response::json()` ו-`DefaultResponse::json()`.
- `tls`: מאפשר `hio_tls`, `rustls` ו-`webpki-roots`; מוסיף תמיכה ב-HTTPS, תעודות שורש מובנות של Mozilla, משאב ALPN, `ClientBuilder::with_tls_cfg` ו-`with_root_cert`.

אין ל-kTLS תכונת `hio_req` נפרדת: היא נקבעת על ידי `hio_tls/ktls` בתרשים התלויות. `Client::ktls_conn_cnt()` ו-`user_tls_size()` מדווחים על סטטוס הפריקה (offload) של חיבורים פנויים.

מאפשרים לפי הצורך בשדה התלויות ב-`Cargo.toml`, למשל להפעיל JSON ו-TLS יחד: `features = ["json", "tls"]`.

## לקוח

`ClientBuilder::new(driver)` מקבל מנוע, ואחרי הבנייה מתקבל `Client` שניתן להעתקה. העתקה רק מוסיפה התייחסות אחת; כל המדליות משותפות לבריכת החיבורים, לחיישן ולתצורת TLS.

השעון ב-`Client<D, C = SystemClock>` וב-`ClientBuilder<D, C = SystemClock>` הוא פרמטר גנרי; ברירת המחדל היא שעון מערכת.

תצורות נפוצות:

- `with_timeout(Duration)`: מועד ברירת-המחדר לכל הבקשה; `.timeout()` ניתן להחלפה per-request.
- `with_read_timeout(Duration)`: תעבורת פסיב (idle timeout) לקריאה חד-פעמית, ברירת מחדל `None`; כוללת מו"מ TLS, קבלת כותרות תגובה וחלקי גוף תגובה; מתאפסת אוטומטית בכל קבלת נתונים; חיבור HTTP/2 מת שטוח נסגר ונמחק אוטומטית, ו-`.read_timeout()` מאפשר להחליף (override) עבור כל בקשה.
- `with_pool_cfg(PoolCfg)`: גבול חיבורים פנויים לכל אתר וכללי, וזמן חיים של חיבור פנוי.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` או `H2PriorKnowledge`.
- `with_max_redirect(u32)`: ברירת-המחדר 5; הגדרה ל-0 = לא לעקוב אחר הפניות.
- `with_resolver(Resolver)`: מחליף את מפרש ה-DNS (resolver) של ברירת המחדל (ברירת המחדל לואד את תצורת ה-DNS של המערכת באמצעות `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: מחליף את השעון המשמש לחסומות (timestamps) זמן פסיבי, ומשנה את פרמטר השעון של הבונה ל-`C2`; במבחנים דטרמיניסטיים ניתן להעביר דרייבר מדומה.
- `with_tls_cfg(ClientConfig)`: משתמש בתצורת rustls מלאה שנבנה על ידי הצד הקורא (מחליף את תעודות השורש המובנות); בשלב הבנייה עדיין יותקן `alpn_protocols` ויופעל חילוץ מפתחות זרם.
- `with_root_cert(der)`: מוסיף עוגן אמון DER אחד מעל תעודות השורש המובנות של Mozilla (`webpki-roots`).

ברירת המחדל מאפשרת תעודות שורש מובנות של Mozilla (`webpki-roots`), כך שבקשות ישירות לאתרי HTTPS נפוצים אינן דורשות תצורה נוספת; אם נדרש CA עם חתימה עצמית או CA פרטי, ניתן לקרוא `.with_root_cert(der)` להוספת עוגן אמון, או `.with_tls_cfg(cfg)` לגיבוש תצורה מלאה.

```rust
// גישה ישירה ל-HTTPS פומבי באמצעות תעודות השורש המובנות; עבור CA פרטי ניתן להוסיף עוגן אמון דרך .with_root_cert(der)
let client = hio_req::ClientBuilder::new(driver.clone())
  .with_timeout(std::time::Duration::from_secs(30))
  .build()?;

let resp = client
  .post("https://example.com/api")
  .header("accept", "application/json")
  .body_buf(b"payload".as_slice())
  .send()
  .await?;
```

`Client` מספק `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ו-`request(method, url)`. כל הפעולות ב-`RequestBuilder<'a, D, C>` הן שרשרתיות (chainable), וה-URL והשדות משתמשים ב-`Cow` להשארת (borrow) קלט הצד הקורא:

- `header(name, value)`: מוסיף שדה; השם מועבר לאותיות קטנות באופן אחיד; שם וערך יכולים להישאר כ-`&str`, וכשמשפחת השדות אינה עוברת 8, הם נשמרים באופן פנימי (inline).
- `body_buf(impl IoBuf)`: מעתיק את הקידמת המבטא הנראית לגוף זיכרון.
- `body_local(LocalBuf)`: מעביר ישירות את גוף הזיכרון ללא העתקה.
- `body_file(file, offset, len)`: משתמש בקטע קובץ כגוף הבקשה.
- `timeout(Duration)`: מחליף את המועד לבקשה הנוכחית.
- `read_timeout(Duration)`: משנה את תעבורת הפסיב (idle timeout) לקריאה בבקשה הנוכחית.
- `json_body(&T)`: סידוק לגוף JSON ומגדיר את סוג התוכן.
- `send()`: שולח דרך הצינור כברירת-המחדר.
- `send_with(mid)`: יוצר שכבת מדיא-וור נוספת מחוץ ל-`Client::execute`.
- `into_request()`: פוענך רק את ה-URL ומחזיר `Request`; נוח לצירוף שירותים מותאמים.

`Response` חושף:

- `status()`: `StatusCode`; ניתן לקרוא `as_u16()` ו-`reason()`, ולהשתמש ב-`is_success()` / `is_bodyless()` לזיהוי קטגוריה.
- `header(name)`: מחפש את השדה הראשון לפי שם, ללא תלות באותיות.
- `header_li()`: מחזיר איטרטור ללא הקצאה (zero-allocation) שעובר על כל השדות בסדר הקו (wire order).
- `chunk_managed()`: מחזיר את חלקת `LocalBuf` הבאה; בסיום מחזיר `None`.
- `into_buf()`: אוסף את גוף התגובה הנותר לתוך `LocalBuf`. תגובת הלקוח כברירת מחדל כבר מחזיקה את גוף התגובה המלא, ולכן `into_buf()` בה חוזר סנכרוני עם הבופר, בלי עטיפת `Result`.
- `json::<T>()`: מפענך את שאר גוף התגובה ל-JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: קריאה או התאמה דינמית של תעבורת הפסיב (idle timeout) לקליטת גוף תגובה עתידי.

סוגי גוף הבקשה, method וקוד הסטטוס הם `Body`, `Method`, `StatusCode` ו-`HeaderPair` בהתאמה; `Method` ו-`StatusCode` מגיעים מ-`hio_http_base::vocab` ונשתמשים בצד השרת. method מורחב באמצעות `custom_method(name)` מתוקן לפי סינתקסיס token של RFC 9110, ומחזיר וריאנט method ו-token המקורית; `method(name)` בבונה מחליף את ה-method ישירות.

## מדיא-וור

המדיא-וור מבוסס `AsyncFn`: השירות הוא כל `AsyncFn(Request) -> Result<Response>`, והמדיא-וור הוא `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` שולב את שניהם, `Middleware` ממשיך לעטוף את תוצאת השילוב, ובכל השרשרת אין הפצה דינמית.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

מדיא-וור הדורש שמירת תצורה ממומש ב-`Mid`: שיטת ה-`run` מקבלת את השירות הפנימי כפרמטר גנרי, ולכן פונקציות עזר אינן צריכות לציין סוג שירות ספציפי, ועדיין מומזזת לחלוטין.

- `retry_mid(RetryCfg)`: מחזר רק methods אידימטנטיים; ברירת מחדל: שני ניסיונות. `RetryCfg` תומך ב-`with_max_retry`, `with_delay` ו-`with_backoff`; ההחלטה המובנית כוללת `UnexpectedEof`, איפוס חיבור, pipe שבור (broken pipe) ו-timeout. בקשות שגוף התגובה שלהן אינו ניתן לשיחזור (כגון קובץ פתוח) אינן נחזרות.
- `timeout_mid(Duration)`: מועד לניסיון יחיד; זמן-תפוגה מחזיר `ReqError::Timeout`.
- `header_mid(name, value)`: מזרים את השדה כאשר הוא חסר.
- `bearer_auth_mid(token)`: מזרים `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` מחבר מדיא-וור `AsyncFn` גולמי, `Middleware::with_mid` מחבר פונקציית בניית `Mid`; ניתן לשלב את שניהם ברשרת מתחלפת.

## לקוח ברירת-המחדר המקומי-לינייה

`install_default_client(client)`: מתקין לקוח ספציפי בלינייה הנוכחית; `clear_default_client()` מסיר. לאחר מכן ניתן לקרוא ישירות לפונקציות חופשיות, ללא צורך להחזיק לקוח במפורש:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

פונקציות חופשיות כוללות `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ו-`request(method, url)`, שמחזירות `DefaultRequestBuilder`; לאחר שליחה מקבלים `DefaultResponse`. הסלוט כברירת מחדל נשמר ב-`thread_local! { LazyCell<RefCell<Option<...>>> }`, ואינו מוקצה כשהוא אינו בשימוש.

מסלול העזר הזה דורש מחיקת סוג המנוע הספציפי, ולכן כל קריאה אורזת עתיד מקומי אחד; `Client` מתוגג וכל צינור המדיא-וור נשארים ללא אריזה. שליטה ללא לקוח מתוקן מחזירה `ReqError::NoDefaultClient`.

## שימוש חוזר בחיבורים ומשא ומתן פרוטוקול

חיבורי HTTP/1.1 נאגזו לפי אתר ל-`ConnPool`. כאשר גוף התגובה נפנה לחלוטין ו-`keep-alive` תקף, ההשכרה חוזרת לבריכה באמצעות `mark_reusable`; כאשר כותרת הבקשה כוללת `Connection: close`, גם אם התגובה מצהירה על חיבור קיים, החיבור אינו חוזר לבריכה; חיבורים שננמחו מראש, עם שגיאת פרוטוקול או timeout נסגרים ישירות. ויית (hook) איסוף בתדר 1 Hz על הריץ'ה (executor) נקה חיבורים פנויים פג תוקף; `Client::idle_conn_cnt()` ו-`idle_site_cnt()` מאפשרים לצפות במצב הבריכה; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` ו-`driver` הם נקודות ניטור נוספות.

חיבורי HTTP/2 נשמרים לפי אתר במפה חד-ליבתית; כמה בקשות על אותו חיבור מחזיקות כל אחת ב-`H2Stream` נפרד. לאחר שקיבל חיבור `GOAWAY`, נכשל במעבר או נסגר, החיפוש הבא יסיר אותו וייצור חיבור חדש לפי הצורך; למפה יש מגבלה על מספר אתרים, וכאשר היא נחצת, החיבורים הבלתי-זמינים מוסרים תחילה. מספר הזרמים המקבילים נספר לפי זרומים רשומים בהתאם ל-RFC 9113 §5.1.2: זרם שבו נשלח מקומית `END_STREAM` נותר נחשב כ-half-closed ותופס מקום בצד הנגדי עד שהצד המקבל גם מסיים. תגובות ביניים `1xx` נזרקות ואינן נספרות למגבלת המקבילות; `1xx` המכיל `END_STREAM` וכן יותר מ-8 תגובות `1xx` נאפסים כשגיאת זרם; `te` מועבר רק כשהערך הוא `trailers`, ושדות אחרים הקשורים לחיבור אינם שודרים. `DATA` מאוחר על זרם שכבר נסגר עדיין נספר לחלון החיבור, והמכסה שלו מוחזר במנות של חצי חלון בדיוק כמו במסלול הקליטה הרגיל, ללא הגדלת `WINDOW_UPDATE` מסגרת-אחרי-מסגרת.

בחירת פרוטוקול:

- טקסט-רגיל עם `H2PriorKnowledge`: פירוק ישיר של `TcpStream`, שידור H2 Prior Knowledge.
- טקסט-רגיל עם אסטרטגיה אחרת: שימוש ב-HTTP/1.1.
- TLS: לאחר ה-Handshake, נקרא ALPN; אם הוסכם על `h2`, מפרידים את זרם TLS ומעברים ל-HTTP/2; כאשר `H2PriorKnowledge` לא הצליח להסכים על `h2`, מוחזרת שגיאת פרוטוקול ישירות; מדיניות אחרת חוזרת ל-HTTP/1.1.

כשמארח ה-URL הוא IPv4 או IPv6 מפורש, מתחברים ישירות בלי שאילתת DNS; מארחים אחרים נהלים לפי Happy Eyeballs v2 של RFC 8305: שאילתות AAAA ו-A במקביל, סידור מעוצב לפי משפחה, חיבור הבא כל 250 מילי-שניות, הראשון הצליח מנצח ומבטל את שאר הניסיונות. כישלון או ריקות בשאילתה של משפחה אחת אינם מעכבים את המשפחה האחרת.

הפניות כברירת-המחדר עד 5 קופסאות; תומכות 301, 302, 303, 307, 308. בקשה לא-אידמטנטיים עם 303 ו-301/302 הופכת ל-`GET` עם דחיפת גוף הבקשה, ונמחקים השדות המתארים את הגוף; 307/308 שומרים על השיטה ועל גוף בקשה שניתן לחזרה — ואם אי-אפשר, מחזירים את התגובה כמות שהיא. `Location` יחסי נמזג לפי RFC 3986; `#fragment` (ציין קטע בלבד) שומר על הנתיב ורצף השאילתה הנוכחיים, קפיצה בין-מקורות מוחקת `authorization`, `cookie`, `proxy-authorization` ו-`host` ישן. כשגמרו הקופסאות מחזירים `ReqError::TooManyRedirect`; הגדרת `with_max_redirect` ל-0 = לא לעקוב, מחזירים ישירות תגובת `3xx`.

## פריסת הקבצים

- `src/client/`: לקוח, בונה, בקשות ותגובות, לקוח כברירת מחדל וסדרן פרוטוקולים. מחולק לפי אחריות: `mod.rs` (ליבת הלקוח וסדרן פרוטוקולים), `builder.rs` (מדיניות הלקוח ותצורת TLS), `h2_pool.rs` (טבלת חיבורים מרובים וניקוי חיבורים ריקים), `request.rs` (מודל הבקשה והבונה), `response.rs` (כותרות התגובה וגוף התגובה הזורם), `conn.rs` (העברה ושכירות חיבור), `redirect.rs` (שחזור הפניות), `default.rs` (לקוח כברירת מחדל ייחודי ל־thread).
- `src/mid.rs`: מדיא-וור `AsyncFn`, `Next`, `pipe`, `Middleware` וניסיון-חזרה, זמן-תפוגה והזרקת כותרות.
- `src/auth.rs`: פיענוח URL ו-authority מוטמע של 24 באיטים.
- `src/pool/`: מאגר חיבורים ריקים עם שליטה לפי אתר ולפי סך־כולל, וכן וו־שחזור. מחולק ל־`mod.rs` (מדיניות), `inner.rs` (טבלת אתרים וערימת LRU), `lease.rs` (ידית המאגר ושכירות), `reclaim.rs` (וו־שחזור).
- `src/h1/`: תצוגת כותרות HTTP/1.1, קריאה מקוטעת וקידוד בקשות. מחולק ל־`scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; התחביר הכללי וחלון הקריאה מגיעים מ־`hio_http1`, ו־`scan.rs` שומר רק עטיפה דקה המותאמת ל־HTTP/1.1.
- `src/h2/`: ריבוי־מסלולים של לקוח HTTP/2, שליטת־זרימה דו־כיוונית, מכונת־מצבים של זרמים ונקודת־כניסה לחיבור. מחולק ל־`head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; קידוד ופירוק מסגרות וקבועים מגיעים מ־`hio_h2::frame`.
- `src/error.rs`: `ReqError` מאוחד, העברת שגיאות תלויות בצורה שקופה.
- `tests/client.rs`: מקרי שימוש סוף-לסוף: HTTP/1.1, HTTP/2, העלאת קובץ, הפניות, JSON, מדיא-וור, לקוח ברירת-המחדר ו-TLS.
- `tests/read_timeout.rs`: מקרי בדיקה לחלוף זמן קריאה, איפוס זרמים איטיים, קיצוץ גופי־בקשה גדולים, ירושת הפניות וסילוק חיבורים־זומבים בריבוי־מסלולי HTTP/2.
- `tests/h1.rs`: מקרי בדיקה לסריקת הודעות HTTP/1.1 ולניתוח כותרות.
- `tests/h2.rs`: מקרי רגרסיה: קידוד/פיענוח HPACK, אוטומט מצבי פריימים, בקרת זרם, ביטול והעירה.
- `tests/pool.rs`: מקרי בדיקה לשכירות במאגר החיבורים, מגבלת אתרים ושחזור.
- `tests/miri_mem.rs`: ביטול, ניסיון-חזרה חבילה-חצי, ביטול מאות זרמים, איפוס אסוף וביקורת צפיפות אלף חיבורים.

## בדיקות

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

חלק ההדמייה ב-`tests/miri_mem.rs` נעשה תחת Tree Borrows ובדיקת מקור קפדנית של Miri; חלק לולאת האמת יוצר על Linux ו-macOS אלף חיבורי keep-alive, מדפיס `ktls_cnt`, `user_tls_size`, `rss_delta_kb` ו-`kb_per_conn`, ומאמת שמספר הצ'רטים חזר לנקודת הפתיחה. ב-Linux עם `ktls` מופעל והגרעין טען את מודול `tls`, `ktls_cnt` צריך להיות 1000 ו-`user_tls_size` צריך להיות 0; אחרת חוזרים ל-TLS בצד המשתמש, עם השקעה נמוכה מ-2 KB לכל חיבור.

## פרטי בדיקות הביצועים

${ ./bench/detail.md }
