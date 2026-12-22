# hio_req

کلاینت HTTPِ وابسته‌به‌رشته (thread-local) در hio.

آن URL را در کنار استخر اتصال، پیام‌های HTTP/1.1، چندراهی HTTP/2، HPACK، DNS، TLS و JSON در یک لایه قرار داده، اما هر جزء به‌طور مستقل عمل می‌کند: هر اتصال فقط متعلق به یک هسته است و وضعیت با `Rc`، `RefCell` و `Cell` مدیریت می‌شود؛ در مسیر داغ نه قفل وجود دارد نه عملیات اتمیک.

لایه‌های بالاتر می‌توانند مانند کلاینت‌های رایج `get`، `post` و `.await` بنویسند؛ در لایه‌ی پایین همچنان از استخر اتصال تک‌هسته‌ای و اتصالات چندراهی استفاده می‌شود؛ میانی‌افزارها با `AsyncFn` در Rust 2024 ترکیب می‌شوند، تمام زنجیره در زمان کامپایل تک‌نمونه (monomorphized) می‌شود و `Box<dyn ...>` تولید نمی‌شود.

## ارزیابی عملکرد

${ ./bench.md }

## ویژگی‌های کلیدی

- تک‌هسته‌ای و بدون قفل: استخر اتصال، جدول جریان و پنجره‌ی جریان همگی بر اساس مالکیت رشته مدل‌سازی شده‌اند و بین هسته‌ها به اشتراک گذاشته نمی‌شوند.
- بازسازی اتصال: اتالات بیکار HTTP/1.1 بر اساس ایستگاه بازیابی می‌شوند؛ پس از تخلیه‌ی پاسخ‌های `keep-alive` به‌طور خودکار به استخر بازمی‌گردند؛ اتالات HTTP/2 به‌صورت ایستگاه‌محور ماندگار و قابل بازسازی هستند.
- مذاکره‌ی خودکار پروتکل: TLS بر اساس `AlpnPolicy` گزینه‌های `h2` و `http/1.1` را در اختیار می‌گذارد؛ پس از handshake، بر اساس `alpn_protocol` بین اتصال چندراهی یا پیامی انتخاب می‌شود؛ در حالت پلین‌تکست می‌توان مستقیماً از دانش قبلی HTTP/2 استفاده کرد.
- آپلود بدون کپی: `.body_file(file, offset, len)` در اتالات پلین‌تکست یا بارگذاری‌شده بر کرنل از `send_file` عبور می‌کند؛ در TLS حالت کاربر به‌طور خودکار به خواندن/نوشتن رمزنگاری‌شده بازمی‌گردد و هرگز از حفاظت رکورد عبور نمی‌کند.
- دریافت بدون کپی: `chunk_managed` در HTTP/2 بلاک‌های فریم استخری را مستقیماً برمی‌گرداند؛ HTTP/1.1 یک کپی از پنجره‌ی خواندن اتصال گرفته و بلافاصله پنجره را بازمی‌گرداند.
- میانی‌افزار تک‌نمونه: `AsyncFn`، `Next`، `pipe` و `Middleware` یک لوله‌ی بدون جعبه‌بندی (zero-boxing) تشکیل می‌دهند؛ بازتلاش، مهلت زمانی و هدر احراز هویت همگی در زمان کامپایل inline می‌شوند.
- محافظت سختگیرانه از پیام: خطر کدگذاری درخواست (request smuggling) شامل `Content-Length` متناقض، هم‌زمان بودن `Transfer-Encoding` و `Content-Length`، و obs-fold و موارد مشابه همگی رد می‌شوند.
- JSON اختیاری: `sonic-rs` فقط زمانی که قابلیت `json` فعال باشد وارد می‌شود؛ در ساخت پیش‌فرض هیچ وابستگی JSON وجود ندارد.
- مذاکرهٔ پیش‌فرض محتوا و فشرده‌سازی معکوس جریان‌وار: وقتی فراخواننده به‌صراحت `accept-encoding` را اعلام نکرده و از `Range`/`HEAD` هم استفاده نکرده باشد، به‌طور خودکار `zstd, br, gzip` ارسال می‌شود؛ بدنهٔ پاسخ در `chunk_managed`، `into_buf` و `json` به‌صورت افزایشی رمزگشایی می‌شود؛ `auto_decompress(false)` بایت‌های فشردهٔ اصلی را حفظ می‌کند و در صورت شکست فشرده‌سازی معکوس، اتصال را آلوده می‌سازد و آن را به استخر بازنمی‌گرداند. ویژگی `compress` به‌طور پیش‌فرض فعال است.

