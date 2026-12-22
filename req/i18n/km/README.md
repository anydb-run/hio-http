# hio_req

ក្លាអង់ HTTP ប្រចាំស្ម័រ របស់ hio។

វាដាក់ URL, pool ការភ្ជាប់, ប៉ារ៉ាម៉ែត HTTP/1.1, multiplexing HTTP/2, HPACK, DNS, TLS និង JSON ក្នុងជាន់តែមួយ ប៉ុន្តែផ្នែក foreach ឯករាជ្យពីគ្នា៖ ការភ្ជាប់ foreach ស្ថិតនៅ core តែមួយ ស្ថានភាពត្រូវបានគ្រប់គ្រងដោយ `Rc`, `RefCell`, `Cell` ផ្លូវក្តៅ (hot path) មិនមាន lock និងសកម្មភាព atomic ទេ។

ជាន់លើអាចសរសេរ `get`, `post` និង `.await` ដូចក្តីតាងទូទៅ ជាន់ក្រោមនៅបន្តប្រើឡើងវិញ pool ការភ្ជាប់ single-core និងការភ្ជាប់ multiplexed  middleware ប្រើ `AsyncFn` របស់ Rust 2024 ដើម្បីរួមបញ្ចូល ខ្សែសង្វាក់ទាំងមូលត្រូវបាន monomorphize នៅពេល compile មិនបង្កើត `Box<dyn ...>` ទេ។

## ការវាយតម្លៃប្រសិទ្ធភាព

${ ./bench.md }

## លក្ខណៈសំខាន់

- Single-core គ្មាន lock៖ pool ការភ្ជាប់, តារាង stream, ចង្កុម (window) ពហុត្រូវបាន model តាម ownership ខ្សែរ មិន share ឆ្លង core ទេ។
- ការប្រើឡើងវិញការភ្ជាប់៖ ការភ្ជាប់ទទេ HTTP/1.1 ត្រូវបាន reclaim តាម site `keep-alive` នៅពេល response ត្រូវបាន drain រាល់ពេលឈប់ដោយស្វ័យប្រវត្តិ ការភ្ជាប់ HTTP/2 ត្រូវបានរក្សាទុកតាម site ហើយប្រើឡើងវិញ។
- ការឆ្លើយតប protocol ដោយស្វ័យប្រវត្តិ៖ TLS តាម `AlpnPolicy` ផ្តល់ `h2` និង `http/1.1` បន្ទាប់ពី handshake តាម `alpn_protocol` ជ្រើសរើស multiplexing ឬការភ្ជាប់ប៉ារ៉ាម៉ែត អត្ថបទ (plaintext) អាចប្រើ HTTP/2 prior knowledge ដោយផ្ទាល់។
- ការបង្កើត (upload) គ្មាន copy៖ `.body_file(file, offset, len)` ដើរតាម `send_file` នៅការភ្ជាប់ plaintext ឬ kernel offload នៅ user-space TLS ដ៏ស្វ័យប្រវត្តិ fallback ទៅការអាន/សរសេរ encrypted មិនឆ្លងកាត់ការការពារ record ទេ។
- ការទទួលគ្មាន copy៖ `chunk_managed` របស់ HTTP/2 ត្រឡប់ frame chunk ដែល pooled ដោយផ្ទាល់ ក្នុង HTTP/1.1 ពីការអាន read window នៃការភ្ជាប់ copy មួយក្តីរួច return window ភ្លាម។
- Middleware monomorphized៖ `AsyncFn`, `Next`, `pipe` និង `Middleware` បង្កើត pipeline គ្មាន boxing ការ retry, timeout និង header អត្តសញ្ញាណ ទាំងអស់ត្រូវបាន inline នៅពេល compile។
- ការការពារប៉ារ៉ាម៉ែតតឹងរឹង៖ ភាព conflict រវាង `Content-Length`, `Transfer-Encoding` និង `Content-Length` ក្នុងពេលតែមួយ ហានិភ័យ request smuggling ដូចជា obs-fold ទាំងអស់ត្រូវបានបដិសេធ។
- JSON ជម្រើស៖ ត្រឹមតែនៅពេល enable feature `json` ទើប import `sonic-rs` build លើកម្រិតមិនមាន JSON ជា dependency។
- ការសន្ទនាមាតិកាស្តង់ដារ និងការដោះរហស្សន៍បង្ហាប់បែបហូរ៖ នៅពេលភាគីហៅមិនបានបញ្ជាក់ `accept-encoding` យ៉ាងច្បាស់ និងមិនបានប្រើ `Range`/`HEAD` នឹងផ្ញើ `zstd, br, gzip` ដោយស្វ័យប្រវត្តិ។ ខ្លឹមសារឆ្លើយតបត្រូវបានដោះរហស្សន៍ជាបន្តបន្ទាប់នៅក្នុង `chunk_managed`、`into_buf` និង `json`។ `auto_decompress(false)` រក្សាទុកអូកតេបង្ហាប់ដើម ហើយប្រសិនបើការដោះរហស្សន៍បង្ហាប់បរាជ័យ នឹងធ្វើឱ្យតភ្ជាប់ខូច ដោយមិនបញ្ជូនវាត្រឡប់ទៅក្នុងហ្វូតទេ។ លក្ខណៈ `compress` ត្រូវបានបើកដោយស្តង់ដារ។

