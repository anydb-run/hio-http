# hio_req

hio کا تھریڈ-لوکل HTTP کلائنٹ۔

یہ URL، کنکشن پول، HTTP/1.1 پیغامات، HTTP/2 ملٹی پلکسینگ، HPACK، DNS، TLS اور JSON کو ایک ہی لیول پر رکھتا ہے، مگر ہر حصہ خود مختار ہے: ہر کنکشن صرف ایک کور سے تعلق رکھتی ہے، حالت `Rc`، `RefCell`، `Cell` سے منظم ہوتی ہے، ہوٹ پاتھ پر نہ لاک ہیں نہ ایٹمک آپریشنز۔

اوپر کی تہیں عام کلاینٹ کی طرح `get`، `post` اور `.await` لکھ سکتی ہیں، نیچے کی تہیں پھر بھی سنگل کور کنکشن پول اور ملٹی پلکسڈ کنکشنز دوبارہ استعمال کرتی ہیں; میڈل ویئر Rust 2024 کے `AsyncFn` امتزاج پر مبنی ہے، پورا چین کمپائل ٹائم پر مونومورفو کیا جاتا ہے، `Box<dyn ...>` پیدا نہیں ہوتا۔

## کارکردگی کا جائزہ

${ ./bench.md }

## بنیادی خصوصیات

- سنگل کور لاک فری: کنکشن پول، اسٹریم ٹیبل، فلو ونڈوز سب تھریڈ ملکیت کے مطابق ماڈل کیے جاتے ہیں، کراس کور شیئر نہیں ہوتے۔
- کنکشن ری یوز: HTTP/1.1 کی اداس کنکشنز سائٹ کے مطابق واپس لی جاتی ہیں، `keep-alive` ریسپانس مکمل خالی ہونے کے بعد خود بخود پول میں واپس آ جاتی ہیں; HTTP/2 کنکشنز سائٹ کے مطابق مستقل رہتی ہیں اور دوبارہ استعمال ہوتی ہیں۔
- پروٹوکول خودکار ٹھہرائی: TLS `AlpnPolicy` کے مطابق `h2` اور `http/1.1` فراہم کرتا ہے، ہینڈشک کے بعد `alpn_protocol` کے مطابق ملٹی پلکسڈ یا پیغام کنکشن چنیا جاتا ہے; پلین ٹیکسٹ میں HTTP/2 پرائیئر نالیج کا براہِ راست استعمال ممکن ہے۔
- زیرو کاپی اپلوڈ: `.body_file(file, offset, len)` پلین ٹیکسٹ یا کینل آف لوڈ شدہ کنکشنز پر `send_file` استعمال کرتا ہے; یوزر اسپیس TLS پر خود بخود انکرپٹڈ ریڈ/لائٹ پر واپس آ جاتا ہے، ریکارڈ تحفظ کبھی نہیں ٹالتا۔
- زیرو کاپی ریسیپٹ: HTTP/2 کی `chunk_managed` براہِ راست پولڈ فریم چنکس واپس دیتی ہے; HTTP/1.1 کنکشن ریڈ ونڈو سے ایک کاپی لیتی ہے اور فوراً ونڈو واپس کر دیتی ہے۔
- مونومورفو میڈل ویئر: `AsyncFn`، `Next`، `pipe` اور `Middleware` ایک زیرو بکسنگ پائپ لائن بنتے ہیں، ری ٹرائی، ٹائم آؤٹ اور اتھنٹکیشن ہیڈرز سب کمپائل ٹائم پر ان لائن کیے جاتے ہیں۔
- سخت پیغام تحفظ: متصادم `Content-Length`، `Transfer-Encoding` اور `Content-Length` کا ساتھ ہونا، obs-fold وغیرہ ریکویسٹ اسمگلنگ کے خطرات سب مسترد کیے جاتے ہیں۔
- اختیاری JSON: `sonic-rs` صرف تب شامل ہوتا ہے جب `json` فیچر فعال ہو، ڈیفالٹ بلڈ میں JSON کا انحصار نہیں ہوتا۔
- ڈیفالٹ مواد کی سمجھوتہ کاری اور اسٹریمنگ ڈیکمپریشن: جب طلب کنندہ نے واضح طور پر `accept-encoding` متعین نہیں کیا اور `Range`/`HEAD` استعمال نہیں کی، تو خودکار طور پر `zstd, br, gzip` بھیجا جاتا ہے؛ ردِعمل کا جسم `chunk_managed`، `into_buf` اور `json` میں تدریجی طور پر ڈیکوڈ کیا جاتا ہے؛ `auto_decompress(false)` اصل کمپریسڈ بائٹس برقرار رکھتا ہے، ڈیکمپریشن کی ناکامی کنکشن کو خراب کر دیتی ہے اور اسے پول میں واپس نہیں بھیجتی۔ `compress` فیچر ڈیفالٹ طور پر فعال رہتا ہے۔