## استفاده و رابط

نمونه‌ی زیر با `examples/req_basic.rs` مطابقت دارد: روی یک بک‌اند شبیه‌سازی‌شده‌ی قطعی، سرویس‌دهنده‌ی keep-alive راه‌اندازی شده و به‌ترتیب میانی‌افزار بازتلاش، میانی‌افزار هدر احراز هویت، `get`/`post` محلی‌به‌نورس و `into_buf` نمایش داده می‌شوند.

```rust
//! نمایش HTTP/1.1 روی بک‌اند شبیه‌سازی‌شده‌ی قطعی.
//!
//! برنامه ابتدا سرویس‌دهنده‌ی keep-alive را داخل پروسه راه‌اندازی می‌کند و به‌اختیار پاسخ اول را کوتاه می‌کند تا میانی‌افزار بازتلاش کاری داشته باشد،
//! سپس درخواست‌ها را جداگانه از طریق کلاینت تایپ‌دار و توابع دسترس‌پذیر محلی‌به‌نورس ارسال می‌کند.
//! در تمام مدت هیچ سوکت واقعی لمس نمی‌شود، بنابراین در هر پلتفرمی بلافاصله به پایان می‌رسد.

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

/// حداکثر بایت‌هایی که سرویس‌دهنده‌ی نمایشی در یک بار خواندن دریافت می‌کند.
const READ_CHUNK: usize = 4096;

/// بدنه‌ی پاسخی که سرویس‌دهنده پس از برقراری اتصال بازمی‌گرداند.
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

    // اولین درخواست با پاسخی کوتاه‌شده مواجه می‌شود؛ میانی‌افزار بازتلاش یک اتصال جدید باز کرده و موفق می‌شود.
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

    // میانی‌افزار هدر یک فیلد به درخواست عادی تزریق می‌کند.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // مسیر دسترس‌پذیر از کلاینت پیش‌فرض محلی‌به‌نورس استفاده می‌کند.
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

    // سازنده‌ی میانی‌افزار فقط یک مقدار عادی است؛ این خط فقط نشان می‌دهد بدون نگهداری کلاینت هم می‌توان مقدار کمکی هدر ساخت.
    let _mid = header_mid("x-example", "value");
  });
}

/// خواندن بایت‌های بیشتر را در `buf` ادامه می‌دهد و در پایان ورودی `false` برمی‌گرداند.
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

/// یک هدر درخواست را خوانده و طول آن را برمی‌گرداند.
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

/// پاسخ‌گویی به درخواست‌های keep-alive؛ اولین پاسخ به‌اختیار کوتاه‌شده است.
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

## کنترل ویژگی‌ها

به‌صورت پیش‌فرض هیچ وابستگی اختیاری فعال نیست.

- `json`: فعال‌سازی کدگذاری/شکدگذاری `sonic-rs`، افزودن `.json_body()`، `Response::json()` و `DefaultResponse::json()`.
- `tls`: فعال‌سازی `hio_tls`، `rustls` و `webpki-roots`؛ افزودن HTTPS، گواهی‌های ریشه‌ایِ داخلیِ Mozilla، مذاکرهٔ ALPN، `ClientBuilder::with_tls_cfg` و `with_root_cert`.

kTLS ویژگی مستقلی با نام `hio_req` ندارد: این ویژگی توسط `hio_tls/ktls` در نمودار وابستگی‌ها تعیین می‌شود. `Client::ktls_conn_cnt()` و `user_tls_size()` وضعیت offloadِ اتصال‌های خالی را گزارش می‌دهند.

در بخش وابستگی‌های `Cargo.toml` به‌دقت فعال کنید، مثلاً فعال‌سازی هم‌زمان JSON و TLS: `features = ["json", "tls"]`.

## کلاینت

`ClientBuilder::new(driver)` یک درایور دریافت می‌کند و پس از ساخت، یک `Client` قابل clone باز می‌گرداند. cloning فقط یک شمارنده‌ی ارجاع اضافه می‌کند و تمام دستگیره‌ها استخر اتصال، resolver و پیکربندی TLS را به اشتراک می‌گذارند.

زمان‌ساز در `Client<D, C = SystemClock>` و `ClientBuilder<D, C = SystemClock>` یک پارامتر ژنریک است که به‌طور پیش‌فرض از زمان‌ساز سیستم استفاده می‌کند.

پیکربندی‌های رایج:

- `with_timeout(Duration)`: مهلت پیش‌فرض برای کل درخواست؛ `.timeout()` می‌تواند به‌ازای هر درخواست آن را بازنویسی کند.
- `with_read_timeout(Duration)`: مهلت خالیِ تک‌خوانش؛ پیش‌فرض `None` است. روی دست‌زدن TLS، سرآیند پاسخ و دریافت بخش‌به‌بخشِ بدنه اعمال می‌شود؛ با هر دریافت داده به‌طور خودکار بازنشانی می‌شود، اتصال‌های خاموشِ HTTP/2 به‌طور خودکار بسته و خارج می‌شوند، و `.read_timeout()` می‌تواند آن را به‌ازای هر درخواست بازنویسی کند.
- `with_pool_cfg(PoolCfg)`: سقف اتالات بیکار برای هر ایستگاه و سراسری، و مدت زنده‌مندی اتصال بیکار.
- `with_alpn(AlpnPolicy)`: `Http1Only`، `Auto` یا `H2PriorKnowledge`.
- `with_max_redirect(u32)`: پیش‌فرض 5؛ در صورت تنظیم روی 0، از دنبال‌کردن ریدایرکت‌ها خودداری می‌شود.
- `with_resolver(Resolver)`: تحلیل‌گر DNSِ پیش‌فرض را جایگزین می‌کند (به‌طور پیش‌فرض از طریق `load_system_cfg` پیکربندی DNS سیستم بارگیری می‌شود).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: زمان‌سازِ استفاده‌شده برای نشان‌زمانِ خالی را جایگزین می‌کند و پارامتر زمان‌سازِ سازنده را به `C2` تغییر می‌دهد؛ در تست‌های قطعی، درایور شبیه‌سازی‌شدهٔ دریافتی را قرار دهید.
- `with_tls_cfg(ClientConfig)`: از پیکربندی کاملِ rustlsِ ساخته‌شده توسط فراخواننده استفاده می‌کند (جایگزینی گواهی‌های ریشه‌ایِ داخلی)؛ هنگام ساخت باز هم `alpn_protocols` را بازنویسی و استخراج کلید ترافیک را فعال می‌کند.
- `with_root_cert(der)`: یک لنگر اعتمادِ DER را بر گواهی‌های ریشه‌ایِ داخلیِ Mozilla (`webpki-roots`) اضافه می‌کند.

به‌طور پیش‌فرض گواهی‌های ریشه‌ایِ داخلیِ Mozilla (`webpki-roots`) فعال‌اند و برای درخواست از سایت‌های رایج HTTPS نیازی به پیکربندی اضافی نیست؛ اگر به گواهیِ خودامضا یا CA خصوصی نیاز دارید، می‌توانید با `.with_root_cert(der)` لنگر اعتماد اضافه کنید یا با `.with_tls_cfg(cfg)` پیکربندی را به‌طور کامل سفارشی کنید.

```rust
// مستقیماً با گواهی‌های ریشه‌ایِ داخلی به HTTPS عمومی دسترسی؛ برای CA خصوصی می‌توانید .with_root_cert(der) را فراخوانی کنید تا لنگر اعتماد اضافه شود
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

