# hio_req

hio-ийн утасны хэсэгт HTTP клиент.

Тэр URL болон холболтын пул, HTTP/1.1 мессеж, HTTP/2 мультиплекс, HPACK, DNS, TLS болон JSON-ийг нэг давхард хамруулдаг, гэхдээ бүрэлдэхүүн хэсгүүд хоорондоо бие даасан: бүр холболт зөвхөн нэг цэгийнд хамаарна, төлөвийг `Rc`, `RefCell`, `Cell`-ээр удирддаг, эл нал замд хэргэлт болон атомар үйлдлүүд байхгүй.

Дээд давхарга ердийн клиентийн адил `get`, `post` болон `.await` бичиж болно; доод давхарга нэг цөмийн холболтын пул болон мультиплекс холболтыг үргэлжлүүлэн дахин ашиглана; дунд давхаргуудыг Rust 2024-ийн `AsyncFn`-ээр нэгтгэж, бүхэл хэлхээг компиляцийн үед мономорфжуулна, ингэснээр `Box<dyn ...>` үүсгэдэггүй.

## Гүйцэтгэлийн үнэлгээ

${ ./bench.md }

## Үндсэн онцлог

- Ил хэдэн хэргэлтгүй: холболтын пул, урсгалын хүснэгт, урсгалын цонх бүгд шигтгээний эрх зүйн загвараар загварчлагдаж, цэгүүдийн хооронд хуваалдаггүй.
- Холболтыг дахин ашиглах: HTTP/1.1 хайртай холболтууд сайтаар цуглуулдаг, `keep-alive` хариу бүрэн цэвэрлэгдсэнийхүү автоматаар пул руу буцдаг; HTTP/2 холболтууд сайтаар байнга хадгалагдаж дахин ашиглагддаг.
- Протоколыг автоматаар зөвшилцөх: TLS `AlpnPolicy`-ээр `h2` болон `http/1.1`-ийг санал болгоно, гар хураалтын дараа `alpn_protocol`-ээр мультиплекс эсвэл мессеж холболт сонгоно; цэвэр текстээр шууд HTTP/2 өмнө мэдлэг ашиглах боломжтой.
- Нууцлахгүй илгээлт: `.body_file(file, offset, len)` цэвэр текст эсвэл дотоод буулгасан холболтууд дээр `send_file` ашигладаг; хэрэглэгчийн орчны TLS дээр автоматаар шифрлэгдсэн уншилт бичлэлд буцаж, бичлэгийн хамгааллыг хэзээ ч оролцохгүй.
- Нууцлахгүй хүлээлт: HTTP/2-ийн `chunk_managed` пуллагдсан фрейм блокүүдийг шууд буцаана; HTTP/1.1 холболтын уншлагын цонхноос нэг хуулбар хийгээд тухад цонхыг буцааж өгнө.
- Монотой дундаж хэсэг: `AsyncFn`, `Next`, `pipe` болон `Middleware` түүвэрлэхгүй хоолой бүрдүүлдэг, дахин оролдлого, хугацаа дуусалт болон эрхлэгчийн толгойн хэсгүүд бүгд компилацийн үед дотогшууд болдог.
- Хатуу мессежийн хамгаалалт: өрсөлдөөнтэй `Content-Length`, `Transfer-Encoding` ба `Content-Length` хооронд зэрэгцэх, obs-fold болон бусад хүсэлтийн сүлдлэлтийн эрсдлүүд бүгд үл хүлээгдэнэ.
- Сонголтой JSON: зөвхөн `json` онцлог идэвхжүүлсэн үед `sonic-rs`-ийг оруулна; үндсэн барилгад JSON хамааралгүй.
- Анхдагч агуулгын тохиролцоо болон урсгалын шахалт тайлалт: дуудлагч `accept-encoding`-ийг илэрхийлэн заагаагүй мөн `Range`/`HEAD` ашиглаагүй үед автоматаар `zstd, br, gzip` илгээнэ; хариуны бие `chunk_managed`, `into_buf` болон `json`-д нэмэгдэн тайлна; `auto_decompress(false)` анхны шахалттай байтнуудыг хадгална, шахалт тайлалт алдаа гарвал холболтыг хордуулж пулд буцаахгүй. `compress` онцлог анхдагчаар идэвхтэй.