## ការប្រើប្រាស់ និងអ៊ីនធឺហ្វេស

ឧទាហរណ៍ខាងក្រោមត្រូវគ្នានឹង `examples/req_basic.rs` បើកម្តត្រា keep-alive នៅ deterministic mock backend រួចបង្ហាញ middleware retry, middleware header អត្តសញ្ញាណ, thread-local `get`/`post` និង `into_buf`។

```rust
//! ការបង្ហាញ HTTP/1.1 ដំណើរការលើ deterministic mock backend។
//!
//! កម្មវិធីសិនបើកម៉ាស៊ីនបម្រើ keep-alive ក្នុង process ប្រព្រួល (truncate) បង្អួច (response) ទីមួយដើម្បីឱ្យ middleware retry មានកិច្ចការធ្វើ,
//! បន្ទាប់មក send request តាមរយៈ client ដែលមាន type ជាមួយ thread-local convenience function។
//! ពេលកំពុងដំណើរការមិនប៉ះ socket ពិតម្តងទេ ដូច្នេះអាចរៀបចំបានភ្លាមនៅលើ platform ណាមួយ។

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

/// ចំនួន byte អតិបរមាដែលម្តត្រា demo អាននៅពេលតែមួយ។
const READ_CHUNK: usize = 4096;

/// កម្រុង (body) response ដែលម្តត្រាចូលរៀបរូបបញ្ជ្រាយបើការភ្ជាប់ធម្មតា។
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

    // Request ទីមួយជួប response ដែលត្រូវបាន truncate middleware retry បើកការភ្ជាប់ថ្មីមួយទៀតរួចជោគជ័យ។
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

    // Middleware header ផ្ទេរ (inject) field មួយទៅ request ធម្មតា។
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // ផ្លូវ convenience ប្រើ client thread-local លើកម្រិត (default)។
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

    // Constructor របស់ middleware គឺជា value ធម្មតា ខ្ញុំខាងក្រោមនេះតែបង្ហាញថាគ្មាន client ក៏អាច construct helper តម្លៃ header បាន។
    let _mid = header_mid("x-example", "value");
  });
}

/// បន្តអាន byte បន្ថើស (more) ទៅ `buf` នៅពេល input ចប់ ត្រឡប់ `false`។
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

/// អាន request header មួយនិងត្រឡប់ប្រវែង (length) របស់វា។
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

/// បម្រើស (serve) request keep-alive បង្អួច (response) ទីមួយត្រូវបាន truncate ដោយគោលបំណង។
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

## ការគ្រប់គ្រងលក្ខណៈពិសេស

លើកម្រិតមិន enable dependency ជម្រើសណាមួយទេ។

- `json`៖ Enable `sonic-rs` ដើម្បី encode/decode បន្ថែម `.json_body()`, `Response::json()` និង `DefaultResponse::json()`។
- `tls`៖ បើក `hio_tls`、`rustls` និង `webpki-roots` ដោយបន្ថែម HTTPS、វិញ្ញាបនបត្រឫស Mozilla ក្នុងខ្លួន、ការចរចា ALPN、`ClientBuilder::with_tls_cfg` និង `with_root_cert`។

kTLS មិនមានលក្ខណៈពិសេស `hio_req` ដាច់ដោយឡែកទេ៖ វាត្រូវបានកំណត់ដោយ `hio_tls/ktls` នៅក្នុងគំនូរពឹងផ្អែក។ `Client::ktls_conn_cnt()` និង `user_tls_size()` រាយការណ៍ពីស្ថានភាពដោះស្រាយបន្ទុករបស់តំណដែលមិនប្រើ។

បើកតាមតម្រូវការក្នុង dependency របស់ `Cargo.toml` ឧទាហរណ៍ enable JSON និង TLS ពេលតែមួយ៖ `features = ["json", "tls"]`។

## ក្តីតាង (Client)

`ClientBuilder::new(driver)` ទទួលឌ្រាយវើមួយ ហើយក្រោយពីបង្កើតរួច វាផ្តល់ `Client` ដែលអាចចម្លងបាន។ ការចម្លងបន្ថែមតែរាប់បានម្តងប៉ុណ្ណោះ ហើយដៃគ្រប់យ៉ាងចែករំលែកបញ្ចូលតំណ、កម្មវិធីដោះស្រាយ និងការកំណត់ TLS។

`Client<D, C = SystemClock>` និង `ClientBuilder<D, C = SystemClock>` មានប៉ារ៉ាម៉ែត្រជំនាន់សម្រាប់នាឡិកា ដោយស្តង់ដារប្រើនាឡិកាប្រព័ន្ធ។

ការកំណត់ (configuration) ដែលប្រើញឹកញាប់៖

- `with_timeout(Duration)`៖ ពេលកំណត់ (deadline) លើកម្រិតសម្រាប់ request ទាំងមូល `.timeout()` អាច override តាម request។
- `with_read_timeout(Duration)`៖ រយៈពេលអត់ធ្មត់សម្រាប់ការអានមួយដងដែលមិនមានសកម្មភាព ស្តង់ដារគឺ `None`；វាជំនួសការចាប់ដៃ TLS、ការទទួលក្បាលសារ និងខ្លឹមសារដែលបែងជាបំណែក ហើយត្រូវបានកំណត់ឡើងវិញស្វ័យប្រវត្តិរាល់ពេលទទួលទិន្នន័យ។ តំណស្ងៀមដែលខូចនៅក្នុង HTTP/2 នឹងត្រូវបិទ និងដកចេញដោយស្វ័យប្រវត្តិ ហើយ `.read_timeout()` អាចជំនួសតាមសំណើបាន។
- `with_pool_cfg(PoolCfg)`៖ ដែនខាងលើ (upper limit) ការភ្ជាប់ទទេសម្រាប់ site foreach និង global ពេលរស់ (survival time) នៃការភ្ជាប់ទទេ។
- `with_alpn(AlpnPolicy)`៖ `Http1Only`, `Auto` ឬ `H2PriorKnowledge`។
- `with_max_redirect(u32)`៖ លើកម្រិត 5 បើកំណត់ 0 មិន follow redirect ទេ។
- `with_resolver(Resolver)`៖ ជំនួសកម្មវិធីដោះស្រាយ DNS ស្តង់ដារ（ស្តង់ដារផ្ទុកការកំណត់ DNS របស់ប្រព័ន្ធធស្វ័យប្រវត្តិតាមរយៈ `load_system_cfg`）。
- `with_clock<C2: Clock + 'static>(Rc<C2>)`៖ ជំនួសនាឡិកាដែលប្រើសម្រាប់ត្រាពេលវេលាដែលមិនមានសកម្មភាព ហើយកែប្រែប៉ារ៉ាម៉ែត្រនាឡិការបស់កម្មវិធីបង្កើតទៅជា `C2`；ក្នុងការធ្វើតេស្តកំណត់ ត្រូវបញ្ជូនឌ្រាយវើក្លែងធ្វើ។
- `with_tls_cfg(ClientConfig)`៖ ប្រើការកំណត់ rustls ពេញលេញដែលភាគីហៅបានបង្កើត（ជំនួសវិញ្ញាបនបត្រឫសក្នុងខ្លួន）；ពេលបង្កើត `alpn_protocols` នឹងត្រូវជំនួសដដែល ហើយការដកស្រង់សោសម្ងាត់ចរាចរណ៍នឹងត្រូវបើក។
- `with_root_cert(der)`៖ បន្ថែមចំណុចផ្តើមទុកចិត្តទម្រង់ DER មួយទៅលើវិញ្ញាបនបត្រឫស Mozilla ក្នុងខ្លួន（`webpki-roots`）。