## استعمال اور انٹرفیس

نیچے دی گئی مثال `examples/req_basic.rs` سے مطابقت رکھتی ہے، یہ ایک ڈیٹرمنسٹک سمولیٹیڈ بیک اینڈ پر کیپ آلے سرور کو چلاتا ہے، ترتیب سے ری ٹرائی میڈل ویئر، اتھ ہیڈر میڈل ویئر، تھریڈ لوکل `get`/`post` اور `into_buf` کا مظاہرہ کرتا ہے۔

```rust
//! ڈیٹرمنسٹک سمولیٹیڈ بیک اینڈ پر چلنے والا HTTP/1.1 مظاہرہ۔
//!
//! پروگرام پہلے پروسیس اندر کیپ آلے سرور کو شروع کرتا ہے، پہلا ریسپانس ارادی طور پر کاٹ دیتا ہے تاکہ ری ٹرائی میڈل ویئر کو کام ملے،
//! پھر ٹائیپڈ کلاینٹ اور تھریڈ لوکل کنونینس فنکشنز کے ذریعے الگ الگ ریکویسٹس بھیجتا ہے۔
//! پورے عمل میں حقیقی سکیٹیں استعمال نہیں ہوتیں، اس لیے کسی بھی پلیٹ فارم پر فوراً چلا سکتا ہے۔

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

/// مظاہرہ سرور کی ایک بار میں زیادہ سے زیادہ بائٹس۔
const READ_CHUNK: usize = 4096;

/// کنکشن مکمل ہونے کے بعد سرور کے واپس کرنے والا ریسپانس باڈی۔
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

    // پہلی ریکویسٹ کو کاٹا ہوا ریسپانس ملتا ہے، ری ٹرائی میڈل ویئر نئی کنکشن کھول کر کامیابی حاصل کرتا ہے۔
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

    // ہیڈر میڈل ویئر عام ریکویسٹ میں ایک فیلڈ شامل کرتا ہے۔
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // کنونینس پاتھ تھریڈ لوکل ڈیفالٹ کلاینٹ استعمال کرتا ہے۔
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

    // میڈل ویئر کنسٹرکٹر بس ایک عام ویلیو ہے; یہ قطار صرف یہ دکھاتی ہے کہ کلاینٹ بغیر رکھے بھی ہیڈر ہیلپر ویلیو بنائی جا سکتی ہے۔
    let _mid = header_mid("x-example", "value");
  });
}

/// مزید بائٹس پڑھ کر `buf` میں لکھتا ہے، ان پٹ ختم ہونے پر `false` واپس کرتا ہے۔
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

/// ایک ریکویسٹ ہیڈر پڑھ کر اس کی لمبائی واپس کرتا ہے۔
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

/// کیپ آلے ریکویسٹس سروس کرنا; پہلا ریسپانس ارادی طور پر کاٹا گیا ہے۔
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

## فیچر گیٹنگ

ڈیفالٹ طور پر کوئی اختیاری انحصار فعال نہیں ہوتا۔

- `json`: `sonic-rs` کوڈیک فعال کرتا ہے، `.json_body()`، `Response::json()` اور `DefaultResponse::json()` شامل ہوتے ہیں۔
- `tls`: `hio_tls`، `rustls` اور `webpki-roots` کو فعال کرتا ہے، جس سے HTTPS، اندرونی Mozilla روٹ سرٹیفکیٹس، ALPN نیگوشیشن، `ClientBuilder::with_tls_cfg` اور `with_root_cert` شامل ہو جاتے ہیں۔

kTLS کا کوئی علیحدہ `hio_req` فیچر نہیں ہے: یہ ڈیپنڈنسی گراف میں موجود `hio_tls/ktls` سے طے ہوتا ہے۔ `Client::ktls_conn_cnt()` اور `user_tls_size()` خالی کنکشنز کی اَن لوڈنگ کی رپورٹ دیتے ہیں۔

`Cargo.toml` کے انحصارات میں ضرورت کے مطابق فعال کریں، مثلاً JSON اور TLS دونوں فعال کرنے کے لیے: `features = ["json", "tls"]`۔

## کلاینٹ

`ClientBuilder::new(driver)` ایک ڈرائیور وصول کرتا ہے، بلڈنگ کے بعد کلون ایبل `Client` ملتا ہے۔ کلوننگ صرف ایک بار ریفرانس کاؤنٹ بڑھاتی ہے، تمام ہینڈلز کنکشن پول، پارسر اور TLS کنفیگ شیئر کرتے ہیں۔

`Client<D, C = SystemClock>` اور `ClientBuilder<D, C = SystemClock>` کا کلک جینیرک پیرامیٹر ہے، ڈیفالٹ طور پر سسٹم کلک استعمال ہوتا ہے۔

عام کنفیگیشن:

- `with_timeout(Duration)`: پورے ریکویسٹ کا ڈیفالٹ ٹائم لیمٹ، `.timeout()` ریکویسٹ کے مطابق اوور رائید کر سکتا ہے۔
- `with_read_timeout(Duration)`: ایک بار پڑھائی کی خالی رہنے کی حد مقرر کرتا ہے، ڈیفالٹ `None`؛ یہ TLS ہینڈ شاکیں، ریسپانس ہیڈرز اور ریسپانس باڈی کے چنکس کی وصولی کو کور کرتا ہے، ہر بار ڈیٹا ملنے پر خودکار ری سیٹ، HTTP/2 کی خاموش ڈیڈ لینکس خود بند کر دی جاتی ہیں، `.read_timeout()` ہر درخواست کے لحاظ سے اوور رائٹ کر سکتا ہے۔
- `with_pool_cfg(PoolCfg)`: ہر سائٹ اور عالمی اداس کنکشنز کی حد، اداس لائیف ٹائم۔
- `with_alpn(AlpnPolicy)`: `Http1Only`، `Auto` یا `H2PriorKnowledge`۔
- `with_max_redirect(u32)`: ڈیفالٹ 5; 0 پر مقرر کرنے سے ری ڈائیکٹس فالو نہیں کیے جاتے۔
- `with_resolver(Resolver)`: ڈیفالٹ DNS ری زولور کو تبدیل کرتا ہے (ڈیفالٹ طور پر `load_system_cfg` کے ذریعے سسٹم کی DNS ترتیبات لوڈ کی جاتی ہیں)۔
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: خالی وقت کے ٹائم اسٹیمپ کے لیے استعمال ہونے والا کلک تبدیل کرتا ہے اور بلڈر کا کلک پیرامیٹر `C2` میں بدل دیتا ہے؛ قطعی ٹیسٹوں میں سیمولیٹڈ ڈرائیور گزاریں۔
- `with_tls_cfg(ClientConfig)`: کال کرنے والے کی تیار کردہ مکمل rustls ترتیب استعمال کرتا ہے (اندرونی روٹ سرٹیفکیٹس کو تبدیل کرتا ہے)؛ بلڈنگ کے وقت بھی `alpn_protocols` اوور رائٹ ہوتے ہیں اور ٹریفک کی کی کی استخراج فعال ہوتی ہے۔
- `with_root_cert(der)`: اندرونی Mozilla روٹ سرٹیفکیٹس (`webpki-roots`) کے اوپر ایک اضافی DER ٹرسٹ اینکر شامل کرتا ہے۔

ڈیفالٹ طور پر اندرونی Mozilla روٹ سرٹیفکیٹس (`webpki-roots`) فعال ہوتے ہیں، عام HTTPS سائٹس تک براہِ راست رسائی کے لیے کوئی اضافی ترتیب درکار نہیں؛ اگر خود دستخط شدہ یا نجی CA درکار ہو تو `.with_root_cert(der)` سے ٹرسٹ اینکر شامل کیا جا سکتا ہے، یا `.with_tls_cfg(cfg)` کے ذریعے مکمل طور پر حسبِ ضرورت ترتیب دی جا سکتی ہے۔

```rust
// اندرونی روٹ سرٹیفکیٹس سے براہِ راست عوامی HTTPS تک رسائی؛ نجی CA کے لیے .with_root_cert(der) سے اضافی ٹرسٹ اینکر شامل کیا جا سکتا ہے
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