`Client` متدهای `get`، `post`، `put`، `delete`، `head`، `patch`، `options` و `request(method, url)` را ارائه می‌دهد. متدهای `RequestBuilder<'a, D, C>` همگی زنجیره‌ای‌اند و URL و فیلدها با `Cow` ورودی فراخواننده را به‌صورت امانی استفاده می‌کنند:

- `header(name, value)`: یک فیلد اضافه می‌کند و نام آن را همواره به حروف کوچک تبدیل می‌کند؛ نام و مقدار می‌توانند `&str` امانی باشند؛ اگر تعداد فیلدها از ۸ کمتر باشد، به‌صورت درون‌خطی ذخیره می‌شوند.
- `body_buf(impl IoBuf)`: پیشوند قابل‌مشاهده را به بدنه‌ی حافظه‌ای کپی می‌کند.
- `body_local(LocalBuf)`: بدنه‌ی حافظه‌ای را مستقیماً منتقل می‌کند بدون کپی.
- `body_file(file, offset, len)`: یک بازه‌ی فایل را به‌عنوان بدنه‌ی درخواست استفاده می‌کند.
- `timeout(Duration)`: مهلت این درخواست را بازنویسی می‌کند.
- `read_timeout(Duration)`: مهلت خالیِ خواندن را برای همین درخواست بازنویسی می‌کند.
- `json_body(&T)`: به JSON سریالیزه شده و نوع محتوا را تنظیم می‌کند.
- `send()`: از لوله‌ی پیش‌فرض ارسال می‌کند.
- `send_with(mid)`: یک لایه‌ی میانی‌افزار اضافی خارج از `Client::execute` می‌پیچد.
- `into_request()`: فقط URL را parse کرده و `Request` را برمی‌گرداند تا ترکیب سرویس سفارشی آسان‌تر باشد.