ស្តង់ដារបើកវិញ្ញាបនបត្រឫស Mozilla ក្នុងខ្លួន（`webpki-roots`）ដោយផ្ទាល់ ដូច្នេះការស្នើសុំទៅកាន់គេហទំព័រ HTTPS ទូទៅមិនត្រូវការការកំណត់បន្ថែមទេ។ ប្រសិនបើត្រូវការវិញ្ញាបនបត្រដែលហត្ថលេខាដោយខ្លួនឯង ឬ CA ឯកជន អាចហៅ `.with_root_cert(der)` ដើម្បីបន្ថែមចំណុចផ្តើមទុកចិត្ត ឬប្រើ `.with_tls_cfg(cfg)` ដើម្បីកំណត់ផ្ទាល់ទាំងស្រុង។

```rust
// ប្រើវិញ្ញាបនបត្រឫសក្នុងខ្លួនដោយផ្ទាល់ដើម្បីចូលទៅកាន់ HTTPS លើអ៊ីនធឺណិត；សម្រាប់ CA ឯកជន អាចហៅ .with_root_cert(der) បន្ថែមចំណុចផ្តើមទុកចិត្ត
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

`Client` ផ្តល់ `get`、`post`、`put`、`delete`、`head`、`patch`、`options` និង `request(method, url)`។ មេធូដរបស់ `RequestBuilder<'a, D, C>` សុទ្ធតែអាចតភ្ជាប់គ្នាបាន ហើយ URL និងវាលប្រើ `Cow` ដើម្បីខ្ចីពេលវេលាពីទិន្នន័យរបស់ភាគីហៅ៖