`Client` میں `get`، `post`، `put`، `delete`، `head`، `patch`، `options` اور `request(method, url)` موجود ہیں۔ `RequestBuilder<'a, D, C>` کے تمام میتھڈز چین ایبل ہیں، URL اور فیلڈز `Cow` کے ذریعے کال کرنے والے کے ان پٹ کو بروج کرتے ہیں:

- `header(name, value)`: ایک فیلڈ شامل کرتا ہے، نام یکساں طور پر چھوٹے حروف میں بدل دیا جاتا ہے؛ نام اور قدر دونوں `&str` بروج کر سکتے ہیں، 8 سے کم فیلڈز ہونے پر وہ ان لائن محفوظ کی جاتی ہیں۔
- `body_buf(impl IoBuf)`: نمایاں پیش کردہ حصے کو میموری باڈی کے طور پر کاپی کرتا ہے۔
- `body_local(LocalBuf)`: میموری باڈی کو براہِ راست منتقل کرتا ہے، کاپی نہیں ہوتی۔
- `body_file(file, offset, len)`: فائل رینج کو ریکویسٹ باڈی کے طور پر استعمال کرتا ہے۔
- `timeout(Duration)`: موجودہ ریکویسٹ کا ٹائم لیمٹ اوور رائید کرتا ہے۔
- `read_timeout(Duration)`: اس درخواست کی پڑھائی کی خالی رہنے کی حد کو اوور رائٹ کرتا ہے۔
- `json_body(&T)`: JSON باڈی میں سیریلایز کرتا ہے اور کنٹینٹ ٹائپ مقرر کرتا ہے۔
- `send()`: ڈیفالٹ پائپ لائن سے بھیجتا ہے۔
- `send_with(mid)`: `Client::execute` کے باہر ایک اور میڈل ویئر لیول شامل کرتا ہے۔
- `into_request()`: صرف URL پارس کر کے `Request` واپس کرتا ہے، کسٹم سروس کمپوزیشن کے لیے مناسب۔

