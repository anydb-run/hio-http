# hio_req

HTTP client แบบ thread-local ของ hio

รวม URL, connection pool, HTTP/1.1 message, HTTP/2 multiplexing, HPACK, DNS, TLS และ JSON ไว้ในเลเยอร์เดียวกัน แต่แต่ละส่วนแยกจากกัน: แต่ละ connection เกี่ยวข้องกับ core เดียวเท่านั้น state จัดการด้วย `Rc`, `RefCell`, `Cell` hot path ไม่มี lock และ atomic operation.

เลเยอร์บนเขียน `get`, `post` และ `.await` ได้เหมือน client ทั่วไป ส่วนล่างยังคง reuse connection pool แบบ single-core และ multiplexed connection; middleware ใช้ `AsyncFn` ของ Rust 2024 ประกอบกัน ทั้ง chain monomorphize ตอน compile ไม่เกิด `Box<dyn ...>`.

## การประเมินประสิทธิภาพ

${ ./bench.md }

## จุดเด่นหลัก

- Single-core lock-free: connection pool, flow table, flow window ทั้งหมด model ตาม thread ownership ไม่ share ข้าม core.
- Connection reuse: idle connection ของ HTTP/1.1 ถูก recycle ตาม site หลัง response `keep-alive` หมดแล้วจะกลับเข้า pool อัตโนมัติ; HTTP/2 connection อยู่นานตาม site และ reuse.
- Protocol auto-negotiation: TLS ให้ `h2` และ `http/1.1` ตาม `AlpnPolicy` หลัง handshake เลือก multiplexing หรือ message connection ตาม `alpn_protocol`; plaintext ใช้ HTTP/2 prior knowledge ได้โดยตรง.
- Zero-copy upload: `.body_file(file, offset, len)` ใช้ `send_file` บน connection แบบ plaintext หรือ kernel offload; บน user-space TLS จะ fallback เป็น encrypted read/write อัตโนมัติ ไม่ bypass record protection เลย.
- Zero-copy receive: `chunk_managed` ของ HTTP/2 คืน pooled frame chunk โดยตรง; HTTP/1.1 copy จาก connection read window ครั้งเดียวแล้วคืน window ทันที.
- Monomorphized middleware: `AsyncFn`, `Next`, `pipe` และ `Middleware` ประกอบเป็น zero-boxing pipeline, retry, timeout และ auth header ถูก inline ตอน compile ทั้งหมด.
- Strict message protection: ความเสี่ยง request smuggling เช่น `Content-Length` ขัดแย้ง, `Transfer-Encoding` อยู่ร่วมกับ `Content-Length`, obs-fold จะถูก reject ทั้งหมด.
- JSON optional: ดึงเข้า `sonic-rs` เฉพาะเมื่อเปิด feature `json` build ค่าเริ่มต้นไม่มี JSON dependency.
- การเจรจาเนื้อหาแบบเริ่มต้นและการคลายการบีบอัดแบบสตรีม: เมื่อผู้เรียกไม่ได้ระบุ `accept-encoding` อย่างชัดเจนและไม่ได้ใช้ `Range`/`HEAD` ระบบจะส่ง `zstd, br, gzip` โดยอัตโนมัติ และถอดรหัสเนื้อหาการตอบกลับแบบเพิ่มทีละส่วนใน `chunk_managed`, `into_buf` และ `json` ส่วน `auto_decompress(false)` จะเก็บไบต์ที่บีบอัดต้นฉบับไว้ หากคลายการบีบอัดล้มเหลว ระบบจะทำเครื่องหมายการเชื่อมต่อว่าเสียหายและไม่ส่งกลับเข้าพูล ฟีเจอร์ `compress` เปิดใช้งานเป็นค่าเริ่มต้น

## การใช้งานและอินเทอร์เฟส

ตัวอย่างด้านล่างตรงกับ `examples/req_basic.rs`, เปิด keep-alive server บน deterministic mock backend แล้วสาธิต retry middleware, auth header middleware, thread-local `get`/`post` และ `into_buf` เป็นลำดับ.

