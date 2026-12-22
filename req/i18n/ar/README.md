# hio_req

عميل HTTP محلي للخيوط في hio.

يجمع بين عنوان URL وحقن الاتصالات ورسائل HTTP/1.1 وإعادة استخدام HTTP/2 وHPACK وDNS وTLS وJSON في طبقة واحدة، لكن كل مكوّن مستقل عن غيره: كل اتصال ينتمي إلى نواة واحدة فقط، وتُدار الحالة عبر `Rc` و`RefCell` و`Cell`، دون أي أقفال أو عمليات ذرّية في المسار الساخن.

يمكن للطبقات العليا كتابة `get` و`post` و`.await` كما في العملاء الشائعين، بينما يستمر المستوى السفلي بإعادة استخدام حقن الاتصالات أحادي النواة والاتصالات المتعددة المسارات؛ تُركَّب وسائط الخلفية باستخدام `AsyncFn` من Rust 2024، والسلسلة كاملة أحادية النوع وقت الترجمة دون توليد `Box<dyn ...>`.

## تقييم الأداء

${ ./bench.md }

## المميزات الأساسية

- نواة واحدة دون أقفال: نمذجة حقن الاتصالات وجدول التدفقات ونوافذ التدفق حسب ملكية الخيط، دون مشاركَة بين النوى.
- إعادة استخدام الاتصالات: تُسترجع اتصالات HTTP/1.1 الخاملة حسب الموقع، وبعد استنزاف استجابة `keep-alive` تُعاد إلى الحقن تلقائياً؛ اتصالات HTTP/2 تبقى مقيمة على مستوى الموقع وتُعاد استخدامها.
- تفاوض البروتوكول تلقائياً: يوفر TLS عبر `AlpnPolicy` كل من `h2` و`http/1.1`، وبعد المصافحة يُختار بين إعادة الاستخدام متعدد المسارات واتصال الرسالة عبر `alpn_protocol`؛ النص الصريح يدعم معرفة HTTP/2 مسبقة.
- رفع دون نسخ: يستخدم `.body_file(file, offset, len)` مسار `send_file` على اتصال صريح أو تفريغ نووي؛ على TLS في حالة المستخدم يعود تلقائياً للقراءة والتشفير، ولا يتجاوز حماية السجل أبداً.
- استقبال دون نسخ: يعيد `chunk_managed` في HTTP/2 كتل الإطارات المؤشرة مباشرةً؛ HTTP/1.1 ينسخ نسخة من نافذة القراءة في الاتصال ثم يعيد النافذة فوراً.
- وسائط أحادية النوع: `AsyncFn` و`Next` و`pipe` و`Middleware` تشكّل أنبوباً دون تغليف، وإعادة المحاولة والحد الأقصى وقت الانتظار ورأس المصادقة مضمّنة وقت الترجمة.
- حماية صارمة للرسائل: تُرفض مخاطر انتحال الطلب مثل تضارب `Content-Length` ووجود `Transfer-Encoding` و`Content-Length` معاً وobs-fold.
- JSON اختياري: يُستورد `sonic-rs` فقط عند تفعيل خاصية `json`، ولا توجد اعتمادية JSON في البناء الافتراضي.
- التفاوض الافتراضي على المحتوى وفك الضغط التدفقي: عندما لا يُصرِّح المستدعي صراحةً بـ `accept-encoding` ولا يستخدم `Range`/`HEAD`، يُرسَل تلقائيًا `zstd, br, gzip`، ويُفكَّ ترميز جسم الاستجابة تدريجيًا في `chunk_managed` و`into_buf` و`json`؛ يحفظ `auto_decompress(false)` بايتات الضغط الأصلية، وفشل فك الضغط يُفسد الاتصال دون إعادته إلى مجموعة الاتصالات. ميزة `compress` مفعَّلة افتراضيًا.

## الاستخدام والواجهات

المثال التالي يقابُل `examples/req_basic.rs`، يُشغّل خادم keep-alive على محاكي حتمي، ويوضّح على التوالي وسيط إعادة المحاولة ووسيط رأس المصادقة و`get`/`post` المحلي للخيط و`into_buf`.