`Response` میں یہ دستیاب ہیں:

- `status()`: `StatusCode`، جس کے `as_u16()` اور `reason()` پڑھے جا سکتے ہیں، اور `is_success()` / `is_bodyless()` سے قسم کی شناخت کی جا سکتی ہے۔
- `header(name)`: نام کے مطابق پہلا فیلڈ تلاش کرتا ہے، کیس سینسیٹو۔
- `header_li()`: تمام فیلڈز کو خطی ترتیب میں عبور کرنے والا، بغیر کسی الاؤیشن کا ایٹریٹر واپس کرتا ہے۔
- `chunk_managed()`: اگلا `LocalBuf` چنک واپس کرتا ہے، ختم ہونے پر `None` واپس کرتا ہے۔
- `into_buf()`: باقی ریسپانس باڈی کو ایک `LocalBuf` میں یکجا کرتا ہے۔ ڈیفالٹ کلائنٹ ریسپانس میں مکمل ریسپانس باڈی پہلے ہی موجود ہوتی ہے، اس کا `into_buf()` فوراً بفر واپس کرتا ہے، `Result` میں پیچ کر کے نہیں۔
- `json::<T>()`: باقی ریسپانس باڈی کو JSON میں ڈیکوڈ کرتا ہے۔
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: بعد کی ریسپانس باڈی وصولی کی خالی رہنے کی حد پڑھتا یا متحرک طور پر تبدیل کرتا ہے۔