## Хэрэглээ ба интерфейс

Дараах жишээ нь `examples/req_basic.rs`-тэй харгалзаж, тодорхойлогдсон загварчлалтын арын дээр keep-alive серверийг эхлүүлж, дараалан дахин оролдлогын дундаж хэсэг, эрхлэгчийн толгойн хэсгийн дундаж хэсэг, шигтгээний орон зайн `get`/`post` болон `into_buf`-ийг харуулна.

```rust
//! Тодорхойлогдсон загварчлалтын арын дээр ажиллаж буй HTTP/1.1 жишээ.
//!
//! Программа эхлүүлэлтээр процесс дотор keep-alive серверийг эхлүүлж, эхний хариуг гүйцэд огтолж дундаж хэсэгт ажил өгнө,
//! Дараа нь төрөлтэй клиент болон шигтгээний орон зайн дотор хялбарчлалт функсуудаар хүсэлт илгээнэ.
//! Бүх явцад бодит зэрэгнийг бүү хайрцдаггүй тул аливаа платформ дээр шууд гүйцэтгэгдэнэ.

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

/// Жишээ сервер нэг удаагийн уншилтад хамгийн их байтын тоо.
const READ_CHUNK: usize = 4096;

/// Холболт хэвийн бол серверийн буцааж өгдөг хариуны биел.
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

    // Эхний хүсэлт огтлосон хариутай таарна, дахин оролдлогын дундаж хэсэг өөр холболт нээж амжилттай болно.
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

    // Толгойн хэсгийн дундаж хэсэг ердийн хүсэлтэд нэг талбар оруулна.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Хялбарчлалтын зам шигтгээний орон зайн үндсэн клиент ашиглах.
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

    // Дундаж хэсгийн үүсгэгч нь зүгээр нэг утга; энэ мөр зөвхөн клиент барьж байгаагүй ч толгойн туслах утгийг бүрдүүлж болохыг харуулна.
    let _mid = header_mid("x-example", "value");
  });
}

/// `buf`-д илүү байт унших, оролт дууссан үед `false` буцаана.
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

/// Хүсэлтийн толгойг унших ба үүний уртыг буцаана.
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

/// Keep-alive хүсэлтүүдийг үйлчилнэ; эхний хариуг гүйцэд огтосно.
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

## Үзүүлэлтийн хаалга

Үндсэнээр ямар ч сонголтой хамаарал идэвхжүүлэхгүй.

- `json`: `sonic-rs` кодлалт/декодлалтыг идэвхжүүлж, `.json_body()`, `Response::json()` ба `DefaultResponse::json()`-ийг нэмнэ.
- `tls`: `hio_tls`, `rustls` болон `webpki-roots`-ыг идэвхжүүлж, HTTPS, суурь Mozilla гэрчилгээ, ALPN хэлэлцээр, `ClientBuilder::with_tls_cfg` болон `with_root_cert`-ыг нэмнэ.

kTLS-д тусдаа `hio_req` үзүүлэлт байхгүй: түүнийг хамаарлын диаграмм дахь `hio_tls/ktls` тодорхойлно. `Client::ktls_conn_cnt()` болон `user_tls_size()` нь сул холболтын ачаалал тайлах байдлыг мэдээлнэ.

`Cargo.toml` хамаарлуудад хэрэгцээнээр нээх, жишээ нь JSON ба TLS-ийг нэгэн зэрэг идэвхжүүлэх: `features = ["json", "tls"]`.

## Клиент

`ClientBuilder::new(driver)` нэг драйвер хүлээн авч, барилгаалсны дараа хуулбарлагдах боломжтой `Client` гарна. Хуулбарлах нь зөвхөн нэг ишлэлийн тоог нэмэгдүүлдэг, бүх гаргууд холболтын пул, задлагч ба TLS тохиргоог хуваадаг.

`Client<D, C = SystemClock>` болон `ClientBuilder<D, C = SystemClock>`-ийн цаг нь генерик параметр бөгөөд анхнаас системийн цагийг ашиглана.

Ерөнхий тохиргоо:

- `with_timeout(Duration)`: бүх хүсэлтийн үндсэн хугацаа, `.timeout()` хүсэлт бүрээр дайрах боломжтой.
- `with_read_timeout(Duration)`: нэг удаагийн уншилтын идэвхгүй хугацаа; анхнаас `None`. TLS гарын үсэг, хариу толгой болон хариу биеийн хэсгээр ирэх өгөгдлийг халдаж, өгөгдөл ирэх бүрд автоматаар дахин тохируулна. HTTP/2-ын дуугүй хаагдсан холболтыг автоматаар хааж хасна. `.read_timeout()`-оор хүсэлт тутамд халдаж болно.
- `with_pool_cfg(PoolCfg)`: сайт бүр ба ерөнхийд хайртай холболтын хязгаар, хайртай хугацаа.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` эсвэл `H2PriorKnowledge`.
- `with_max_redirect(u32)`: үндсэн 5; 0-д тохируулбал чирлийг дагахгүй.
- `with_resolver(Resolver)`: анхны DNS тайлбарлагчийг сольно (анхнаас `load_system_cfg`-ээр системийн DNS тохиргоог ачилна).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: идэвхгүй байх хугацааны тамга ашиглах цагийг сольж, бүтээгчийн цагийн параметрийг `C2` болгон өөрчилнө; тодорхойлогдох туршилтанд дуурайлтын драйверийг дамжуулна.
- `with_tls_cfg(ClientConfig)`: дуудлагч бүтээсэн бүрэн rustls тохиргоог ашиглана (суурь гэрчилгээг сольж). Бүтээх үед `alpn_protocols`-ыг мөн халдаж, урсгалын түлхүүр гарган авахыг идэвхжүүлнэ.
- `with_root_cert(der)`: суурь Mozilla гэрчилгээнд (`webpki-roots`) нэмж нэг DER итгэлтэй цэгийг нэмнэ.