- `header(name, value)`៖ បន្ថែមវាលមួយ ដោយឈ្មោះត្រូវបានបម្លែងទៅអក្សរតូចទាំងអស់；ឈ្មោះ និងតម្លៃអាចខ្ចីពេលវេលាពី `&str` ហើយប្រសិនបើវាលមិនលើសពី 8 វាត្រូវបានរក្សាទុកនៅក្នុងប្រអប់។
- `body_buf(impl IoBuf)`៖ Copy បដិទេស្ញ័យ (visible prefix) ទៅ body ក្នុង memory។
- `body_local(LocalBuf)`៖ បញ្ជូន body memory ដោយផ្ទាល់ មិន copy ទៀត។
- `body_file(file, offset, len)`៖ ប្រើ range របស់ file ជា request body។
- `timeout(Duration)`៖ Override ពេលកំណត់សម្រាប់ request នេះ។
- `read_timeout(Duration)`៖ ជំនួសរយៈពេលអត់ធ្មត់សម្រាប់ការអានរបស់សំណើនេះ។
- `json_body(&T)`៖ Serialize ទៅ JSON body ហើយ set content type។
- `send()`៖ Send តាម pipeline លើកម្រិត។
- `send_with(mid)`៖ Wrap មួយជាន់ middleware ទៀតក្រៅ `Client::execute`។
- `into_request()`៖ ត្រឹម parse URL ហើយ return `Request` សម្រាប់ compose សេវា (service) ផ្ទាល់ខ្លួន។

`Response` បង្ហាញ៖