درخواست باڈی، میتھڈ، اسٹیٹس کوڈ اور ہیڈر پئیر کے ٹائپس بالترتیب `Body`، `Method`، `StatusCode` اور `HeaderPair` ہیں؛ `Method` اور `StatusCode`، `hio_http_base::vocab` سے آتے ہیں اور سرور کے ساتھ ایک ہی نسخہ شیئر کرتے ہیں۔ اضافی میتھڈز کے لیے `custom_method(name)` استعمال کیا جاتا ہے جو RFC 9110 کے ٹوکن قواعد کے مطابق تصدیق کر کے میتھڈ ویریئنٹ اور اصل ٹوکن واپس کرتا ہے؛ بلڈر کا `method(name)` میتھڈ کو براہِ راست تبدیل کر دیتا ہے۔

## میڈل ویئر

میڈل ویئر `AsyncFn` پر مبنی ہے: سروس کوئی بھی `AsyncFn(Request) -> Result<Response>` ہے، میڈل ویئر `AsyncFn(Request, Next<&S>) -> Result<Response>` ہے۔ `pipe` دونوں کو ملاتا ہے، `Middleware` ملا ہوا نتیجہ کو مزید لفٹا ہے، پورے چین میں کوئی ڈائنامک ڈسپیچ نہیں ہوتی۔

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

کنفیگیشن محفوظ کرنے والے میڈل ویئر `Mid` سے بنائے جاتے ہیں: اس کی `run` میتھڈ اندرونی سروس کو جنرک پیرامیٹر کے طور پر لیتی ہے، اس لیے ہیلپر فنکشنز کو مخصوص سروس ٹائپ کا نام لینے کی ضرورت نہیں، پھر بھی مکمل طور پر مونومورفو رہتا ہے۔

- `retry_mid(RetryCfg)`: صرف پائیڈرینٹ میتھڈز پر دوبارہ کوشش کرتا ہے؛ ڈیفالٹ دو بار ری ٹرائی۔ `RetryCfg` میں `with_max_retry`، `with_delay` اور `with_backoff` کی سہولت ہے، اندرونی جانچ `UnexpectedEof`، کنکشن ری سیٹ، ٹاربین پائپ اور ٹائیم آؤٹ کو کور کرتی ہے۔ جن درخواستوں کی ریسپانس باڈی دوبارہ نہیں بھیجی جا سکتی (جیسے کھلی ہوئی فائلیں) ان پر دوبارہ کوشش نہیں کی جاتی۔
- `timeout_mid(Duration)`: ایک بار کی کوشش کا ٹائم لیمٹ، ٹائم آؤٹ پر `ReqError::Timeout` واپس ہوتا ہے۔
- `header_mid(name, value)`: فیلڈ غائب ہو تو شامل کی جاتی ہے۔
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` شامل کرتا ہے۔

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` خام `AsyncFn` میڈل ویئر کو جڑتا ہے، `Middleware::with_mid` `Mid` کنسٹرکٹر کو جڑتا ہے، دونوں کو متبادل طور پر چین کیا جا سکتا ہے۔

## تھریڈ لوکل ڈیفالٹ کلاینٹ

`install_default_client(client)` موجودہ تھریڈ پر ایک مخصوص کلاینٹ انسٹال کرتا ہے، `clear_default_client()` اسے صاف کرتا ہے۔ اس کے بعد فری فنکشنز براہِ راست کال کیے جا سکتے ہیں، کلاینٹ ظاہری طور پر رکھے بغیر:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

فری فَنکشنز میں `get`، `post`، `put`، `delete`، `head`، `patch`، `options` اور `request(method, url)` شامل ہیں، جو `DefaultRequestBuilder` واپس کرتے ہیں؛ ارسال کے بعد `DefaultResponse` ملتا ہے۔ ڈیفالٹ اسلوٹس `thread_local! { LazyCell<RefCell<Option<...>>> }` میں محفوظ ہوتے ہیں، استعمال نہ ہونے پر کوئی الاؤیشن نہیں ہوتی۔

یہ کنونینس پاتھ مخصوص ڈرائیور ٹائپ کی محوگی ضرورت ہوتی ہے، اس لیے ہر کال میں ایک لوکل فیوچر بکس کیا جاتا ہے; ٹائیپڈ `Client` اور پوری میڈل ویئر پائپ لائن زیرو بکسنگ رہتی ہے۔ کلاینٹ انسٹال نہ ہو تو بھیجنے پر `ReqError::NoDefaultClient` واپس ہوتا ہے۔