Анхнаас суурь Mozilla гэрчилгээ (`webpki-roots`) идэвхтэй байдаг тул түгээмэл HTTPS сайтуудад нэмэлт тохиргоогүйгээр шууд хүсэлт илгээж болно. Өөрийн гарын үсэгтэй эсвэл хувийн CA хэрэглэх бол `.with_root_cert(der)`-ээр итгэлтэй цэг нэмэх, эсвэл `.with_tls_cfg(cfg)`-ээр бүрэн хувийн тохиргоо хийж болно.

```rust
// Суурь гэрчилгээг шууд ашиглан олон нийтийн HTTPS-тэй холбогдох; хувийн CA бол .with_root_cert(der)-ээр итгэлтэй цэг нэмнэ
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

`Client` нь `get`, `post`, `put`, `delete`, `head`, `patch`, `options` болон `request(method, url)`-ыг санал болгоно. `RequestBuilder<'a, D, C>`-ийн аргууд бүгд гинжин холбоотой бөгөөд URL болон талбарууд `Cow` ашиглан дуудлагчийн оролтыг зээлдэнэ:

- `header(name, value)`: талбар нэмнэ; нэрийг заавал жижиг үсэгт шилжүүлнэ. Нэр болон утга нь `&str`-ийг зээлдэж болно; талбар 8-аас хэтрэхгүй бол дотроо шууд хадгална.
- `body_buf(impl IoBuf)`: харагдах утгыг дотоодын биелд хуулбарлана.
- `body_local(LocalBuf)`: дотоодын биелийг шууд шилжүүлнэ, хуулбар хийхгүй.
- `body_file(file, offset, len)`: файл хайлтыг хүсэлтийн биелд ашиглах.
- `timeout(Duration)`: энэ хүсэлтийн хугацааг дайрах.
- `read_timeout(Duration)`: энэ удаагийн хүсэлтийн уншилтын идэвхгүй хугацааг халдаж тохируулна.
- `json_body(&T)`: JSON биелд цуврүүлж агууламжийн төрлийг тохируулах.
- `send()`: үндсэн хоолойгоор илгээх.
- `send_with(mid)`: `Client::execute`-ийн гадна дахин нэг давхар дундаж хэсэг ороох.
- `into_request()`: зөвхөн URL-ийг задлан `Request` буцаана, өөрийн үйлчилгээг нэгтгэхэд тохиромжтой.