```rust
//! HTTP/1.1 demo ที่ทำงานบน deterministic mock backend.
//!
//! โปรแกรมเปิด keep-alive server ในโปรเซสก่อน แล้วตัด response แรกให้ขาดจงใจเพื่อให้ retry middleware มีงานทำ,
//! จากนั้นส่ง request ผ่าน typed client และ convenience function แบบ thread-local ตามลำดับ.
//! ไม่แตะ real socket เลย จึงรันเสร็จได้ทันทีบนทุก platform.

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

/// จำนวนไบต์สูงสุดที่ demo server อ่านครั้งเดียว.
const READ_CHUNK: usize = 4096;

/// response body ที่ server คืนเมื่อ connection ปกติแล้ว.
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

    // Request แรกเจอ response ที่ถูกตัด, retry middleware เปิด connection ใหม่แล้วสำเร็จ.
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

    // Header middleware ฉีด field หนึ่งเข้า request ธรรมดา.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Convenience path ใช้ default client แบบ thread-local.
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

    // Middleware constructor เป็นแค่ค่าธรรมดา; แถwnี้สาธิตว่าไม่จำเป็นต้องถือ client ก็สร้าง header helper value ได้.
    let _mid = header_mid("x-example", "value");
  });
}

/// อ่านไบต์เพิ่มเติมเขียนลง `buf`, คืน `false` เมื่อ input หมด.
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

/// อ่าน request header หนึ่งแล้วคืนความยาว.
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

/// รับ keep-alive request; response แรกถูกตัดจงใจ.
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

## Feature Gate

ค่าเริ่มต้นไม่เปิด optional dependency ใดเลย.

- `json`: เปิด `sonic-rs` encode/decode, เพิ่ม `.json_body()`, `Response::json()` และ `DefaultResponse::json()`.
- `tls`: เปิดใช้งาน `hio_tls`, `rustls` และ `webpki-roots` รองรับ HTTPS, รูตเซอร์ต Mozilla ในตัว, การเจรจา ALPN, `ClientBuilder::with_tls_cfg` และ `with_root_cert`

kTLS ไม่มีฟีเจอร์ `hio_req` แยกต่างหาก: กำหนดโดย `hio_tls/ktls` ใน dependency graph `Client::ktls_conn_cnt()` และ `user_tls_size()` รายงานสถานะ offload ของ connection ที่ idle

เปิดตามต้องการใน dependencies ของ `Cargo.toml`, เช่นเปิด JSON กับ TLS พร้อมกัน: `features = ["json", "tls"]`.

## Client

`ClientBuilder::new(driver)` รับ driver หนึ่ง แล้ว build ได้เป็น `Client` ที่ clone ได้; clone เพิ่ม ref count แค่ครั้งเดียว, ทุก handle share connection pool, parser และ TLS config ร่วมกัน.

นาฬิกาใน `Client<D, C = SystemClock>` และ `ClientBuilder<D, C = SystemClock>` เป็น generic parameter ใช้ระบบนาฬิกา (SystemClock) เป็นค่าเริ่มต้น

การตั้งค่าที่ใช้บ่อย:

- `with_timeout(Duration)`: timeout ค่าเริ่มต้นของ request ทั้งชุด, `.timeout()` overwrite ต่อ request ได้.
- `with_read_timeout(Duration)`: ระยะเวลา idle timeout ต่อการอ่านครั้งเดียว ค่าเริ่มต้น `None`; ครอบคลุม TLS handshake, การรับ response header และ response body แบบ chunked, reset อัตโนมัติเมื่อรับข้อมูลทุกครั้ง, HTTP/2 dead connection แบบ silent จะถูกปิดและขับอัตโนมัติ, `.read_timeout()` override ต่อการ request ได้
- `with_pool_cfg(PoolCfg)`: upper limit ของ idle connection ต่อ site และรวมทั้งหมด, idle lifetime.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` หรือ `H2PriorKnowledge`.
- `with_max_redirect(u32)`: ค่าเริ่มต้น 5; ตั้งเป็น 0 จะไม่ follow redirect.
- `with_resolver(Resolver)`: แทนที่ DNS resolver ค่าเริ่มต้น (ค่าเริ่มต้นโหลด configuration DNS ของระบบผ่าน `load_system_cfg`)
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: แทนที่นาฬิกาที่ใช้สำหรับ timestamp การ idle และเปลี่ยนพารามิตรนาฬิกาของ builder เป็น `C2`; ใน test แบบ deterministic ส่ง mock driver เข้าไป
- `with_tls_cfg(ClientConfig)`: ใช้ rustls configuration ครบถ้วนที่ caller สร้างขึ้น (แทนที่รูตเซอร์ตในตัว); ตอน build จะยังคง override `alpn_protocols` และเปิด key extraction
- `with_root_cert(der)`: เพิ่ม trust anchor แบบ DER ขึ้นบนรูตเซอร์ต Mozilla ในตัว (`webpki-roots`)