## کنکشن ری یوز اور پروٹوکول ٹھہرائی

HTTP/1.1 کنکشنز کو سائٹ کے لحاظ سے `ConnPool` میں رکھا جاتا ہے۔ جب ریسپانس باڈی مکمل خالی ہو جائے اور `keep-alive` فعال ہو تو `mark_reusable` کے ذریعے کنکشن پول میں واپس جاتا ہے؛ اگر درخواست ہیڈر میں `Connection: close` موجود ہو تو ریسپانس کے مستقل کنکشن کے دعوے کے باوجود کنکشن پول میں واپس نہیں جاتا، پہلے سے چھوٹے ہوئے، پروٹوکول ایرر یا ٹائیم آؤٹ والے کنکشنز براہِ راست بند کر دیے جاتے ہیں۔ ایکزیکیوٹر پر 1 Hz ری کلیم ہک پرانے خالی کنکشنز صاف کرتا ہے، `Client::idle_conn_cnt()` اور `idle_site_cnt()` سے پول کی حالت دیکھی جا سکتی ہے؛ `h2_conn_cnt`، `buf_live_block_cnt`، `buf_pool` اور `driver` باقی مشاہداتی انٹرفیس ہیں۔

HTTP/2 کنکشنز کو سائٹ کے لحاظ سے سنگل کور میپ میں محفوظ کیا جاتا ہے، اور ایک ہی کنکشن پر متعدد درخواستیں اپنی الگ `H2Stream` رکھتی ہیں۔ کنکشن کو `GOAWAY` ملنے، ٹرانسمیشن ناکام ہونے یا بند ہونے کے بعد، اگلی تلاش میں اسے ہٹا دیا جاتا ہے اور حسبِ ضرورت نیا بنایا جاتا ہے؛ میپ میں سائٹوں کی حد مقرر ہے، اور حد سے تجاوز پر پہلے غیر دستیاب کنکشنز خارج کیے جاتے ہیں۔ ہم وقت اسٹریمز کی تعداد RFC 9113 §5.1.2 کے مطابق رجسٹرڈ اسٹریمز کے حساب سے لکھی جاتی ہے: مقامی طور پر `END_STREAM` بھیجی جا چکی اسٹریمز کو بھی half-closed شمار کیا جاتا ہے، اور وہ دوسرے فریق کے کوٹے پر قبضہ برقرار رکھتی ہیں جب تک جوابی سمت بھی ختم نہ ہو جائے۔ `1xx` درمیانی ردِعمل کو خارج کر دیا جاتا ہے اور ہم وقت حد میں شمار نہیں کیا جاتا؛ `END_STREAM` والے `1xx` اور 8 سے زیادہ `1xx` دونوں کو اسٹریم ایرر کے تحت ری سیٹ کیا جاتا ہے؛ `te` صرف اس وقت آگے بھیجا جاتا ہے جب اس کی قدر `trailers` ہو، باقی کنکشن سے متعلق فیلڈز آن لائن نہیں کیے جاتے۔ بند ہو چکی اسٹریم پر دیر سے آنے والے `DATA` بھی کنکشن ونڈو میں شمار ہوتے ہیں، ان کی حد بھی معمول کے وصولی راستے کی طرح نصف ونڈو کے حساب سے بڑے پیمانے پر واپس کی جاتی ہے، جس سے `WINDOW_UPDATE` فریم فریم بڑھتا نہیں۔

پروٹوکول منتخب کرتے وقت:

- پلین ٹیکسٹ + `H2PriorKnowledge`: براہِ راست `TcpStream` کو توڑتا ہے، HTTP/2 پرائیئر نالیج بھیجتا ہے۔
- پلین ٹیکسٹ + دیگر پالیسی: HTTP/1.1 استعمال ہوتا ہے۔
- TLS: ہینڈ شیک کے بعد ALPN پڑھا جاتا ہے؛ اگر `h2` طے پا جائے تو TLS اسٹریم کو تقسیم کر کے HTTP/2 میں داخل کیا جاتا ہے، جبکہ `H2PriorKnowledge` کے ذریعے `h2` طے نہ پا سکنے پر براہِ راست پروٹوکول ایرر واپس کیا جاتا ہے، اور دیگر حکمتِ عملیاں HTTP/1.1 پر واپس آ جاتی ہیں۔