```rust
//! عرض HTTP/1.1 يعمل على محاكي حتمي.
//!
//! يبدأ البرنامج بتشغيل خادم keep-alive داخل العملية، ويقصّ الاستجابة الأولى عمداً ليجد وسيط إعادة المحاولة عملاً،
//! ثم يرسل طلبات عبر العميل المُميَّز والدوال المريحة المحلية للخيط.
//! لا تُلمس أي محابس حقيقية، لذا يُنفَّذ فوراً على أي منصة.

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

/// الحد الأقصى للبايتات التي يقرأها خادم العرض في القراءة الواحدة.
const READ_CHUNK: usize = 4096;

/// جسم الاستجابة الذي يعيده الخادم بعد اكتمال الاتصال.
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

    // يواجه الطلب الأول استجابة مقطوعة، ويفتح وسيط إعادة المحاولة اتصالاً آخر فينجح.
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

    // يضمن وسيط الرؤوس حقلًا في الطلبات العادية.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // يستخدم المسار المريح العميل الافتراضي المحلي للخيط.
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

    // منشئ الوسيط مجرد قيمة عادية؛ هذا السطر يوضّح فقط بناء قيمة مساعدة للرؤوس دون احتفاظ بالعميل.
    let _mid = header_mid("x-example", "value");
  });
}

/// استمر في قراءة المزيد من البايتات إلى `buf`، وأرجع `false` عند نهاية الإدخال.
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

/// اقرأ رأس طلب وأرجع طوله.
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

/// قدّم طلبات keep-alive؛ الاستجابة الأولى مقطوعة عمداً.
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

## التحكم في الميزات

لا تُفعَّل أي اعتمادية اختيارية افتراضياً.

- `json`: يُفعّل ترميز وفك ترميز `sonic-rs`، ويضيف `.json_body()` و`Response::json()` و`DefaultResponse::json()`.
- `tls`: يفعّل `hio_tls` و`rustls` و`webpki-roots`، ويضيف دعم HTTPS، وشهادات الجذر المدمجة من Mozilla، والتفاوض عبر ALPN، و`ClientBuilder::with_tls_cfg` و`with_root_cert`.

لا توجد ميزة مستقلة لـ kTLS باسم `hio_req`؛ إذ يحددها مسار الاعتماد `hio_tls/ktls`. وتُبلغ الدالتان `Client::ktls_conn_cnt()` و`user_tls_size()` عن حالة تفريغ الاتصالات الخاملة.

فعّلها عند الحاجة في اعتماديات `Cargo.toml`، مثلاً تفعيل JSON وTLS معاً: `features = ["json", "tls"]`.

## العميل

`ClientBuilder::new(driver)` يستقبل محفِّزاً ويُنتج `Client` قابل للنسخ؛ النسخ يزيد عدّاد المراجع مرة واحدة فقط، وجميع المقابض تشارك حقن الاتصالات والمدقّ وإعدادات TLS.

يُعدّ المؤقت في `Client<D, C = SystemClock>` و`ClientBuilder<D, C = SystemClock>` وسيطًا عامًا، ويُستخدم مؤقت النظام افتراضيًا.

إعدادات شائعة:

- `with_timeout(Duration)`: المهلة الافتراضية للطلب كاملاً، يمكن تجاوزها لكل طلب عبر `.timeout()`.
- `with_read_timeout(Duration)`: تحدد مهلة الخمول لكل عملية قراءة، والقيمة الافتراضية هي `None`؛ وتغطي مصافحة TLS ورؤوس الاستجابة واستقبال أجزاء جسم الاستجابة. تُعاد ضبط المهلة تلقائيًا عند كل استلام للبيانات، وتُغلق الاتصالات الصامتة في HTTP/2 وتُزال تلقائيًا، كما يمكن تجاوز المهلة لكل طلب باستخدام `.read_timeout()`.
- `with_pool_cfg(PoolCfg)`: حدود اتصالات الخامل لكل موقع وعالمياً، والعمر الخامل.
- `with_alpn(AlpnPolicy)`: `Http1Only` أو `Auto` أو `H2PriorKnowledge`.
- `with_max_redirect(u32)`: الافتراضي 5؛ اجعله 0 لعدم متابعة التحويلات.
- `with_resolver(Resolver)`: تستبدل محلل DNS الافتراضي، الذي يحمّل تكوين DNS الخاص بالنظام افتراضيًا عبر `load_system_cfg`.
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: تستبدل المؤقت المستخدم لإشارات الوقت الخامل، وتغيّر وسيط المؤقت في المُنشئ إلى `C2`؛ ويُستخدم وسيط محاكاة في الاختبارات المُحددة.
- `with_tls_cfg(ClientConfig)`: تستخدم تكوين rustls كاملًا أنشأه المستدعي، وتستبدل شهادات الجذر المدمجة؛ ومع ذلك، تظل قيمة `alpn_protocols` مُتجاوزة عند الإنشاء، مع تفعيل استخلاص مفاتيح حركة المرور.
- `with_root_cert(der)`: تضيف مرساة ثقة بصيغة DER إلى شهادات الجذر المدمجة من Mozilla (المقدمة عبر `webpki-roots`).

تُفعَّل شهادات الجذر المدمجة من Mozilla (المقدمة عبر `webpki-roots`) افتراضيًا، ما يتيح طلب مواقع HTTPS الشائعة مباشرةً دون تكوين إضافي. وللاستعانة بشهادة موقعة ذاتيًا أو سلطة إصدار خاصة، يمكن استدعاء `.with_root_cert(der)` لإضافة مرساة ثقة، أو استخدام `.with_tls_cfg(cfg)` لتخصيص التكوين بالكامل.

```rust
// الوصول إلى مواقع HTTPS العامة مباشرةً باستخدام شهادات الجذر المدمجة؛ ويمكن استدعاء .with_root_cert(der) لاحقًا لإضافة مرساة ثقة لسلطة إصدار خاصة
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