`Response` این‌ها را در اختیار می‌گذارد:

- `status()`: از نوع `StatusCode` است؛ `as_u16()` و `reason()` قابل‌خواندن‌اند و با `is_success()` / `is_bodyless()` دسته را تعیین می‌کنید.
- `header(name)`: اولین فیلد را بر اساس نام پیدا می‌کند؛ بدون حساسیت به بزرگ/کوچکی حروف.
- `header_li()`: یک تکرارگرِ بدون تخصیص برمی‌گرداند که تمام فیلدها را به ترتیب خطی مرور می‌کند.
- `chunk_managed()`: تکه‌ی بعدی `LocalBuf` را برمی‌گرداند؛ در پایان `None`.
- `into_buf()`: بدنهٔ باقیماندهٔ پاسخ را در یک `LocalBuf` جمع می‌کند. پاسخِ پیش‌فرضِ کلاینت بدنهٔ کامل را در اختیار دارد، بنابراین `into_buf()` به‌صورت هم‌زمان بافر را برمی‌گرداند و دیگر درون `Result` قرار نمی‌دهد.
- `json::<T>()`: بدنه‌ی باقی‌مانده‌ی پاسخ را به JSON decode می‌کند.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: مهلت خالیِ دریافت بدنهٔ پاسخ‌های بعدی را می‌خواند یا به‌صورت پویا تنظیم می‌کند.

انواع بدنهٔ درخواست، متد و کد وضعیت به‌ترتیب `Body`، `Method`، `StatusCode` و `HeaderPair` هستند؛ `Method` و `StatusCode` از `hio_http_base::vocab` می‌آیند و با سرور یک نسخهٔ مشترک دارند. متدهای گسترش‌یافته با `custom_method(name)` مطابق قواعد توکنیِ RFC 9110 اعتبارسنجی می‌شوند و یک واریانتِ متد همراه با توکن اصلی را برمی‌گردانند؛ `method(name)` در سازنده متد را مستقیماً جایگزین می‌کند.

## میانی‌افزار

میانی‌افزار بر پایه‌ی `AsyncFn` است: سرویس هر `AsyncFn(Request) -> Result<Response>` است و میانی‌افزار `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` این دو را ترکیب می‌کند و `Middleware` نتیجه‌ی ترکیب را همچنان wrap می‌کند؛ تمام زنجیره بدون توزیع پویا است.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

میانی‌افزارهایی که نیاز به نگهداری پیکربندی دارند با `Mid` پیاده‌سازی می‌شوند: روش `run` آن‌ها سرویس داخلی را به‌عنوان پارامتر ژنریک دریافت می‌کند، بنابراین توابع کمکی نیازی به نام‌گذاری نوع سرویس خاص ندارند و همچنان کاملاً تک‌نمونه باقی می‌مانند.