- `status()`៖ `StatusCode` ដែលអាចអាន `as_u16()` និង `reason()` បាន ហើយប្រើ `is_success()` / `is_bodyless()` ដើម្បីកំណត់ប្រភេទ។
- `header(name)`៖ ស្វែងរក field ទីមួយតាមឈ្មោះ មិន case-sensitive។
- `header_li()`៖ ផ្តល់អ៊ីតេរ៉ាទ័រដែលមិនប្រើការកំណត់ទីតាំង ដើម្បីឆ្លងកាត់វាលទាំងអស់តាមលំដាប់បន្ទាត់។
- `chunk_managed()`៖ ត្រឡប់ `LocalBuf` chunk បន្ទាប់ នៅពេលចប់ត្រឡប់ `None`។
- `into_buf()`៖ បញ្ចូលខ្លឹមសារឆ្លើយតបដែលនៅសល់ទៅជា `LocalBuf` មួយ។ ស្តង់ដារ ក្លាអង់ទទួលបានខ្លឹមសារឆ្លើយតបពេញលេញរួចហើយ ដូច្នេះ `into_buf()` របស់វាត្រឡប់ប៊ូហ្វើរត្រង់ៗ ដោយមិនចាំបាច់វេចខ្ចប់ក្នុង `Result` ទៀត។
- `json::<T>()`៖ Decode response body ដែលនៅសល់ទៅ JSON។
- `read_timeout()` / `set_read_timeout(Option<Duration>)`៖ អាន ឬកែប្រែរយៈពេលអត់ធ្មត់សម្រាប់ការទទួលខ្លឹមសារឆ្លើយតបនៅពេលក្រោយ។

ប្រភេទសម្រាប់ខ្លឹមសារសំណើ、វិធីសាស្ត្រ、កូដស្ថានភាព និងគូក្បាលសារគឺ `Body`、`Method`、`StatusCode` និង `HeaderPair` រៀងៗខ្លួន；`Method` និង `StatusCode` មកពី `hio_http_base::vocab` ហើយត្រូវបានចែករំលែកជាមួយភាគីមេ។ សម្រាប់វិធីសាស្ត្រពង្រីក ប្រើ `custom_method(name)` ដើម្បីផ្ទៀងផ្ទាត់តាមវេនាមាត្រដ្ឋាន token របស់ RFC 9110 ហើយវាត្រឡប់ទាំងប្រភេទវិធីសាស្ត្រ និង token ដើម；`method(name)` របស់កម្មវិធីបង្កើតអាចជំនួសវិធីសាស្ត្រដោយផ្ទាល់។

## Middleware

Middleware មានផ្នែកស្ថិតលើ `AsyncFn`៖ សេវា (service) គឺជា `AsyncFn(Request) -> Result<Response>`ណាមួយ middleware គឺ `AsyncFn(Request, Next<&S>) -> Result<Response>`។ `pipe` រួមបញ្ចូលទាំងពីរ `Middleware` បន្ត wrap លទ្ធផល ខ្សែសង្វាក់ទាំងមូលគ្មាន dynamic dispatch ទេ។

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware ដែលត្រូវ save កំណត់ (config) ត្រូវបាន implement ដោយ `Mid`៖ វិធីសាស្ត្រ `run` របស់វាដាក់សេវា (service) ខាងក្នុងជា generic parameter ដូច្នេះ auxiliary function មិនត្រូវ name ប្រភេទ service ជាក់លាក់នៅឡើយ ត្រូវ monomorphized ពេញលេញនៅដដែល។