เปิดใช้งานรูตเซอร์ต Mozilla ในตัว (`webpki-roots`) เป็นค่าเริ่มต้น ขอข้อมูลจาก HTTPS site ทั่วไปได้โดยไม่ต้องตั้งค่าเพิ่ม; หากต้องการ self-signed หรือ Private CA สามารถเรียก `.with_root_cert(der)` เพื่อเพิ่ม trust anchor หรือใช้ `.with_tls_cfg(cfg)` กำหนดเองทั้งหมด

```rust
// ใช้รูตเซอร์ตในตัวขอ HTTPS บน public internet โดยตรง; Private CA สามารถเรียก .with_root_cert(der) เพิ่ม trust anchor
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

`Client` ให้ `get`, `post`, `put`, `delete`, `head`, `patch`, `options` และ `request(method, url)` วิธีทั้งหมดของ `RequestBuilder<'a, D, C>` เป็นแบบ chainable URL และ field ใช้ `Cow` borrow input จาก caller:

- `header(name, value)`: เพิ่ม field ชื่อจะถูกแปลงเป็น lower case; ชื่อและค่า borrow แบบ `&str` ได้ เมื่อ field ไม่เกิน 8 รายการเก็บแบบ inline
- `body_buf(impl IoBuf)`: copy visible prefix เป็น in-memory body.
- `body_local(LocalBuf)`: ส่งมอบ in-memory body โดยตรง ไม่ copy อีก.
- `body_file(file, offset, len)`: ใช้ช่วงของ file เป็น request body.
- `timeout(Duration)`: overwrite timeout ของ request รอบนี้.
- `read_timeout(Duration)`: Override ระยะเวลา idle timeout สำหรับ request ในครั้งนี้
- `json_body(&T)`: serialize เป็น JSON body และตั้ง content type.
- `send()`: ส่งผ่าน default pipeline.
- `send_with(mid)`: ห่อ middleware อีกชั้นนอก `Client::execute`.
- `into_request()`: แค่ parse URL แล้วคืน `Request`, สะดวกต่อการ compose service ของตัวเอง.

`Response` เปิดให้ใช้:

- `status()`: `StatusCode` อ่าน `as_u16()` และ `reason()` ได้ ใช้ `is_success()` / `is_bodyless()` จำแนกประเภท
- `header(name)`: ค้นหา field แรกตามชื่อ, ไม่ case-sensitive.
- `header_li()`: คืนค่า iterator แบบ zero-allocation ที่วนซ้ำ field ทั้งหมดตามลำดับ wire order
- `chunk_managed()`: คืน `LocalBuf` chunk ถัดไป, คืน `None` เมื่อหมด.
- `into_buf()`: รวม response body ที่เหลือลง `LocalBuf` เดียว response ของ default client ถือ response body ครบถ้วนแล้ว `into_buf()` ของมันคืนค่า buffer แบบ sync โดยไม่ห่อ `Result`
- `json::<T>()`: decode response body ที่เหลือเป็น JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: อ่านหรือปรับ idle timeout สำหรับการรับ response body ถัดไปแบบไดนามิก

ประเภทของ request body, method และ status code คือ `Body`, `Method`, `StatusCode` และ `HeaderPair`; `Method` และ `StatusCode` มาจาก `hio_http_base::vocab` ใช้ร่วมกันกับฝั่ง server Method ขยายใช้ `custom_method(name)` ตรวจสอบตาม token syntax ของ RFC 9110 คืนค่า method variant และ token ต้นฉบับ; `method(name)` ของ builder เปลี่ยน method ตรงๆ

## Middleware