`Response` дараахыг ил хэвтэнэ:

- `status()`: `StatusCode`; `as_u16()` болон `reason()`-ыг уншиж, `is_success()` / `is_bodyless()`-ээр төрлийг нь тодорхойлно.
- `header(name)`: нэрийгээр эхний талбарыг олох, цэг хаяггүй.
- `header_li()`: бүх талбарыг шугамын дарааллаар давтах, хуваарилалтгүй итератор буцаана.
- `chunk_managed()`: дараах `LocalBuf` хэсгийг буцаана, дууссан үед `None`.
- `into_buf()`: үлдсэн хариу биеийг нэг `LocalBuf`-д нэгтгэнэ. Анхны клиентийн хариу аль хэдийн бүтэн хариу биеийг эзэмшдэг тул `into_buf()` нь буферийг шууд буцааж, `Result`-аар орооногүй.
- `json::<T>()`: үлдсэн хариуны биелд JSON-д задалах.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: дараагийн хариу биеийг хүлээн авах идэвхгүй хугацааг унших эсвэл динамик өөрчлөх.

Хүсэлтийн бие, арга болон статус кодын төрөл нь харгалзан `Body`, `Method`, `StatusCode` болон `HeaderPair` юм. `Method` болон `StatusCode` нь `hio_http_base::vocab`-оос ирэх бөгөөд сервертэй нэг ижил багцыг хамтран ашиглана. Нэмэлт аргыг `custom_method(name)` ашиглан RFC 9110-ын token синтаксээр шалгана; аргын хувилбар болон анхны token-ыг буцаана. Бүтээгчийн `method(name)` нь аргыг шууд сольж өгнө.

## Дундаж хэсэг

Дундаж хэсэг нь `AsyncFn`-д суурилсан: үйлчилгээ нь аливаа `AsyncFn(Request) -> Result<Response>`, дундаж хэсэг нь `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` хоёрыг нэгтгэнэ, `Middleware` нэгтгэсэн үр дүнг дахин орооно, бүх хэлхээ динамик жигнэлтгүй.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Тохиргоо хадгалах шаардлагатай дундаж хэсэг `Mid` хэрэгжүүлэлт ашигладаг: түүний `run` арга дотоод үйлчилгээг үеийн параметрээр авч, туслах функсүүд тодорхой үйлчилгээний төрлийг нэрлэх шаардлагагүй, гэхдээ бүрэн монотой.