- `retry_mid(RetryCfg)`: فقط متدهای توان‌پذیر (idempotent) را دوباره تلاش می‌کند؛ پیش‌فرض دو بار تکرار است. `RetryCfg` از `with_max_retry`، `with_delay` و `with_backoff` پشتیبانی می‌کند و پوشش داخلی آن `UnexpectedEof`، بازنشانی اتصال، قطع لوله و مهلت‌گذری را شامل می‌شود. درخواست‌هایی که بدنهٔ آن‌ها قابل‌دوباره‌فراخوانی نیست (مانند فایل باز) تکرار نمی‌شوند.
- `timeout_mid(Duration)`: مهلت هر بار تلاش؛ در صورت timeout، `ReqError::Timeout` برمی‌گردد.
- `header_mid(name, value)`: اگر فیلد موجود نباشد، تزریق می‌شود.
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` را تزریق می‌کند.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` یک میانی‌افزار `AsyncFn` خام را می‌پذیرد و `Middleware::with_mid` یک سازنده‌ی `Mid` را؛ هر دو قابل ترکیب زنجیره‌ای تناوبی هستند.

## کلاینت پیش‌فرض محلی‌به‌نورس

`install_default_client(client)` یک کلاینت خاص را به رشته‌ی فعلی نصب می‌کند و `clear_default_client()` آن را پاک می‌کند. پس از آن می‌توان مستقیماً توابع آزاد را فراخوانی کرد بدون اینکه کلاینت را به‌صراحت نگهداری کند:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

توابع آزاد شامل `get`، `post`، `put`، `delete`، `head`، `patch`، `options` و `request(method, url)` هستند که `DefaultRequestBuilder` برمی‌گردانند و پس از ارسال، `DefaultResponse` دریافت می‌شود. اسلات پیش‌فرض با `thread_local! { LazyCell<RefCell<Option<...>>> }` ذخیره می‌شود و در صورت استفاده‌نشدن، تخصیصی صورت نمی‌گیرد.

این مسیر دسترس‌پذیر نیاز به type erasure نوع درایور دارد، بنابراین در هر فراخوانی یک future محلی جعبه‌بندی می‌شود؛ `Client` تایپ‌دار و تمام لوله‌ی میانی‌افزار بدون جعبه‌بندی باقی می‌مانند. اگر کلاینت نصب نشده باشد، ارسال `ReqError::NoDefaultClient` برمی‌گرداند.

## بازسازی اتصال و مذاکره‌ی پروتکل

اتصال‌های HTTP/1.1 بر اساس سایت در `ConnPool` قرار می‌گیرند. وقتی بدنهٔ پاسخ کاملاً تخلیه شود و `keep-alive` معتبر باشد، اجاره با `mark_reusable` به مجموعه بازمی‌گردد؛ اگر سرآیند درخواست `Connection: close` داشته باشد، حتی اگر پاسخ اتصال پایدار را اعلام کند، به مجموعه بازنمی‌گردد و فوراً دور انداخته می‌شود؛ اتصال‌هایی که زود بسته می‌شوند، دچار خطای پروتکل می‌شوند یا مهلت می‌گذرند، مستقیماً بسته می‌شوند. قلاب بازیابیِ ۱ هرتز روی مجری، اتصال‌های خالیِ منقضی‌شده را پاک می‌کند؛ `Client::idle_conn_cnt()` و `idle_site_cnt()` برای مشاهدهٔ وضعیت مجموعه قابل‌استفاده‌اند؛ `h2_conn_cnt`، `buf_live_block_cnt`، `buf_pool` و `driver` نیز نقاط مشاهدهٔ دیگر هستند.