URL ہوسٹ IPv4 یا IPv6 لیٹرل ہو تو براہِ راست کنکشن بنایا جاتا ہے، DNS کوئری نہیں بھیجی جاتی; دیگر ہوسٹ RFC 8305 کے Happy Eyeballs v2 کے مطابق ہاتلے جاتے ہیں: AAAA اور A کوئریز متوازی چلائی جاتی ہیں، فیملی کے مطابق الٹ باٹ کر کے ترتیب دی جاتی ہے، ہر 250 ملی سیکنڈ بعد اگلا کنکشن شروع کیا جاتا ہے، پہلی کامیاب کوشش جیتی ہے اور باقی کوششیں منسوخ کر دی جاتی ہیں۔ کسی ایک فیملی کی کوئری ناکام یا خالی ہونے سے دوسری فیملی نہیں رکتی۔

ری ڈائیکٹس ڈیفالٹ میں زیادہ سے زیادہ 5 ہاپس، 301، 302، 303، 307، 308 سپورٹ ہوتے ہیں۔ 303 اور 301/302 پر نان آئیڈیمپوٹنٹ ریکویسٹس `GET` میں تبدیل کیے جاتے ہیں اور ریکویسٹ باڈی چھوڑ دی جاتی ہے، ساتھ ہی اس باڈی کے بیان والے فیلڈز بھی ہٹا دیے جاتے ہیں; 307/308 میتھڈ اور دوبارہ کھلا سکتی باڈی برقرار رکھتے ہیں، دوبارہ کھلا نہ ہو سکے تو ریسپانس جیسا ہے ویسا واپس دیا جاتا ہے۔ ریلیٹو `Location` RFC 3986 کے مطابق ملا دیا جاتا ہے، `#fragment` جیسے صرف فریگمنٹ ریفرنسز موجودہ پاتھ اور کوئری اسٹرنگ برقرار رکھتے ہیں، کراس اورجن ہاپس `authorization`، `cookie`، `proxy-authorization` اور پرانی `host` فیلڈ ہٹا دیتے ہیں۔ ہاپس ختم ہو جائیں تو `ReqError::TooManyRedirect` واپس ہوتا ہے; `with_max_redirect` کو 0 مقرر کرنے سے فالو نہیں کیا جاتا، براہِ راست `3xx` ریسپانس واپس آتا ہے۔

## فائلوں کی ترتیب