- `retry_mid(RetryCfg)`: зөвхөн давтаж болгох аргуудыг дахин оролдоно; анхнаас хоёр удаа дахин оролдоно. `RetryCfg` нь `with_max_retry`, `with_delay` болон `with_backoff`-ыг дэмждэг. Дотроо `UnexpectedEof`, холболтын дахин тохируулга, тасарсан хоолой болон хугацаа дууссан нөхцөлийг тодорхойлно. Хариу биеийг дахин илгээх боломжгүй хүсэлтүүд (жишээлбэл, нээгдсэн файл) дахин оролдохгүй.
- `timeout_mid(Duration)`: нэг оролдлогын хугацаа, хугацаа дуусахад `ReqError::Timeout` буцна.
- `header_mid(name, value)`: талбар дутагдахад оруулах.
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` оруулах.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` хөдөө `AsyncFn` дундаж хэсгийг холбоно, `Middleware::with_mid` `Mid` үүсгэгчийг холбоно, хоёул нь аль алиныг нь дараалж хэлхээлж болно.

## Шигтгээний орон зайн үндсэн клиент

`install_default_client(client)` тодорхой клиентийг одоогоор зурхсан шигтгээнд суурина, `clear_default_client()` цэвэрлэнэ. Тэгсний дараа клиентийг илэрхийтэй барьж байхаас гадна эрх чөлөөт функсүүдийг шууд дуудж болно:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Чөлөөт функцүүдэд `get`, `post`, `put`, `delete`, `head`, `patch`, `options` болон `request(method, url)` багтана. Тэд `DefaultRequestBuilder` буцааж, илгээсний дараа `DefaultResponse` авна. Анхны сул орон зайг `thread_local! { LazyCell<RefCell<Option<...>>> }` ашиглан хадгалдаг тул ашиглагдаагүй үед хуваарилалт хийхгүй.

Энэ хялбарчлалтын зам тодорхой драйверийн төрлийг устгах ёстой тул бүр дуудагууд бүрэлдэхүүн дотоод хувиар бүрлэгдэнэ; төрөлтэй `Client` болон бүх дундаж хэсгийн хоолой түүвэрлэхгүй хэвээр байна. Клиент сууриллаагүй үед илгээлт `ReqError::NoDefaultClient` буцана.

## Холболтыг дахин ашиглах болон протоколыг зөвшилцөх