Middleware ฐานอยู่บน `AsyncFn`: service คือ `AsyncFn(Request) -> Result<Response>` ใดก็ได้, middleware คือ `AsyncFn(Request, Next<&S>) -> Result<Response>`; `pipe` รวมทั้งสอง, `Middleware` ห่อผลลัพธ์ที่ได้ต่อ ทั้ง chain ไม่มี dynamic dispatch.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

middleware ที่ต้องเก็บ config ใช้ `Mid`: method `run` ของมันรับ internal service เป็น generic parameter ดังนั้น helper function ไม่ต้องระบุ service type เฉพาะ ยังคง monomorphized เต็มที่.

- `retry_mid(RetryCfg)`: รีไทร์เฉพาะ method แบบ idempotent เท่านั้น ค่าเริ่มต้นรีไทร์ 2 ครั้ง `RetryCfg` รองรับ `with_max_retry`, `with_delay` และ `with_backoff` เงื่อนไขในตัวครอบคลุม `UnexpectedEof`, connection reset, broken pipe และ timeout; request ที่ response body replay ไม่ได้ (เช่น ไฟล์ที่เปิดอยู่) จะไม่รีไทร์
- `timeout_mid(Duration)`: timeout ต่อการลองครั้งเดียว, ถ้าเกินคืน `ReqError::Timeout`.
- `header_mid(name, value)`: ฉีดเมื่อขาด field นี้.
- `bearer_auth_mid(token)`: ฉีด `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` ต่อ raw `AsyncFn` middleware, `Middleware::with_mid` ต่อ `Mid` constructor, ทั้งสอง chain แบบสลับกันได.

## Default client แบบ thread-local

`install_default_client(client)` ติดตั้ง client เฉพาะเข้า thread ปัจจุบัน, `clear_default_client()` ล้าง; จากนั้นเรียก free function ได้โดยตรงโดยไม่ต้องถือ client:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Free function ได้แก่ `get`, `post`, `put`, `delete`, `head`, `patch`, `options` และ `request(method, url)` คืนค่า `DefaultRequestBuilder` ส่งแล้วได้ `DefaultResponse`; default slot เก็บด้วย `thread_local! { LazyCell<RefCell<Option<...>>> }` ไม่ allocate จนกว่าจะใช้งาน

convenience path นี้ต้อง erase driver type เฉพาะ จึงต้อง box local future ทุกครั้งที่เรียก; `Client` แบบ typed กับ middleware pipeline ทั้งหมดยังคง zero-boxing; ถ้ายังไม่ได้ install client ส่งแล้วคืน `ReqError::NoDefaultClient`.

## Connection reuse และ protocol negotiation