يوفر `Client` الدوال `get` و`post` و`put` و`delete` و`head` و`patch` و`options` و`request(method, url)`. جميع أساليب `RequestBuilder<'a, D, C>` قابلة للتسلسل، وتستخدم `Cow` لاستعارة مدخلات المستدعي عند تحديد عنوان URL والحقول:

- `header(name, value)`: تضيف حقلًا، مع تحويل الاسم إلى أحرف صغيرة دائمًا؛ ويمكن أن يكون الاسم والقيمة من نوع `&str`، وتُخزَّن الحقول داخليًا إذا لم يتجاوز عددها 8.
- `body_buf(impl IoBuf)`: ينسخ البادئة المرئية كجسم في الذاكرة.
- `body_local(LocalBuf)`: ينقل الجسم ذاكرياً مباشرة دون نسخ.
- `body_file(file, offset, len)`: يستخدم مدى الملف كجسم الطلب.
- `timeout(Duration)`: يتجاوز مهلة هذا الطلب.
- `read_timeout(Duration)`: تتجاوز مهلة الخمول للقراءة في هذا الطلب.
- `json_body(&T)`: يسلسل إلى جسم JSON ويضبط نوع المحتوى.
- `send()`: يُرسل عبر خط الأنابيب الافتراضي.
- `send_with(mid)`: يغلّف طبقة وسيط إضافية خارج `Client::execute`.
- `into_request()`: يحلّل URL فقط ويعيد `Request`، مريح لتكوين خدمات مخصصة.

يعرض `Response`:

- `status()`: تُرجع `StatusCode`، ويمكن قراءة `as_u16()` و`reason()` منها، كما يمكن التحقق من فئتها باستخدام `is_success()` أو `is_bodyless()`.
- `header(name)`: يجد أول حقل بالاسم، دون حساسية لحالة الأحرف.
- `header_li()`: تُرجع مُكرِّرًا بدون تخصيص يتصفح جميع الحقول حسب ترتيبها في الرسالة.
- `chunk_managed()`: يعيد شريحة `LocalBuf` التالية، ويعيد `None` عند الانتهاء.
- `into_buf()`: تجمع ما تبقى من جسم الاستجابة في `LocalBuf`. وبما أن العميل الافتراضي يحتفظ بالفعل بجسم الاستجابة كاملًا، فإن `into_buf()` تُرجع المخزن المؤقت مباشرةً دون تغليفه في `Result`.
- `json::<T>()`: يفكّ تشفير جسم الاستجابة المتبقي إلى JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: تقرأ مهلة الخمول لاستقبال بقية جسم الاستجابة أو تعدّلها ديناميكيًا.