HTTP/1.1 холболтуудыг сайт тутам `ConnPool`-д хадгална. Хариу бие бүрэн уншигдсан бөгөөд `keep-alive` хүчинтэй бол зээл нь `mark_reusable`-аар эргүүлэн багцална. Хүсэлтийн толгой `Connection: close` агуулж байвал хариу тогтмол холболт гэж мэдэгдсэн ч эргүүлэн багцлахгүй; хугацаа дууссан, протоколын алдаатай эсвэл урьдчилан хаягдсан холболтуудыг шууд хаана. Гүйцэтгэгч дээрх 1 Hz-ийн буцааж авах хук нь хугацаа нь өнгөрсөн сул холболтуудыг арилгана. `Client::idle_conn_cnt()`, `idle_site_cnt()`-оор багцын төлөвийг ажиглаж болно; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` болон `driver` нь бусад ажиглалтын цэгүүд юм.

HTTP/2 холболтуудыг домен бүрээр нэг цөмийн зураглалд хадгална; нэг холболтын олон хүсэлт тус бүр өөрийн `H2Stream`-ийг эзэмшнэ. Холболт `GOAWAY` хүлээн авсан, дамжуулалт бүтэлгүйтсэн эсвэл хаагдсаны дараа дараагийн хайлтын үед түүнийг хасаж шаардлагаар шинээр үүсгэнэ; зураглалд доменын дээд хязгаар тогтоосон бөгөөд түүнийг давбал эхлээд ашиглах боломжгүй холболтуудыг хасна. Зэрэгцээ урсгалын тоог RFC 9113 §5.1.2-ын дагуу бүртгэлд байгаа урсгалаар тооцно: локалаас `END_STREAM` илгээсэн урсгалыг хагас хаасан гэж үзэж, хариуны чиглэл ч дуусах хүртэл эсрэг талын орон тоог эзэлнэ. `1xx` дундын хариуг хаяж зэрэгцээ дээд хязгаарт тооцохгүй; `END_STREAM` бүхий `1xx` болон 8-аас олон `1xx`-ийг урсгалын алдаагаар дахин тохируулна; `te`-г зөвхөн утга нь `trailers` байх үед дамжуулна, холболтотой холбоотой бусад талбарыг шугамд оруулахгүй. Хаагдсан урсгалд оройтож ирсэн `DATA`-г холболтын цонхонд мөн тооцно; түүний хэмжээг хэвийн хүлээн авах замаар шиг хагас цонхоор багцалан буцаах тул `WINDOW_UPDATE`-ийг кадр бүрээр нэмэгдүүлэхгүй.

Протоколыг сонгохдоо:

- Цэвэр текст нэмэлд `H2PriorKnowledge`: `TcpStream`-ийг шууд хуваах, HTTP/2 өмнө мэдлэгийг илгээх.
- Цэвэр текст бусад бодлогоор: HTTP/1.1 ашиглах.
- TLS: гарын үсэг солилцоог дуусгасны дараа ALPN-ийг уншина; `h2`-ыг тохиролцсон бол TLS урсгалыг хувааж HTTP/2 руу оруулна, `H2PriorKnowledge`-оор `h2` тохиролцоогүй бол шууд протоколын алдаа буцаана, бусад бодлого нь HTTP/1.1-д буцаана.

URL-ийн хост нь IPv4 эсвэл IPv6 бичвэр байхад DNS хайлтыг эхлүүлэхгүйгээр шууд холбоно; бусад хостууд RFC 8305-ийн Happy Eyeballs v2-ээр эмхэлэнэ: AAAA ба A-г параллель хайж, эрэлтээр үеийн дарааллаар шугамлуулна, 250 миллисекунд тутамд дараах холболтыг эхлүүлнэ, эхний амжилтат нь хожин үлдсэн оролдлогуудыг цуцална. Нэг эрэлтийн хайлт алдаа эсвэл хоосон үр дүнтэй бол нөгөө эрэлтийг хохироогүй болно.

Чирэлт үндсээр хамгийн их 5 шилжилт, 301, 302, 303, 307, 308-ийг дэмжинэ. 303 ба 301/302-ийн ил өөрчлөлтгүй бус хүсэлтүүд `GET`-р хөрвүүлж хүсэлтийн биелд орхино, нэгэн зэрэг тухан хүсэлтийн биелд тодорхойлсон талбаруудыг хасна; 307/308 арга болон дахин тоглуулах боломжтой хүсэлтийн биел хадгална, дахин тоглуулах боломжгүй үед хариуг өгөгдсөн хэвээр буцна. Харьцаат `Location` RFC 3986-ээр нэгтгэнэ, зөвхөн `#fragment` зүйл тэгшлэгүүд одоогийн зам болон асуултын олонлгийг хадгална, эрэлтийн хэлбэрийн шилжилтүүд `authorization`, `cookie`, `proxy-authorization` ба хуучин `host` талбаруудыг хасна. Шилжилтийн хязгаарт хүрвэл `ReqError::TooManyRedirect` буцна; `with_max_redirect`-ийг 0-д тохируулбал дагахгүй, шууд `3xx` хариуг буцаана.

## Файлын бүтэц