- `retry_mid(RetryCfg)`៖ រឹតត្បិតការសាកល្បងឡើងវិញទៅតែវិធីសាស្ត្រដែលមានលក្ខណៈអ៊ីដំប៉ូទេ；ស្តង់ដារសាកល្បងឡើងវិញពីរដង។ `RetryCfg` គាំទ្រ `with_max_retry`、`with_delay` និង `with_backoff` ហើយការកំណត់ស្តង់ដារផ្ទៀងផ្ទាត់ `UnexpectedEof`、ការកំណត់តំណឡើងវិញ、ការបាត់បង់តំណ និងរយៈពេលអស់។ សំណើដែលមិនអាចលេងឡើងវិញនូវខ្លឹមសារឆ្លើយតបបាន（ដូចជាឯកសារដែលបានបើក）នឹងមិនត្រូវបានសាកល្បងឡើងវិញទេ។
- `timeout_mid(Duration)`៖ ពេលកំណត់សម្រាប់ trial តែមួយ ពេលកំណត់ (timeout) ត្រឡប់ `ReqError::Timeout`។
- `header_mid(name, value)`៖ Inject នៅពេលខ្វះ field ទាំងនេះ។
- `bearer_auth_mid(token)`៖ Inject `authorization: Bearer <token>`។

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` ភ្ជាប់ (plug in) middleware `AsyncFn` ដើម `Middleware::with_mid` ភ្ជាប់ constructor `Mid` ទាំងពីរអាច chain រវាងគ្នា។

## ក្តីតាង (Client) លើកម្រិត thread-local

`install_default_client(client)` ដាក់ client ជាក់លាក់មួយទៅ thread បច្ចុប្បន្ន `clear_default_client()` លុប។ បន្ទាប់មកអាច call free function ដោយផ្ទាល់ មិនត្រូវ hold client ដោយច្បាស់លាស់៖

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

អនុគមន៍សេរីរួមមាន `get`、`post`、`put`、`delete`、`head`、`patch`、`options` និង `request(method, url)` ដែលត្រឡប់ `DefaultRequestBuilder` ហើយក្រោយពេលផ្ញើវាផ្តល់ `DefaultResponse`។ ស្លតស្តង់ដាររក្សាទុកតាម `thread_local! { LazyCell<RefCell<Option<...>>> }` ហើយមិនប្រើការកំណត់ទីតាំងទេនៅពេលមិនបានប្រើ។

ផ្លូវ convenience នេះត្រូវ type-erase driver ជាក់លាក់ ដូច្នេះ call .foreach ត្រូវ box local future មួយ ដែលមាន type របស់ `Client` និង pipeline middleware ទាំងមូលរក្សា zero-boxing។ បើមិន install client ទេ send នឹងត្រឡប់ `ReqError::NoDefaultClient`។

## ការប្រើឡើងវិញការភ្ជាប់ និង ALPN

តំណ HTTP/1.1 ត្រូវបានដាក់ក្នុង `ConnPool` តាមគេហទំព័រ។ នៅពេលខ្លឹមសារឆ្លើយតបត្រូវបានអានអស់ទាំងស្រុង និង `keep-alive` នៅតែមានសុពលភាព ការជួលតំណនឹងត្រូវបានដាក់ត្រឡប់ទៅក្នុងបញ្ចូលតាម `mark_reusable`；ប្រសិនបើក្បាលសារសំណើមាន `Connection: close` វានឹងមិនត្រូវបានដាក់ត្រឡប់ទៅក្នុងបញ្ចូលទេ ទោះបីជាឆ្លើយតបប្រកាសថាតំណអាចរក្សាទុកក៏ដោយ ហើយតំណដែលត្រូវបានបោះបង់មុនពេល、មានកំហុសពិធីការ ឬរយៈពេលអស់នឹងត្រូវបិទភ្លាមៗ។ ខ្សែការងារសម្អាត 1 Hz នៅលើអ្នកប្រតិបត្តិករនឹងសម្អាតតំណដែលមិនប្រើនិងផុតកំណត់ពេលវេលា។ `Client::idle_conn_cnt()` និង `idle_site_cnt()` អាចតាមដានស្ថានភាពបញ្ចូលតំណបាន；`h2_conn_cnt`、`buf_live_block_cnt`、`buf_pool` និង `driver` គឺជាចំណុចសង្កេតផ្សេងទៀត។

តភ្ជាប់ HTTP/2 ត្រូវបានរក្សាទុកតាមគេហទំព័រនៅក្នុង map ម៉ូណូកូរ ហើយសំណើជាច្រើនលើតភ្ជាប់តែមួយ រាល់សំណើមួយៗមាន `H2Stream` ដាច់ដោយឡែកពីគ្នា។ បន្ទាប់ពីតភ្ជាប់ទទួលបាន `GOAWAY`、បរាជ័យក្នុងការផ្ទេរ ឬត្រូវបានបិទ ការស្វែងរកលើកក្រោយនឹងដកវាចេញ និងបង្កើតតភ្ជាប់ថ្មីតាមតម្រូវការ។ map មានដែនកំណត់ចំនួនគេហទំព័រ ហើយនៅពេលលើស នឹងលុបចោលតភ្ជាប់ដែលមិនអាចប្រើបានជាមុនសិន។ ចំនួនហ្វ្លូស៊ីម្រង់ស៊ីម្រង់ត្រូវបានរាប់តាម RFC 9113 §5.1.2 សម្រាប់ហ្វ្លូស៊ីម្រង់ដែលកំពុងចាត់ទុក៖ ហ្វ្លូស៊ីម្រង់ដែលខាងក្នុងបានផ្ញើ `END_STREAM` រួចហើយ នៅតែត្រូវបានចាត់ទុកជា half-closed កាន់កាប់ទីតាំងរបស់ភាគីទល់មុខរហូតដល់ខាងឆ្លើយតបបញ្ចប់ផងដែរ។ ឆ្លើយតបអន្តរកាល `1xx` ត្រូវបានបោះបង់ និងមិនត្រូវបានរាប់ក្នុងដែនកំណត់ស៊ីម្រង់ទេ។ `1xx` ដែលមាន `END_STREAM` និង `1xx` ចំនួនលើសពី 8 ទាំងអស់ត្រូវបានកំណត់ឡើងវិញជាកំហុសហ្វ្លូស៊ីម្រង់។ `te` ត្រូវបានបញ្ជូនតែនៅពេលតម្លៃរបស់វាជា `trailers` ប៉ុណ្ណោះ ខណៈវាលផ្សេងទៀតដែលពាក់ព័ន្ធនឹងតភ្ជាប់មិនត្រូវបានដាក់ឡើងខ្សែឡើយ។ `DATA` ដែលមកយឺតលើហ្វ្លូស៊ីម្រង់ដែលបានបិទ នៅតែត្រូវបានរាប់ក្នុងបង្អួចតភ្ជាប់ ហើយកម្មសិទ្ធិរបស់វាត្រូវបានសងវិញជាកញ្ចប់តាមបង្អួចពាក់កណ្តាល ដូចគ្នានឹងផ្លូវទទួលធម្មតា ដោយមិនបង្កើន `WINDOW_UPDATE` តាមរាល់ហ្វ្រេមឡើយ។

ពេលជ្រើសរើស protocol៖

- Plaintext កាន់ `H2PriorKnowledge`៖ Split `TcpStream` ដោយផ្ទាល់ បញ្ជូន HTTP/2 prior knowledge។
- Plaintext កាន់ strategy ផ្សេង៖ ប្រើ HTTP/1.1។
- TLS៖ បន្ទាប់ពីការស្វាគមន៍ នឹងអាន ALPN។ ប្រសិនបើសម្រេចបាន `h2` នឹងបំបែកហ្វ្លូស៊ីម្រង់ TLS ហើយចូលទៅក្នុង HTTP/2។ ប្រសិនបើ `H2PriorKnowledge` មិនបានសម្រេច `h2` នឹងប្រគល់កំហុសពិធីការត្រឡប់មកវិញភ្លាមៗ ហើយយុទ្ធសាស្ត្រផ្សេងទៀតនឹងធ្វើការថយក្រោយទៅ HTTP/1.1។

បើ URL host ជា IPv4 ឬ IPv6 literal ភ្ជាប់ដោយផ្ទាល់ មិន initiate DNS query នោះ host ផ្សេងៗត្រូវបាន handle តាម RFC 8305 Happy Eyeballs v2៖ Query AAAA និង A ពេលតែមួយ (parallel) តាម family interleave sort រាល់ 250 ms initiate ការភ្ជាប់បន្ទាប់ អ្នកជោគជ័យដំបូងនឹង win ហើយ cancel attempts ផ្សេងៗ។ Query family មួយ fail ឬទទេមិន hold family មួយទៀតទេ។

Redirect លើកម្រិតច្រើនជាង 5 hop គាំទ្រ 301, 302, 303, 307, 308។ Request non-idempotent នៃ 303 និង 301/302 នឹង convert ទៅ `GET` ហើយ drop request body ក្នុងពេលដូចគ្នា លុប field ដែល describe request body នោះ 307/308 រក្សា method និង request body ដែល replayable បាន បើមិនអាច replay បាន នឹង return response ដូចដើម។ កាត់ (relative) `Location` ត្រូវបាន merge តាម RFC 3986 `#fragment` និង fragment reference ផ្សេងៗរក្សា current path និង query string cross-origin redirect នឹង delete `authorization`, `cookie`, `proxy-authorization` និង field `host` ចាស់។ បើ hops អស់នឹង return `ReqError::TooManyRedirect` បើ `with_max_redirect` កំណត់ 0 នឹងមិន follow redirect ទេ return `3xx` response ដោយផ្ទាល់។