أنواع جسم الطلب والطريقة ورمز الحالة وثنائيات الرؤوس هي `Body` و`Method` و`StatusCode` و`HeaderPair` على الترتيب. وتأتي `Method` و`StatusCode` من `hio_http_base::vocab`، وهي مشتركة مع جانب الخادم. ولإضافة طرق مخصصة، يُستخدم `custom_method(name)` للتحقق من صيغة الرمز وفقًا لـ RFC 9110، ويُرجع متغير الطريقة والرمز الأصلي؛ أما `method(name)` في المُنشئ فيستبدل الطريقة مباشرةً.

## الوسائط

الوسائط مبنية على `AsyncFn`: الخدمة هي أي `AsyncFn(Request) -> Result<Response>`، والوسيط هو `AsyncFn(Request, Next<&S>) -> Result<Response>`. تجمّع `pipe` الاثنتين، و`Middleware` يغلّف النتيجة المجمعة، والسلسلة كاملة بلا توزيع ديناميكي.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

الوسيط الذي يحتاج لحفظ إعداد يستخدم `Mid`: دالة `run` تستقبل الخدمة الداخلية كمعامل عام، لذا لا تحتاج دوال المساعدة لتسمية أنواع خدمات محددة، وتبقى مكمّلة بشكل كامل.

- `retry_mid(RetryCfg)`: تعيد المحاولة فقط للطلبات القابلة للتكرار؛ ويبلغ العدد الافتراضي للمحاولات اثنتين. تدعم `RetryCfg` الخيارات `with_max_retry` و`with_delay` و`with_backoff`، كما تشمل افتراضيًا إعادة المحاولة عند `UnexpectedEof` وإعادة تعيين الاتصال وانقطاع الأنبوب وتجاوز المهلة. ولا تُعاد محاولة الطلبات التي لا يمكن إعادة تشغيل جسمها، مثل تلك التي تستخدم ملفات مفتوحة.
- `timeout_mid(Duration)`: مهلة المحاولة الواحدة، عند انتهاء المهلة يعيد `ReqError::Timeout`.
- `header_mid(name, value)`: يضمن الحقل عند غيابه.
- `bearer_auth_mid(token)`: يضمن `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` يستقبل وسيط `AsyncFn` خام، و`Middleware::with_mid` يستقبل منشئ `Mid`، ويمكن تبادلهما في سلسلة.

## العميل الافتراضي المحلي للخيط

`install_default_client(client)` يثبت عميلاً محدداً على الخيط الحالي، و`clear_default_client()` يمسح. بعد ذلك يمكن استدعاء الدوال الحرة مباشرة دون احتفاظ صريح بالعميل:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

تشمل الدوال الحرة `get` و`post` و`put` و`delete` و`head` و`patch` و`options` و`request(method, url)`، وتُرجع `DefaultRequestBuilder`، التي تُنتج `DefaultResponse` بعد إرسال الطلب. تُخزَّن الخانات الافتراضية باستخدام `thread_local! { LazyCell<RefCell<Option<...>>> }`، ولا يتم تخصيص أي ذاكرة عند عدم استخدامها.

يحتاج هذا المسار المريح لمحو أنواع المحفِّزات المحددة، لذا كل استدعاء يغلّف future محلياً؛ العميل المُميَّز `Client` وخط أنابيب الوسائط كاملاً يبقيا دون تغليف. الإرسال دون عميل مثبّت يعيد `ReqError::NoDefaultClient`.

## إعادة استخدام الاتصالات وتفاوض البروتوكول

تُوضع اتصالات HTTP/1.1 في `ConnPool` حسب الموقع. وعندما يُفرَّغ جسم الاستجابة بالكامل وتظل خاصية `keep-alive` فعالة، تُعاد الإيجار إلى المجمع باستخدام `mark_reusable`. أما إذا تضمنت رؤوس الطلب `Connection: close`، فلا تُعاد الاتصالات إلى المجمع حتى لو أعلنت الاستجابة عن اتصال دائم، بل تُتخلص منها مبكرًا؛ كما تُغلق مباشرةً الاتصالات التي تواجه أخطاء بروتوكولية أو تتجاوز المهلة. وتنظّف آلية استرداد تعمل بمعدل مرة كل ثانية على منفذ التنفيذ الاتصالات الخاملة منتهية الصلاحية، ويمكن مراقبة حالة المجمع عبر `Client::idle_conn_cnt()` و`idle_site_cnt()`؛ أما `h2_conn_cnt` و`buf_live_block_cnt` و`buf_pool` و`driver` فهي منافذ المراقبة المتبقية.