- `src/client/`: کلائنٹ، بلڈر، درخواستیں اور جوابات، ڈیفالٹ کلائنٹ اور پروٹوکول ڈسپیکر۔ ذمہ داریوں کے مطابق اسے `mod.rs` (کلائنٹ کا مرکزی حصہ اور پروٹوکول ڈسپیکر)، `builder.rs` (کلائنٹ کی حکمتِ عملی اور TLS ترتیب)، `h2_pool.rs` (ملٹی پلکسڈ کنکشنز کی جدول اور غیر استعمال شدہ کنکشنز کی صفائی)، `request.rs` (درخواست کا ماڈل اور بلڈر)، `response.rs` (جواب کے ہیڈرز اور اسٹریم شدہ جوابی باڈی)، `conn.rs` (ٹرانسمیشن اور کنکشن کا قرضہ)، `redirect.rs` (ری ڈائریکٹ کا دوبارہ اجرا)، `default.rs` (تھریڈ لوکل ڈیفالٹ کلائنٹ) میں تقسیم کیا گیا ہے۔
- `src/mid.rs`: `AsyncFn` میڈل ویئر، `Next`، `pipe`، `Middleware` اور ری ٹرائی، ٹائم آؤٹ، ہیڈر انجیکشن۔
- `src/auth.rs`: URL پرنگ اور 24 بائٹ ان لائن اتھارٹی۔
- `src/pool/`: سائٹ اور مجموعی تعداد کے لحاظ سے کنٹرول ہونے والے غیر استعمال شدہ کنکشنز کا پول اور بازیافت کے ہکس، جنہیں `mod.rs` (حکمتِ عملی)، `inner.rs` (سائٹ جدول اور LRU ہیپ)، `lease.rs` (پول ہینڈل اور قرضے)، `reclaim.rs` (بازیافت کے ہکس) میں تقسیم کیا گیا ہے۔
- `src/h1/`: HTTP/1.1 ہیڈر ویوز، چَنک شدہ ریڈنگ اور درخواست کی انکوڈنگ، جنہیں `scan.rs`، `head.rs`، `conn.rs`، `encode.rs` میں تقسیم کیا گیا ہے؛ عمومی گرامر اور ریڈ ونڈو `hio_http1` سے حاصل کی گئی ہیں، جبکہ `scan.rs` میں صرف HTTP/1.1 کے لیے مخصوص باریک انکپسلینگ برقرار رکھی گئی ہے۔
- `src/h2/`: HTTP/2 کلائنٹ کا ملٹی پلکسنگ، دو طرفہ فلو کنٹرول، اسٹریم اسٹیٹ مشین اور کنکشن کا انٹری پوائنٹ، جنہیں `head.rs`، `state.rs`، `proto.rs`، `pump.rs`، `conn.rs`، `stream.rs` میں تقسیم کیا گیا ہے؛ فریمز کی انکوڈنگ/ڈیکوڈنگ اور مستقل قدریں `hio_h2::frame` سے حاصل کی گئی ہیں۔
- `src/error.rs`: متحدہ `ReqError`، انحصاری غلطیاں شفاف طور پر آگے بھیجی جاتی ہیں۔
- `tests/client.rs`: HTTP/1.1، HTTP/2، فائل اپلوڈ، ری ڈائیکٹ، JSON، میڈل ویئر، ڈیفالٹ کلاینٹ اور TLS اینڈ ٹو اینڈ کیسز۔
- `tests/read_timeout.rs`: ریڈنگ کی غیر فعالیت کی ٹائم آؤٹ، سست اسٹریمز کا ری سیٹ، بڑی باڈیز کا ٹرنکیٹنگ، ری ڈائریکٹ کی ورثت اور HTTP/2 ملٹی پلکسڈ زومبی کنکشنز کے اخراج کے ٹیسٹ کیسز۔
- `tests/h1.rs`: HTTP/1.1 پیغامات کی اسکیننگ اور ہیڈرز کی پارسنگ کے ٹیسٹ کیسز۔
- `tests/h2.rs`: HPACK کوڈیک، فریم اسٹیٹ مشین، فلو کنٹرول، منسوخی اور ریوکیکنگ رجیشن کیسز۔
- `tests/pool.rs`: کنکشن پول کے قرضوں، سائٹوں کی حد اور بازیافت کے ٹیسٹ کیسز۔
- `tests/miri_mem.rs`: منسوخی، آدھا پیکٹ ری ٹرائی، سو اسٹریم منسوخی، ری کلیمیشن صفر ہونا اور ہزار کنکشنز کثافت آڈٹ۔

## ٹیسٹنگ

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` کا سمولیٹیڈ حصہ Miri کے ٹری بوروز اور سخت پرووننس چیکنگ کے تحت چلتا ہے; حقیقی لوپ بیک حصہ Linux اور macOS پر ایک ہزار کیپ آلے کنکشنز قائم کرتا ہے، `ktls_cnt`، `user_tls_size`، `rss_delta_kb` اور `kb_per_conn` پرنٹ کرتا ہے، اور ڈیسکرپٹر تعداد کی تصدیق کرتا ہے کہ وہ شروع کے مقام پر واپس آ گئی ہے۔ Linux پر `ktls` فعال ہو اور کینل میں `tls` ماڈول لوڈ ہو تو `ktls_cnt` 1000 ہونا چاہیے اور `user_tls_size` 0 ہونا چاہیے; ورنہ یوزر اسپیس TLS پر واپس آ جاتا ہے، فی کنکشن استعمال 2 KB سے کم رہتا ہے۔

## کارکردگی کے جائزے کی تفصیلات

${ ./bench/detail.md }