HTTP/1.1 connection ถูกจัดเก็บใน `ConnPool` ตาม site; เมื่อ response body หมดแล้วและ `keep-alive` ยัง valid อยู่ lease จะใช้ `mark_reusable` คืนเข้า pool; หาก request header มี `Connection: close` แม้ response จะประกาศ persistent connection ก็จะไม่คืนเข้า pool, connection ที่ถูกตัดทิ้ง, protocol error หรือ timeout จะถูกปิดโดยตรง; 1 Hz reclamation hook บน executor จะล้าง idle connection ที่หมดอายุ, `Client::idle_conn_cnt()`, `idle_site_cnt()` ใช้สังเกตสถานะของ pool ได้; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` และ `driver` เป็นช่องทางสังเกตการณ์อื่น

การเชื่อมต่อ HTTP/2 จะถูกจัดเก็บตามต้นทางไว้ในแมปประจำแต่ละคอร์ โดยคำขอหลายรายการบนการเชื่อมต่อเดียวกันจะถือครอง `H2Stream` แยกกันอย่างเป็นอิสระ เมื่อการเชื่อมต่อได้รับ `GOAWAY` เกิดความล้มเหลวในการส่งข้อมูล หรือถูกปิด การค้นหาครั้งถัดไปจะนำการเชื่อมต่อนั้นออกและสร้างใหม่ตามความจำเป็น แมปมีขีดจำกัดจำนวนต้นทาง เมื่อเกินขีดจำกัดจะคัดการเชื่อมต่อที่ใช้งานไม่ได้ออกก่อน จำนวนสตรีมพร้อมกันจะนับตามสตรีมที่อยู่ในบัญชีตาม RFC 9113 §5.1.2 โดยสตรีมที่ฝั่ง local ส่ง `END_STREAM` ไปแล้วยังคงนับเป็น half-closed และใช้โควตาของฝั่งตรงข้ามจนกว่าทิศทางการตอบกลับจะสิ้นสุดด้วย การตอบกลับระหว่างกาล `1xx` จะถูกทิ้งและไม่นับรวมในขีดจำกัดสตรีมพร้อมกัน ส่วน `1xx` ที่มี `END_STREAM` และกรณีที่มี `1xx` เกิน 8 รายการจะถูกรีเซ็ตในฐานะข้อผิดพลาดของสตรีม `te` จะถูกส่งต่อเฉพาะเมื่อมีค่าเป็น `trailers` เท่านั้น ส่วนฟิลด์อื่นที่เกี่ยวข้องกับการเชื่อมต่อจะไม่ถูกส่งออกไป `DATA` ที่มาถึงช้าบนสตรีมที่ปิดแล้วยังคงนับรวมในหน้าต่างการเชื่อมต่อ โดยโควตาจะถูกคืนเป็นชุดเมื่อถึงครึ่งหน้าต่างเช่นเดียวกับเส้นทางการรับข้อมูลปกติ จึงไม่ทำให้ `WINDOW_UPDATE` เพิ่มขึ้นทีละเฟรม

ตอนเลือก protocol:

- plaintext กับ `H2PriorKnowledge`: สปลิต `TcpStream` โดยตรง ส่ง HTTP/2 prior knowledge.
- plaintext กับ policy อื่น: ใช้ HTTP/1.1.
- TLS: หลังจากจับมือแล้วจะอ่าน ALPN หากเจรจาได้ `h2` จะแยกสตรีม TLS ออกเพื่อเข้าสู่ HTTP/2 หาก `H2PriorKnowledge` เจรจา `h2` ไม่สำเร็จจะคืนข้อผิดพลาดของโปรโตคอลทันที ส่วนนโยบายอื่นจะย้อนกลับไปใช้ HTTP/1.1

ถ้า host ใน URL เป็น IPv4 หรือ IPv6 literal จะ connect โดยตรง ไม่ query DNS; host อื่นใช้ Happy Eyeballs v2 ตาม RFC 8305: query AAAA กับ A พร้อมกัน, sort แบบ interleave ตาม family, ทุก 250 ms เปิด connection ถัดไป, อันแรกสำเร็จชนะแล้ว cancel ที่เหลือ; ถ้า query family หนึ่ง fail หรือว่างจะไม่บล็อกอีก family.

Redirect ค่าเริ่มต้นสูงสุด 5 hops, รองรับ 301, 302, 303, 307, 308. 303 และ 301/302 ที่ request ไม่ idempotent จะเปลี่ยนเป็น `GET` แล้วทิ้ง request body พร้อมลบ field ที่อธิบาย body นั้น; 307/308 เก็บ method กับ replayable request body ไว้, ถ้า replay ไม่ได้จะคืน response แบบเดิม. Relative `Location` merge ตาม RFC 3986, fragment-only reference เช่น `#fragment` เก็บ path กับ query string ปัจจุบันไว้, cross-origin redirect จะลบ `authorization`, `cookie`, `proxy-authorization` และ `host` เก่า. Hops หมดจะคืน `ReqError::TooManyRedirect`; ตั้ง `with_max_redirect` เป็น 0 จะไม่ follow, คืน `3xx` response ตรงๆ.

## โครงสร้างไฟล์