تُحفَظ اتصالات HTTP/2 حسب الموقع في خريطة أحادية النواة، ويملك كل طلب على نفس الاتصال `H2Stream` مستقلًا. بعد استلام الاتصال `GOAWAY` أو فشل النقل أو إغلاقه، يُزال في عملية البحث التالية وتُنشأ اتصالات جديدة عند الحاجة؛ وتفرض الخريطة حدًا أقصى للمواقع، وعند تجاوزه تُستبعد أولًا الاتصالات غير المتاحة. يُحصى عدد التدفقات المتزامنة وفقًا للتدفقات المسجلة في RFC 9113 §5.1.2: تبقى التدفقات التي أُرسلت محليًا مع `END_STREAM` مصنَّفةً ضمن half-closed، وتشغل حصة لدى الطرف الآخر حتى تنتهي جهة الاستجابة أيضًا. تُستبعد الاستجابات الوسيطة `1xx` ولا تُحتسب ضمن حد التدفقات المتزامنة، وتُعاد تعيين الأخطاء في التدفقات لكل من `1xx` المصحوب بـ `END_STREAM` وأي عدد يتجاوز 8 من `1xx`؛ ولا يُمرَّر حقل `te` إلا عندما تكون قيمته `trailers`، بينما لا تُرسَل بقية الحقول المتعلقة بالاتصال. لا تزال حزم `DATA` المتأخرة على تدفق مُغلق تُحتسب ضمن نافذة الاتصال، وتُعاد حصتها دفعةً واحدة بنصف النافذة تمامًا كما في مسار الاستلام العادي، دون تضخيم `WINDOW_UPDATE` إطارًا تلو الآخر.

عند اختيار البروتوكول:

- صريح مع `H2PriorKnowledge`: قسّم `TcpStream` مباشرةً وأرسل معرفة HTTP/2 مسبقة.
- صريح مع سياسات أخرى: استخدم HTTP/1.1.
- TLS: تُقرأ ALPN بعد المصافحة؛ عند التفاوض على `h2` يُقسَّم تدفق TLS للدخول إلى HTTP/2. وإذا لم يتم التفاوض على `h2` باستخدام `H2PriorKnowledge`، يُرجَع خطأ بروتوكول مباشرة، بينما تعود الاستراتيجيات الأخرى إلى HTTP/1.1.

إذا كان مضيف URL قيمة IPv4 أو IPv6 حرفية، اتصل مباشرة دون استعلام DNS؛ سائر المضيفات تُتعامل حسب RFC 8305 Happy Eyeballs v2: استعلامات AAAA وA متوازية، متداخلة حسب العائلة، اتصال جديد كل 250 ملي ثانية، أول نجاح يفوز ويلغي باقي المحاولات. فشل أو فراغ استعلام في عائلة لا يعيق الأخرى.

التحويلات افتراضياً بحد أقصى 5 قفزات، مع دعم 301 و302 و303 و307 و308. الطلبات غير المقوّمة في 303 و301/302 تتحول إلى `GET` ويُتخلّى عن الجسم، مع إزالة الحقول المصفّة لذلك الجسم؛ 307/308 تحافظ على الطريقة والجسم القابل لإعادة العرض، وغير القابل يعيد الاستجابة كما هي. `Location` النسبي يدمج حسب RFC 3986، مراجع `#fragment` فقط تحافظ على المسار وسلسلة الاستعلام الحاليين، التحويلات عبر النطاق تزيل `authorization` و`cookie` و`proxy-authorization` وقديم `host`. عند استنفاد القفزات يعيد `ReqError::TooManyRedirect`؛ ضبط `with_max_redirect` على 0 يعني عدم المتابعة وإرجاع استجابة `3xx` مباشرة.

## تخطيط الملفات