اتصالات HTTP/2 بر اساس سایت در یک نگاشت تک‌هسته‌ای نگهداری می‌شوند و درخواست‌های متعدد روی یک اتصال، هرکدام `H2Stream` مستقل خود را دارند. پس از دریافت `GOAWAY`، شکست انتقال یا بسته‌شدن اتصال، جست‌وجوی بعدی آن را حذف می‌کند و در صورت نیاز اتصال جدیدی ایجاد می‌کند؛ این نگاشت سقفی برای تعداد سایت‌ها دارد و در صورت عبور از آن، ابتدا اتصالات غیرقابل‌استفاده حذف می‌شوند. تعداد جریان‌های هم‌زمان طبق RFC 9113 §5.1.2 برای جریان‌های ثبت‌شده شمارش می‌شود: جریان‌هایی که محلی `END_STREAM` را ارسال کرده‌اند همچنان به‌عنوان half-closed محسوب می‌شوند و تا زمانی که سمت پاسخ‌دهنده نیز کارشان تمام نشود، سهمی از ظرفیت سمت مقابل را اشغال می‌کنند. پاسخ‌های میانی `1xx` دور انداخته می‌شوند و در سقف هم‌زمانی محاسبه نمی‌شوند؛ پاسخ‌های `1xx` همراه با `END_STREAM` و همچنین پاسخ‌های `1xx` بیش از 8 مورد، همگی به‌عنوان خطای جریان باعث بازنشانی می‌شوند؛ `te` تنها وقتی مقدارش `trailers` باشد، عبور داده می‌شود و سایر فیلدهای مرتبط با اتصال به‌صورت آنلاین ارسال نمی‌شوند. `DATA`های دیرهنگام روی جریان‌های بسته‌شده همچنان در پنجرهٔ اتصال محاسبه می‌شوند؛ سهم آن‌ها نیز مانند مسیر دریافت عادی، به‌صورت دسته‌ای و بر اساس نصف پنجره بازگردانده می‌شود و `WINDOW_UPDATE` را فریم‌به‌فریم افزایش نمی‌دهند.

هنگام انتخاب پروتکل:

- پلین‌تکست به همراه `H2PriorKnowledge`: مستقیماً `TcpStream` را split کرده و دانش قبلی HTTP/2 ارسال می‌شود.
- پلین‌تکست با سایر سیاست‌ها: از HTTP/1.1 استفاده می‌شود.
- TLS: پس از دست‌دادن، ALPN خوانده می‌شود؛ اگر `h2` توافق شد، جریان TLS تقسیم و وارد HTTP/2 می‌شود. اگر در `H2PriorKnowledge`، `h2` توافق نشود، مستقیماً خطای پروتکل برگشت داده می‌شود و سایر راهبردها به HTTP/1.1 بازمی‌گردند.

اگر hostname URL یک مقدار عددی IPv4 یا IPv6 باشد، مستقیماً وصل می‌شود و استعلام DNS انجام نمی‌شود؛ برای سایر میزبان‌ها طبق RFC 8305 (Happy Eyeballs v2) عمل می‌شود: استعلام‌های AAAA و A به‌صورت موازی، مرتب‌سازی تناوبی بر اساس خانواده، شروع اتصال بعدی هر 250 میلی‌ثانیه، و اولین موفقیت‌آمیز برنده می‌شود و بقیه‌ی تلاش‌ها لغو می‌شوند. شکست یا خالی بودن استعلام یک خانواده باعث توقف خانواده‌ی دیگر نمی‌شود.

ریدایرکت به‌صورت پیش‌فرض حداکثر 5 پرش، با پشتیبانی از 301، 302، 303، 307 و 308. درخواست‌های غیرidempotent با 303 و 301/302 به `GET` تبدیل شده و بدنه‌ی درخواست حذف می‌شود، به‌همراه حذف فیلدهایی که آن بدنه را توصیف می‌کنند؛ 307/308 متد و بدنه‌ی قابل بازپخش را حفظ می‌کنند و در صورت عدم امکان بازپخش، پاسخ عودت می‌کند. `Location` نسبی طبق RFC 3986 یکپارچه می‌شود؛ ارجاعات فقط fragment مثل `#fragment` مسیر و query string فعلی را حفظ می‌کنند؛ پرش‌های cross-origin فیلدهای `authorization`، `cookie`، `proxy-authorization` و `host` قدیمی را حذف می‌کنند. با اتمام تعداد پرش‌ها `ReqError::TooManyRedirect` برمی‌گردد؛ با تنظیم `with_max_redirect` روی 0، دنبال‌کردن انجام نمی‌شود و مستقیماً پاسخ `3xx` عودت می‌کند.

## چیدمان فایل‌ها