- `src/client/`: клиент, баригч, хүсэлт ба хариу, анхдагч клиент болон протоколын хуваарилалт. Үүргийн дагуу `mod.rs` (клиентийн гол хэсэг ба протоколын хуваарилалт), `builder.rs` (клиентийн бодлого ба TLS тохиргоо), `h2_pool.rs` (мультиплекс холбоосын хүснэгт ба идэвхгүй холбоосын цэвэрлэгээ), `request.rs` (хүсэлтийн загвар ба баригч), `response.rs` (хариу толгой ба урсгал хэлбэрийн хариу бие), `conn.rs` (дамжуулалт ба холбоосын түрээс), `redirect.rs` (чиглүүлэлтийг дахин явуулах), `default.rs` (удирдамжийн орон тооны анхдагч клиент) гэж хуваасан.
- `src/mid.rs`: `AsyncFn` дундаж хэсэг, `Next`, `pipe`, `Middleware` болон дахин оролдлого, хугацаа дуусалт, толгойн талбар оруулалт.
- `src/auth.rs`: URL задлал болон 24-байтын дотоод эрх.
- `src/pool/`: домен болон нийт тоогоор хянагддаг идэвхгүй холбоосын бааз, буцаан авах зангилаа; `mod.rs` (бодлого), `inner.rs` (домены хүснэгт ба LRU хайрцаг), `lease.rs` (баазын гар баримт ба түрээс), `reclaim.rs` (буцаан авах зангилаа) гэж хуваасан.
- `src/h1/`: HTTP/1.1 толгойн үзэгдэл, хэсэгчилсэн уншилт ба хүсэлтийн кодчлол; `scan.rs`, `head.rs`, `conn.rs`, `encode.rs` гэж хуваасан. Нийтлэг граммар болон унших цонхыг `hio_http1`-ээс авдаг бөгөөд `scan.rs`-д зөвхөн HTTP/1.1-д тусгайлан зориулсан нимгэн бүрхүүл үлдээсэн.
- `src/h2/`: HTTP/2 клиентийн мультиплекс, хоёр талт урсгалын хяналт, урсгалын төлөвийн автомат ба холбоосын оролтын цэг; `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs` гэж хуваасан. Фреймийн кодчлол, декодлол болон тогтмолуудыг `hio_h2::frame`-ээс авдаг.
- `src/error.rs`: нэгдмэл `ReqError`, хамаарлын алдууд тодорхойгүй илгээгдэнэ.
- `tests/client.rs`: HTTP/1.1, HTTP/2, файл илгээлт, чирэлт, JSON, дундаж хэсэг, үндсэн клиент болон TLS төгс хугацааны хугацааны тохиолдлууд.
- `tests/read_timeout.rs`: уншилтын идэвхгүй хугацаа дуусгах, удаан урсгалыг хаах, том биетийг таслах, чиглүүлэлтийн өв залгамжлал болон HTTP/2 мультиплексийн үхсэн холбоосыг хөөн зайлуулах тестийн тохиолдлууд.
- `tests/h1.rs`: HTTP/1.1 мессежийг скан хийх болон толгойг задлах тестийн тохиолдлууд.
- `tests/h2.rs`: HPACK кодлалт/декодлалт, фреймийн төлөвийн машин, урсгалын удирдлага, цуцалалт болон сэлмэрлэлтийн regression тохиолдлууд.
- `tests/pool.rs`: холбоосын баазын түрээс, домены дээд хязгаар болон буцаан авах тестийн тохиолдлууд.
- `tests/miri_mem.rs`: цуцалалт, хагас пакет дахин оролдох, зуун урсгал цуцалалт, цуглуулагч тэрт буцах болон мянгын холболтын нягтралтын шалгалт.

## Шалгалт

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs`-ийн загварчлалтын хэсэг Miri-ийн Tree Borrows болон хатуу гарал үүслийн шалгалт дор ажиллана; бодит эргэлт хэсэг Linux болон macOS дээр мянгын keep-alive холболт байгуулж, `ktls_cnt`, `user_tls_size`, `rss_delta_kb` ба `kb_per_conn`-ийг хэвлэх, талбайн тоо эхний цэгтээ буцаж шалгах. Linux дээр `ktls` идэвхжүүлсэн бөгөөд дотоод `tls` модулийг ачаалсан үед `ktls_cnt` 1000 байх ёстой, `user_tls_size` 0 байх ёстой; эсвэл хэрэглэгчийн орны TLS-д буцаж, холболт бүр 2 KB-ээс бага эзлэнэ.

## Гүйцэтгэлийн үнэлгээний дэлгэрэнгүй

${ ./bench/detail.md }