## រចនាសម្ព័ន្ធផ្ទុកឯកសារ

- `src/client/` គឺជា client, builder, កំណត់ស្នើ និងចម្លើយ, client លំនាំល្អ និងការចែកចំណែក protocol។ បំបែកតាមតួនាទីជា `mod.rs` (ណាព្យូរ client និងការចែកចំណែក protocol), `builder.rs` (យុទ្ធសាស្ត្រ client និងការកំណត់ TLS), `h2_pool.rs` (តារាង connection multiplexing និងការសម្អាត idle), `request.rs` (model កំណត់ស្នើ និង builder), `response.rs` (ក្បាល response និងខ្លួន response streaming), `conn.rs` (ការផ្គូផ្គង និងការប្រាក់ខ្ចី connection), `redirect.rs` (ការប្រើ redirect ឡើងវិញ), `default.rs` (client លំនាំល្អ thread-local)។
- `src/mid.rs` គឺជា middleware `AsyncFn`, `Next`, `pipe`, `Middleware` និង retry, timeout, ការបន្តិចក្បាល។
- `src/auth.rs`៖ URL parsing និង authority inline 24 byte។
- `src/pool/` គឺជា pool គម្រោច idle ដែលគ្រប់គ្រងតាម គេហទំព័រ និងចំនួនសរុប ប្រព័ន្ធខ្លែង បែងចែកជា `mod.rs` (យុទ្ធសាស្ត្រ), `inner.rs` (តារាងគេហទំព័រ និង LRU ដាក់), `lease.rs` (handle pool និងការប្រាក់ខ្ចី), `reclaim.rs` (hook ការប្រើម៉ូ)។
- `src/h1/` គឺជា HTTP/1.1 ក្បាល view, ការអានបែងចែក និងការកូដកំណត់ស្នើ បែងចែកជា `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; វិធីសាស្ត្រទូទៅ និង window អាន មកពី `hio_http1`, `scan.rs` រក្សាត្រឹមតែការក្រកវែង HTTP/1.1 ពិសេស។
- `src/h2/` គឺជា HTTP/2 client multiplexing, ការគ្រប់គ្រងពហុកម្នាញ់ទិសដៅពីរ, ម៉ាស៊ីនស្ថានភាព stream និងច្រក connection បែងចែកជា `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; frame កូដ និង constants មកពី `hio_h2::frame`។
- `src/error.rs`៖ `ReqError` ដែល unified ទាំងអស់ dependency errors ត្រូវបាន transparent forward។
- `tests/client.rs`៖ HTTP/1.1, HTTP/2, ការបង្កើត file, redirect, JSON, middleware, client លើកម្រិត និង TLS end-to-end test case។
- `tests/read_timeout.rs` គឺជា test ករណី ការ timeout idle អាន, ការ reset stream យឺត, ការកាត់ payload ធំ, ការទទួល redirect និងការជំនះ connection រសៀម HTTP/2 multiplexing។
- `tests/h1.rs` គឺជា test ករណី ការស្កេន message HTTP/1.1 និងការពិនិត្យក្បាល។
- `tests/h2.rs`៖ HPACK encode/decode, frame state machine, flow control, cancellation និង wakeup regression test case។
- `tests/pool.rs` គឺជា test ករណី ការប្រាក់ខ្ចី connection pool, ដែនកំណត់ គេហទំព័រ និងការប្រើម៉ូ។
- `tests/miri_mem.rs`៖ Cancellation, partial packet retry, 100-stream cancellation, ការ reclaim ទៅសូន្យ និង audit ការភ្ជាប់ 1000 density។

## តេស្ត

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

ផ្នែក mock របស់ `tests/miri_mem.rs` ដំណើរការក្រោម Miri Tree Borrows និង strict provenance check ផ្នែក real loopback បង្កើត 1000 keep-alive ការភ្ជាប់លើ Linux និង macOS print `ktls_cnt`, `user_tls_size`, `rss_delta_kb` និង `kb_per_conn` ហើយ verify ចំនួន descriptor ត្រឡប់ទៅចំណុចដើម។ នៅពេល Linux enable `ktls` ហើយ kernel បាន load module `tls` រួច `ktls_cnt` គួរ 1000 `user_tls_size` គួរ 0 បើមិនមែន fallback ទៅ user-space TLS ការភ្ជាប់.foreach occupy ក្រោម 2 KB។

## លម្អិតការវាយតម្លៃ performance

${ ./bench/detail.md }