- `src/client/`: ไคลเอนต์ ตัวสร้าง รีเควสต์และคำตอบ ไคลเอนต์เริ่มต้นและการจัดสรรโปรโตคอล แบ่งตามหน้าที่เป็น `mod.rs`（แกนไคลเอนต์และการจัดสรรโปรโตคอล） `builder.rs`（นโยบายไคลเอนต์และการกำหนดค่า TLS） `h2_pool.rs`（ตารางการเชื่อมต่อแบบมัลติเพล็กซ์และการล้างการเชื่อมต่อที่ว่าง） `request.rs`（โมเดลรีเควสต์และตัวสร้าง） `response.rs`（ส่วนหัวคำตอบและเนื้อหาแบบสตรีม） `conn.rs`（การส่งข้อมูลและลีสการเชื่อมต่อ） `redirect.rs`（การส่งรีเควสต์ซ้ำเมื่อเปลี่ยนเส้นทาง） `default.rs`（ไคลเอนต์เริ่มต้นแบบ thread-local）
- `src/mid.rs`: `AsyncFn` middleware, `Next`, `pipe`, `Middleware` กับ retry, timeout, header injection.
- `src/auth.rs`: URL parsing กับ inline authority 24 bytes.
- `src/pool/`: ชุดการเชื่อมต่อที่ว่างซึ่งควบคุมตามไซต์และปริมาณรวม พร้อมฮุคนำกลับมาใช้ใหม่ แบ่งเป็น `mod.rs`（นโยบาย） `inner.rs`（ตารางไซต์และ LRU heap） `lease.rs`（แฮนเดิลของพูลและลีส） `reclaim.rs`（ฮุคนำกลับมาใช้ใหม่）
- `src/h1/`: มุมมองส่วนหัว HTTP/1.1 การอ่านแบบแบ่งส่วน และการเข้ารหัสรีเควสต์ แบ่งเป็น `scan.rs` `head.rs` `conn.rs` `encode.rs` ไวยากรณ์ทั่วไปและหน้าต่างการอ่านมาจาก `hio_http1` โดย `scan.rs` คงไว้เพียงการห่อหุ้มบางๆ ที่ปรับให้เหมาะกับ HTTP/1.1 โดยเฉพาะ
- `src/h2/`: การมัลติเพล็กซ์ไคลเอนต์ HTTP/2 การควบคุมปริมาณการส่งข้อมูลแบบสองทิศทาง สถานะของสตรีม และจุดเข้าใช้งานการเชื่อมต่อ แบ่งเป็น `head.rs` `state.rs` `proto.rs` `pump.rs` `conn.rs` `stream.rs` การเข้ารหัสและถอดรหัสเฟรมพร้อมค่าคงที่มาจาก `hio_h2::frame`
- `src/error.rs`: `ReqError` แบบ unified, dependency error ถูก forward อย่างโปร่งใส.
- `tests/client.rs`: end-to-end test cases สำหรับ HTTP/1.1, HTTP/2, file upload, redirect, JSON, middleware, default client กับ TLS.
- `tests/read_timeout.rs`: กรณีทดสอบสำหรับการหมดเวลาเมื่อไม่มีการอ่าน การรีเซ็ตสตรีมที่ทำงานช้า การตัดเนื้อหาขนาดใหญ่ การสืบทอดการเปลี่ยนเส้นทาง และการกำจัดการเชื่อมต่อซอมบี้จากการมัลติเพล็กซ์ของ HTTP/2
- `tests/h1.rs`: กรณีทดสอบสำหรับการสแกนข้อความและการแยกส่วนหัว HTTP/1.1
- `tests/h2.rs`: regression test cases สำหรับ HPACK encode/decode, frame state machine, flow control, cancellation กับ wakeup.
- `tests/pool.rs`: กรณีทดสอบสำหรับการลีสของชุดการเชื่อมต่อ ขีดจำกัดจำนวนไซต์ และการนำกลับมาใช้ใหม่
- `tests/miri_mem.rs`: cancellation, half-packet retry, 100-stream cancel, reaper-to-zero กับ density audit ของ 1,000 connections.

## การทดสอบ

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

ส่วน mock ของ `tests/miri_mem.rs` รันภายใต้ Tree Borrows กับ strict provenance check ของ Miri; ส่วน real loopback สร้าง keep-alive connection หนึ่งพันบน Linux กับ macOS, พิมพ์ `ktls_cnt`, `user_tls_size`, `rss_delta_kb` และ `kb_per_conn` แล้ว verify ว่าจำนวน descriptor กลับสู่จุดเริ่มต้น; บน Linux ที่เปิด `ktls` และ kernel load `tls` module แล้ว `ktls_cnt` ควรเป็น 1000, `user_tls_size` ควรเป็น 0; ไม่อย่างนั้นจะ fallback เป็น user-space TLS, ใช้ต่อ connection น้อยกว่า 2 KB.

## รายละเอียดการประเมินประสิทธิภาพ

${ ./bench/detail.md }