- `src/client/`: العميل والبنّاء والطلب والاستجابة والعميل الافتراضي وموزّع البروتوكولات. مُقسّمة حسب المسؤولية إلى `mod.rs` (نواة العميل وموزّع البروتوكولات)، و`builder.rs` (سياسات العميل وإعدادات TLS)، و`h2_pool.rs` (جدول الاتصالات متعددة الإرسال وتنظيف الخاملات)، و`request.rs` (نموذج الطلب والبنّاء)، و`response.rs` (ترويسة الاستجابة وجسمها المتدفق)، و`conn.rs` (الإرسال وعقود الاتصال)، و`redirect.rs` (إعادة تشغيل إعادة التوجيه)، و`default.rs` (العميل الافتراضي المحلّي على مستوى الخيط).
- `src/mid.rs`: وسائط `AsyncFn` و`Next` و`pipe` و`Middleware` وإعادة المحاولة والحد الأقصى وزامن الحقول.
- `src/auth.rs`: تحليل URL وسلطة مضمّنة من 24 بايت.
- `src/pool/`: مجمّع اتصالات خاملة يُتحكّم فيه حسب الموقع والإجمالي مع خطافات استرداد، ومُقسّم إلى `mod.rs` (السياسات) و`inner.rs` (جدول المواقع ومكدّس LRU) و`lease.rs` (مقابض المجمّع والعقود) و`reclaim.rs` (خطافات الاسترداد).
- `src/h1/`: عرض ترويسات HTTP/1.1 والقراءة المجزأة وترميز الطلبات، ومُقسّمة إلى `scan.rs` و`head.rs` و`conn.rs` و`encode.rs`؛ وتأتي القواعد النحوية العامة ونافذة القراءة من `hio_http1`، بينما تحتفظ `scan.rs` بغلاف رفيع مخصّص لـ HTTP/1.1 فقط.
- `src/h2/`: الإرسال المتعدد لعميل HTTP/2 والتحكم الثنائي في التدفق وآلة حالة التدفق ونقطة دخول الاتصال، ومُقسّمة إلى `head.rs` و`state.rs` و`proto.rs` و`pump.rs` و`conn.rs` و`stream.rs`؛ ويأتي ترميز وفك ترميز الإطارات والثوابت من `hio_h2::frame`.
- `src/error.rs`: `ReqError` موحّد مع تمرير شفاف لأخطاء الاعتماديات.
- `tests/client.rs`: حالات اختبار من طرف لآخر لـHTTP/1.1 وHTTP/2 ورفع الملفات والتحويل وJSON والوسائط والعميل الافتراضي وTLS.
- `tests/read_timeout.rs`: حالات اختبار مهلة الخمول عند القراءة وإعادة تعيين التدفقات البطيئة وقطع الأجسام الكبيرة وتوريث إعادة التوجيه وطرد اتصالات HTTP/2 المتعددة الإرسال الهامدة.
- `tests/h1.rs`: حالات اختبار فحص رسائل HTTP/1.1 وتحليل الترويسات.
- `tests/h2.rs`: حالات اختبار رجعية لترميز وفك ترميز HPACK وآلة حالة الإطارات والتحكم في التدفق والإلغاء والاستيقاظ.
- `tests/pool.rs`: حالات اختبار عقود مجمّع الاتصالات والحد الأقصى للمواقع والاسترداد.
- `tests/miri_mem.rs`: الإلغاء وإعادة محاولة الحزمة الناقصة وإلغاء مئة تدفق واسترداد إلى صفر وتدقيق كثافة ألف اتصال.

## الاختبارات

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

جزء المحاكاة في `tests/miri_mem.rs` يعمل تحت Tree Borrows وفحص المصدر الصارم في Miri؛ الجزء الحقيقي بالحلقة العائدة ينشئ ألف اتصال keep-alive على Linux وmacOS، ويظهر `ktls_cnt` و`user_tls_size` و`rss_delta_kb` و`kb_per_conn`، ويتحقق من عودة عدد المُصفِّفات إلى نقطة البداية. على Linux مع تفعيل `ktls` وتحميل النواة لـ`tls`، يجب أن يكون `ktls_cnt` بقيمة 1000 و`user_tls_size` بقيمة 0؛ وإلا يُرجع لتشفير TLS في حالة المستخدم، بحجم كل اتصال أقل من 2 ك.ب.

## تفاصيل تقييم الأداء

${ ./bench/detail.md }