- `src/client/`: کلاینت، سازنده، درخواست و پاسخ، کلاینت پیش‌فرض و تخصیص پروتکل. بر اساس وظیفه به `mod.rs` (هسته کلاینت و تخصیص پروتکل)، `builder.rs` (سیاست‌های کلاینت و پیکربندی TLS)، `h2_pool.rs` (جدول اتصالات چندراهه و پاک‌سازی اتصالات رهاشده)، `request.rs` (مدل درخواست و سازنده)، `response.rs` (هدرهای پاسخ و بدنه پاسخِ جریان‌دار)، `conn.rs` (انتقال و اجاره اتصال)، `redirect.rs` (بازپخش تغییرمسیر) و `default.rs` (کلاینت پیش‌فرض محلیِ رشته) تقسیم شده است.
- `src/mid.rs`: میانی‌افزار `AsyncFn`، `Next`، `pipe`، `Middleware` و بازتلاش، مهلت زمانی و تزریق هدر.
- `src/auth.rs`: تجزیه‌ی URL و authority 24 بایتی inline.
- `src/pool/`: مجموعه اتصالات رهاشده با کنترل بر اساس سایت و تعداد کل، همراه با قلاب‌های بازیافت؛ شامل `mod.rs` (سیاست‌ها)، `inner.rs` (جدول سایت‌ها و پشته LRU)، `lease.rs` (دستگیره‌های مجموعه و اجاره‌ها) و `reclaim.rs` (قلاب‌های بازیافت).
- `src/h1/`: نمای هدرهای HTTP/1.1، خواندن تقسیم‌بندی‌شده و کدگذاری درخواست؛ شامل `scan.rs`، `head.rs`، `conn.rs` و `encode.rs`. دستور زبان عمومی و پنجره خواندن از `hio_http1` گرفته شده‌اند و `scan.rs` تنها یک لایه نازکِ ویژه HTTP/1.1 را نگه می‌دارد.
- `src/h2/`: چندراهه‌سازی کلاینت HTTP/2، کنترل جریان دوطرفه، ماشین حالت جریان و ورودی اتصال؛ شامل `head.rs`، `state.rs`، `proto.rs`، `pump.rs`، `conn.rs` و `stream.rs`. رمزگذاری و رمزگشایی فریم‌ها و ثابت‌ها از `hio_h2::frame` گرفته شده‌اند.
- `src/error.rs`: `ReqError` یکپارچه، با ترنسفر شفاف خطاهای وابستگی.
- `tests/client.rs`: موارد تست end-to-end شامل HTTP/1.1، HTTP/2، آپلود فایل، ریدایرکت، JSON، میانی‌افزار، کلاینت پیش‌فرض و TLS.
- `tests/read_timeout.rs`: موارد تست مربوط به مهلت‌زمانی بی‌حرفه‌ای خواندن، بازنشانی جریان‌های کند، قطع‌شدن بدنه‌های حجیم، به‌مورث‌بردن تغییرمسیر و بیرون‌اندازی اتصالات زامبیِ چندراهه HTTP/2.
- `tests/h1.rs`: موارد تست اسکن پیام‌ها و تجزیه هدرهای HTTP/1.1.
- `tests/h2.rs`: موارد regression شامل کدگذاری/شکدگذاری HPACK، ماشین حالت فریم، کنترل جریان، لغو و بیدارکردن.
- `tests/pool.rs`: موارد تست اجاره مجموعه اتصال، سقف تعداد سایت‌ها و بازیافت.
- `tests/miri_mem.rs`: لغو، بازتلاش نیمه‌بسته، لغو صد جریان، بازگشت بازیابی به صفر و ممیزی چگالی هزار اتصال.

## آزمون

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

بخش شبیه‌سازی‌شده‌ی `tests/miri_mem.rs` تحت Tree Borrows و بررسی سختگیرانه‌ی provenance در Miri اجرا می‌شود؛ بخش loopback واقعی روی Linux و macOS هزار اتصال keep-alive ایجاد کرده، `ktls_cnt`، `user_tls_size`، `rss_delta_kb` و `kb_per_conn` را چاپ می‌کند و صحت می‌کند که تعداد descriptorها به نقطه‌ی شروع برگشته باشد. هنگامی که در Linux قابلیت `ktls` فعال باشد و کرنل ماژول `tls` را بار کرده باشد، `ktls_cnt` باید 1000 و `user_tls_size` باید 0 باشد؛ در غیر این صورت به TLS حالت کاربر بازمی‌گردد و مصرف هر اتصال کمتر از 2 KB است.

## جزئیات ارزیابی عملکرد

${ ./bench/detail.md }
