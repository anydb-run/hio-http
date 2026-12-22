# hio_req

የhio ጥረት-ምስጢር HTTP ክሊንት።

ይህ URL ከግንኙነት ፒውል፣ HTTP/1.1 ማረጋገጫ ማሳወቂያዎች፣ HTTP/2 ማልቲፕሌክሲንግ፣ HPACK፣ DNS፣ TLS እና JSON ጋር በአንድ ደረጃ ውስጥ ያጣመረ ነው፤ ነገር ግን እያንዳንዱ ክፍል ከሌላው ነጻ ነው። እያንዳንዱ ግንኙነት ከአንድ ኮር ብቻ ጋር ሲገናኘው፣ ሁኔታው በ `Rc`፣ `RefCell`፣ `Cell` ይገዛል፤ በሞቃት መንገድ ላይ ምንም ቀርጫት ወይም አቶሚክ ስራዎች የሉም።

የላይኛው ደረጃ ከተለመደ ክሊየንት ጋር ተመሳሳይ ሆኖ `get`፣ `post` እና `.await` ሊጽሕፍ ይችላል፤ በላብ መሠረት ግን single-core ግንኙነት ፒውል እና ማልቲፕሌክሲንግ ግንኙነቶች እስካጠቀማሉ፤ መካከለኛዎች በ Rust 2024 `AsyncFn` ይጣመራሉ፣ ሙሉው ሰንሰለት በ compile-time monomorphized ሲሆን `Box<dyn ...>` አይፈጥርም።

## የፍጥነት ግምት

${ ./bench.md }

## ዋና ዋና ባህሪያት

- single-core lock-free፦ ግንኙነት ፒውል፣ ፍሰት ሰንጠረዥ፣ ፍሰት መስክ (flow window) እያንዳንዱ በ thread ownership ላይ የተገነባ ሲሆን ኮሮች መካከል አይኛደርም።
- ግንኙነት ጥቀም (reuse)፦ HTTP/1.1 ያልተጠቀሙ ግንኙነቶች በሳይት መሠረት ይመለሳሉ፣ `keep-alive` ምላሽ ሙሉ በሙሉ ከተጠቀመ በኋላ በራስ-ራስ ወደ ፒውል ይመልሳሉ፤ HTTP/2 ግንኙነቶች በሳይት መሠረት በቋሚነት ይጠቀማሉ።
- ፕሮቶኮል ራስ-ተኝ (auto-negotiation)፦ TLS በ `AlpnPolicy` መሠረት `h2` እና `http/1.1` ይሰጣል፣ ከ handshake በኋላ በ `alpn_protocol` መሠረት ማልቲፕሌክሲንግ ወይም ማረጋገጫ ማሳወቂያ ግንኙነት ይምረጣል፤ plaintext በቀጥታ HTTP/2 prior-knowledge ሊጠቀም ይችላል።
- ዜሮ-ኮፒ (zero-copy) አቀሳሰል፦ `.body_file(file, offset, len)` በ plaintext ወይም kernel offload ግንኙነት ላይ በ `send_file` ያልፋል፤ በ user-space TLS ላይ በራስ-ራስ ወደ encrypted read/write ይመልሳል፣ record protection ምንም ሲሁንም አያሸሽንም።
- ዜሮ-ኮፒ (zero-copy) ማግኘት፦ HTTP/2 ሉ `chunk_managed` በቀጥታ pooled frame chunk ይመልሳል፤ HTTP/1.1 ከግንኙነት read window ቅጅት አድርጎ ወዲያውኑ window ይመልሳል።
- monomorphized middleware፦ `AsyncFn`፣ `Next`፣ `pipe` እና `Middleware` ዜሮ-ቦክሲንግ (zero-boxing) ፒፕላይን ይፈጥራሉ፣ retry፣ timeout እና auth header ሁሉም በ compile-time inlined ስለሆኑ።
- ጥብቅ ማረጋገጫ ማሳወቂያ ጥገት፦ ግጭት ያለው `Content-Length`፣ `Transfer-Encoding` ከ `Content-Length` ጋር በአንድነት መኖር፣ obs-fold ያሉ ጥያቄ መንሸፈኛ (request smuggling) ሁኔታዎች ሁሉም ይነቀጫሉ።
- ማማረጫ JSON፦ `json` feature ተነቀጥቶ ሲፈጠር ብቻ `sonic-rs` ይገባል፣ default build ላይ JSON dependency የለም።
- ነባሪ የይዘት ማጣጣም እና በፍሰት መልቀቅ፦ ጠራሚው `accept-encoding` በግልጽ ካላገለጸ እና `Range`/`HEAD`ን ካልተጠቀመ፣ በራሱ `zstd, br, gzip` ይላካል፤ የምላሹ ግሌጥ በ`chunk_managed`፣ `into_buf` እና `json` ውስጥ በከፊል ይቀራረቃል፤ `auto_decompress(false)` የመጀመሪያውን የተጨመቀ ባይቶች ይጠብቃል፣ የመልቀቅ ስህተትም ትስስሩን ያበኛል ወደ ፒዕልም አይመልሰውም። የ`compress` ባህሪ በነባሪ ተቋቋሟል።

## መጠቀም እና መገቢያ

ታችኛው ምሳሌ ለ `examples/req_basic.rs` የተቃራኒ ሲሆን፣ በ deterministic simulated backend ላይ keep-alive server ማነሳት፣ በተከብብ order retry middleware፣ auth header middleware፣ thread-local `get`/`post` እና `into_buf` ያሳያል።

```rust
//! በ deterministic simulated backend ላይ የሚሰጣ HTTP/1.1 ጥያቄ።
//!
//! ፕሮግራሙ በመጀመሪያ በ process ውስጥ keep-alive server ያነሳል፣ የመጀመሪያውን ምላሽ በቆጣቢነት truncation ማድረግገ ለ retry middleware ስራ እንዲኖረው፣
//! ከዚያም በ typed client እና በ thread-local convenience function በተፈላጊነታቸው ጥያቄ ይላኩ።
//! በሙሉው ሂደት ውስጥ ምንም real socket አይገናኝም፣ ስለዚህ በማንኛውም platform ወዲያውኑ ሊጨርስ ይችላል።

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

/// የ demo server በአንድ ጊዜ ይነቃው ከፍተኛ byte ብዛት።
const READ_CHUNK: usize = 4096;

/// ግንኙነት በጥራት ሲሆን server ይመልሰው response body።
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

    // የመጀመሪያው ጥያቄ truncated ምላሽ ሲያገኝ፣ retry middleware ሌላ ግንኙነት ክፈቶ ይሳካል።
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

    // header middleware በመደበኛ ጥያቄ ውስጥ አንድ field ያስገባል።
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Convenience path thread-local default client ይጠቀማል።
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

    // middleware constructor ቀላል value ብቻ ነው፤ ይህ ቀጥራ ያለ client ያለመያዝ header helper value ሊገነብ እንደሚችል ያሳያል።
    let _mid = header_mid("x-example", "value");
  });
}

/// ተጨማሪ byte ተክኖ በ `buf` ውስጥ ይጻፋል፣ input ሲጠናቀቅ `false` ይመልሳል።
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

/// አንድ request header ክትኖ እና ርዝመቱን ይመልሳል።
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

/// keep-alive ጥያቄዎችን ይያዛል፤ የመጀመሪያው ምላሽ በቆጣቢነት truncated ነው።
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

## የባህሪ ገጽ

በ default ምንም optional dependency አይነቀጥም።

- `json`፦ `sonic-rs` encoding/decoding ይነቀጭ፣ `.json_body()`፣ `Response::json()` እና `DefaultResponse::json()` ይጨምራል።
- `tls`፦ `hio_tls`፣ `rustls` እና `webpki-roots` ማብራት፤ HTTPS፣ የተገባ Mozilla መሠረት ሰርተፌኬት፣ ALPN ስምምነት፣ `ClientBuilder::with_tls_cfg` እና `with_root_cert` ጨምሮ።

kTLS ነጻ `hio_req` ባህሪ የለውም፦ በመተማማሻ ስኬም ውስጥ `hio_tls/ktls` ይወሰንልታል። `Client::ktls_conn_cnt()` እና `user_tls_size()` የግባይ-ሌላ ግንኙነቶችን ማፈናጸፍ ሁኔታን ይሪፖርታሉ።

በ `Cargo.toml` dependencies ውስጥ በፍላጎት ይነቀጡ፣ ለምሳሌ JSON እና TLS በአንድነት፦ `features = ["json", "tls"]`።

## Client

`ClientBuilder::new(driver)` driverን ይቀበላል፣ በ build በኋላ clone-able `Client` ይፈጥራል። Clone በአንድ ጊዜ reference count ብቻ ያጨምራል፣ ሁሉም handles ግንኙነት ፒውል፣ parser እና TLS configuration ይካፈላሉ።

`Client<D, C = SystemClock>` እና `ClientBuilder<D, C = SystemClock>` ሰዓት ጀነሪክ ፓራሜተር ነው፤ በራስ-ራስ የስርዓት ሰዓት ይጠቀማል።

ተደጋጋሚ configuration፦

- `with_timeout(Duration)`፦ ለሙሉ ጥያቄው የሚሆነ default deadline፣ `.timeout()` በጥያቄ መሠረት ሊገደብ ይችላል።
- `with_read_timeout(Duration)`፦ ለአንድ ማንበብ የግባይ-ሌላ ጊዜ-ማቆየት፣ በራስ-ራስ `None`፤ TLS ጣት-ጥገልጋሽን፣ ምላሽ ራስን እና ምላሽ ማህተም ቅጥብጥብ ማቀበልን ይሸፍናል፣ እያንዳንዱ ዳታ ሲደርስ በራስ-ራስ ይገደባል፣ HTTP/2 አድሎ ሞቋ ቀስቲ ግንኙነቶች በራስ-ራስ ይዘጋሉ ይወገዳሉ፣ `.read_timeout()` በጠያቂ-ሁኔታ መሸፈን ይችላል።
- `with_pool_cfg(PoolCfg)`፦ ለእያንዳንዱ site እና በጠቅላላው idle connection limit እና idle lifetime።
- `with_alpn(AlpnPolicy)`፦ `Http1Only`፣ `Auto` ወይም `H2PriorKnowledge`።
- `with_max_redirect(u32)`፦ default 5 ነው፤ 0 ሲቆይ redirect አይከተልም።
- `with_resolver(Resolver)`፦ የተወሰነውን DNS አብራሪ ይተካል (በራስ-ራስ `load_system_cfg` በመጠቀም የስርዓት DNS አቀራረብ ይጫናል)።
- `with_clock<C2: Clock + 'static>(Rc<C2>)`፦ የግባይ-ሌላ ጊዜ-ቅጽ ያጠቀመውን ሰዓት ይተካል፣ የቢልደር ሰዓት ፓራሜተርን ወደ `C2` ይቀይረል፤ በግላዊ ሙከራዎች ውስጥ ሞክ ማሻገሪያ ያስገባል።
- `with_tls_cfg(ClientConfig)`፦ በሰዓቅያ የተገነባውን ሙሉ rustls አቀራረብ ይጠቀማል (የተገባ መሠረት ሰርተፌኬት ይተካል)፤ በግንባታ ጊዜ `alpn_protocols` እስኪሸፈን እና የፍሰት ቁልፍ ማውጣት እስኪታብር ይቀራል።
- `with_root_cert(der)`፦ በተገባ Mozilla መሠረት ሰርተፌኬት (`webpki-roots`) ላይ የDER ምስጥር ነጣ ይጨምራል።

በራስ-ራስ የተገባ Mozilla መሠረት ሰርተፌኬት (`webpki-roots`) ይታብራል፤ ዋና ዋና HTTPS ቦታዎችን ለመጠየቅ ተጨማሪ አቀራረብ አያስፈልግም፤ ራስ-ተፈጽሞ ወይም ግጥማጭ CA ከተፈለገ፣ `.with_root_cert(der)` በመጠቀም ምስጥር ነጣ ማጨመር ወይም `.with_tls_cfg(cfg)` በመጠቀም ሙሉ በሙሉ የራስ-ሰጊ አቀራረብ ማድረግ ይቻላል።

```rust
// በተገባ መሠረት ሰርተፌኬት በቀጥታ ከፍተኛ HTTPSን ለመደረስ፤ ግጥማጭ CA `.with_root_cert(der)` በማሳየት ምስጥር ነጣ ጨምር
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

`Client` `get`፣ `post`፣ `put`፣ `delete`፣ `head`፣ `patch`፣ `options` እና `request(method, url)` ይሰጣል። `RequestBuilder<'a, D, C>` ዘዴዎች ሁሉ ሰንሰለታዊ ናቸው፤ URL እና መስኮች `Cow` በመጠቀም የሰዓቅያን ግቤ ይጣብሳሉ፦

- `header(name, value)`፦ መስክ ይጨምራል፤ ስም በጠብብ ትንሽ-አካፋይ ይቀየራል፤ ስም እና ዋጋ `&str` ሊጣቡ ይችላሉ፤ መስኮች ከ8 በታች ከሆኑ በፍጥነት-ግቤት ይቆያሉ።
- `body_buf(impl IoBuf)`፦ የሚታየውን ክፍል (visible prefix) ወደ memory body ይቅዳዳል።
- `body_local(LocalBuf)`፦ memory bodyን በቀጥታ ይሰጣል፣ ደጋግሞ ቅጂ አያደርግም።
- `body_file(file, offset, len)`፦ የፋይል ክፍል (file range) ሆኖ request body ይሆናል።
- `timeout(Duration)`፦ በአሁኑ ጥያቄ deadline ይተካል።
- `read_timeout(Duration)`፦ ለዚህ ጠያቂ የማንበብ ግባይ-ሌላ ጊዜ-ማቆየት ይሸፍናል።
- `json_body(&T)`፦ ወደ JSON body ይቀይራል እና content type ያስገባል።
- `send()`፦ በ default pipeline ይላካል።
- `send_with(mid)`፦ ከ `Client::execute` ውጭ ሌላ layer middleware ይጨምራል።
- `into_request()`፦ URL ብቻ ይገንዘብና `Request` ይመልሳል፣ ለ custom service composition ተጠቃሚ ይሆናል።

`Response` የሚሰጣው፦

- `status()`፦ `StatusCode`፣ `as_u16()` እና `reason()` ሊከተው ይችላል፣ እና `is_success()` / `is_bodyless()` በመጠቀም ዓይነቱን ይወስናል።
- `header(name)`፦ በስም መሠረት የመጀመሪያውን field ይፈልጋል፣ case-insensitive ነው።
- `header_li()`፦ በስምዖ-ተርታ ሁሉንም መስኮች የሚጓዝ ዜሮ-ምርጫ አቆራሪ ይመልሳል።
- `chunk_managed()`፦ ውድቃ (next) `LocalBuf` chunk ይመልሳል፣ ሲጠናቀቅ `None` ይመልሳል።
- `into_buf()`፦ ቀሪ ምላሽ ማህተምን ወደ አንድ `LocalBuf` ይጠቃጠባል። የተወሰነ ክሊንት ምላሽ ሙሉ ምላሽ ማህተምን ስለሚይዝ፣ `into_buf()` በዝቅተኛ-ፍጥነት ቦታ-ገኘቱን ይመልሳል፣ ወደ `Result` ማጠጋጋት አይደለም።
- `json::<T>()`፦ ቀሪው response bodyን ወደ JSON ይተርጉማል።
- `read_timeout()` / `set_read_timeout(Option<Duration>)`፦ ቀጣይ ምላሽ ማህተም ማቀበል የግባይ-ሌላ ጊዜ-ማቆየትን ለማንበብ ወይም በፈጣን ለውጥ ለማስተካከል።

የጠያቂ ማህተም፣ ዘዴ እና የሁኔታ ኮድ ቅጦች በቀሪ ቅደም ተከተል `Body`፣ `Method`፣ `StatusCode` እና `HeaderPair` ናቸው፤ `Method` እና `StatusCode` ከ `hio_http_base::vocab` ይመጣሉ፣ ከአቅራቢያ ጋር አንድ ጥቅሜት ይጋራሉ። ማስገገሻ ዘዴዎች `custom_method(name)` በመጠቀም የRFC 9110 token ግራማቲክ በመረጋገጥ የዘዴ ቅጽና መጀመሪያ token ይመልሳሉ፤ የቢልደር `method(name)` ዘዴን በቀጥታ ይተካል።

## Middleware

Middleware በ `AsyncFn` ላይ የተመሰረተ ነው፦ service የማንኛውም `AsyncFn(Request) -> Result<Response>` ሲሆን፣ middleware `AsyncFn(Request, Next<&S>) -> Result<Response>` ነው። `pipe` ሁለቱን ይጣመራል፣ `Middleware` ውጤቱን እንደገና ያጣጥፋል፣ ሙሉው chain ላይ dynamic dispatch የለም።

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

configuration መቀመጥ የሚፈልግ middleware በ `Mid` ይሳተማል፦ `run` ዘዱ internal serviceን generic parameter ለሆነው ስለሚያስገባ፣ helper function ትክክለኛውን service type ማስፈጸሙ አያስፈልግም፣ ግን ይልቅ (completely) monomorphized ይቀራል።

- `retry_mid(RetryCfg)`፦ የተመሳሳይ-ውጤት ዘዴዎችን ብቻ እንደገና ይሞክራል፤ በራስ-ራስ ሁለት ጊዜ ይሞክራል። `RetryCfg` `with_max_retry`፣ `with_delay` እና `with_backoff` ይደግፋል፤ የተገባ ግምት `UnexpectedEof`፣ የግንኙነት ዳግም-ግጭት፣ ቆሟ-ቁረጥ እና ጊዜ-ማቆየትን ይሸፍናል። ምላሽ ማህተም እንደገና ለመልስ የማይችል ጠያቂዎች (ለምሳሌ የተከፈተ ፋይል) እንደገና አይሞክሩም።
- `timeout_mid(Duration)`፦ single attempt deadline፣ ሲያልፍ `ReqError::Timeout` ይመልሳል።
- `header_mid(name, value)`፦ field አልቦ ሲሆን ያስገባል።
- `bearer_auth_mid(token)`፦ `authorization: Bearer <token>` ያስገባል።

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` raw `AsyncFn` middlewareን ይገባል፣ `Middleware::with_mid` `Mid` constructorን ይገባል፣ ሁለቱም በተገባ (alternately) chain-able ናቸው።

## ጥረት-ምስጢር የተወሰነ ክሊንት

`install_default_client(client)` concrete clientን በአሁኑ thread ላይ ያስቀምጣል፣ `clear_default_client()` ያጽዳል። ከዚያ በኋላ free function በቀጥታ ሊጠራ ይችላል፣ clientን በ explicit ማያዝ ያልፈለገ፦

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

ነጻ ተግባራት `get`፣ `post`፣ `put`፣ `delete`፣ `head`፣ `patch`፣ `options` እና `request(method, url)` ጨምሮ ናቸው፣ `DefaultRequestBuilder` ይመልሳሉ፣ ከላክ በኋላ `DefaultResponse` ይገኛል። የተወሰነ ቦታ `thread_local! { LazyCell<RefCell<Option<...>>> }` በመጠቀም ይቆያል፣ ካልተጠቀመ ምርጫ አያደርግም።

ይህ convenience path concrete driver type ማጥፋት ስለሚፈልግ፣ እያንዳንዱ call local futureን boxing ያደርጋል፤ typed `Client` እና ሙሉው middleware pipeline zero-boxing ይቆያል። Client አልቀመጠ ሲሆን send `ReqError::NoDefaultClient` ይመልሳል።

## ግንኙነት ጥቀም እና ፕሮቶኮል negotiation

HTTP/1.1 ግንኙነቶች በቦታ-ምሌት ወደ `ConnPool` ይገቡናሉ። ምላሽ ማህተም ሙሉ በሙሉ ሲቆጠር እና `keep-alive` ሲሳሰጥ፣ ጊዜ-ስምምነቱ `mark_reusable` በመጠቀም ወደ ግዕዝ-ክብ ተመላሽ ይላል፤ ጠያቂ ራስ `Connection: close` ሲሆን ምላሽ ቀጣይ ግንኙነት ሳለም ወደ ግዕዝ-ክብ አይመለስም፣ ከፊት ማባባዝ፣ የፕሮቶኮል ጌጣጌጣ ወይም ጊዜ-ማቆየት ያላቸው ግንኙነቶች በቀጥታ ይዘጋሉ። በአሽሓሪ ላይ 1 Hz የመወሰድ ሀፍት የተጠገቡ ግባይ-ሌላ ግንኙነቶችን ያሳፋፋል፣ `Client::idle_conn_cnt()`፣ `idle_site_cnt()` ግዕዝ-ክብ ሁኔታን ማስተዋወቅ ይችላሉ፤ `h2_conn_cnt`፣ `buf_live_block_cnt`፣ `buf_pool` እና `driver` የቀሩ የማስተዋወቂያ መገቢያዎች ናቸው።

የHTTP/2 ትስስሮች በድር ጣቢያ መሠረት በአንድ ኮር ማሰሪያ ውስጥ ይቀመጣሉ፤ በአንድ ትስስር ላይ ያሉ ብዙ ጥያቄዎች እያንዳንዳቸው የራሳቸውን `H2Stream` ይይዛሉ። ትስስሩ `GOAWAY` ከተቀበለ፣ ማስተላለፊያ ከተሳና ወይም ከተዘጋ በኋላ፣ ቀጣዩ ፍለጋ እሱን ያስወግዳል እና በአስፈላጊነት አዲስ ይፈጥራል፤ ማሰሪያው የድር ጣቢያዎችን ወሰን አለው፣ ከዚያ በላይ ሲደርስ መጀመሪያ ሊጠቀሙባቸው የማይችሉ ትስስሮች ይወገዳሉ። የተመሳሳይ ጊዜ ፍሰቶች ብዛት በRFC 9113 §5.1.2 መሠረት ለመዝገብ ያሉ ፍሰቶችን ነው፦ በአካባቢው `END_STREAM` የተላኩ ፍሰቶች አሁንም half-closed ተብለው ይቆጠራሉ፣ የተቃራኒው ወገን የቦታ መብትም እስኪያጠናቁ ድረስ ይይቱታሉ። `1xx` መካከለኛ ምላሾች ይወገዳሉ እና በተመሳሳይ ጊዜ የሚሠሩ ፍሰቶች ወሰን ውስጥ አይቆጠሩም፤ `END_STREAM` ያለው `1xx` እና ከ8 በላይ የሆኑ `1xx` ሁሉም እንደ ፍሰት ስህተት ይሰረዛሉ፤ `te` እሴቱ `trailers` ሲሆን ብቻ ይላለፋል፣ ሌሎቹ ከትስስር ጋር የተያያዙ መስኮች ወደ ላይ አይላኩም። በተዘጋ ፍሰት ላይ በዘግይቶ የሚመጣ `DATA` አሁንም የትስስሩን መስኮት ይጠቀማል፤ የእሱ መጠንም እንደ መደበኛው የመቀበያ መንገድ በግማሽ መስኮት በቡድን ይመለሳል፣ እያንዳንዱን ፍሬም በተናጠል `WINDOW_UPDATE`ን አያስፋፋም።

ፕሮቶኮል ሲመረጥ፦

- plaintext ከ `H2PriorKnowledge` ጋር፦ `TcpStream`ን በቀጥታ ይከፍላል፣ HTTP/2 prior knowledge ይላካል።
- plaintext ከሌላ policy ጋር፦ HTTP/1.1 ይጠቀማል።
- TLS፦ handshake ከተጠናቀቀ በኋላ ALPNን ያንብባል፤ `h2` ከተስማማ TLS ፍሰቱን በመከፋፈል ወደ HTTP/2 ያስገባል፤ `H2PriorKnowledge` `h2`ን ካላስማማ በቀጥታ የፕሮቶኮል ስህተት ይመልሳል፣ ሌሎቹ ፖሊሲዎች ወደ HTTP/1.1 ይመለሳሉ።

URL hostname IPv4 ወይም IPv6 literal ሲሆን በቀጥታ ይገናኛል፣ DNS query አይጀምርም፤ ሌሎች hostnames በ RFC 8305 Happy Eyeballs v2 መሠረት ይቆጣጠራሉ፦ AAAA እና A queries በአንድነት (parallel)፣ በ family interleaved sorting፣ በሁለተኛ 250 milliseconds ሁልጊዜ አንድ ግንኙነት ይጀምራል፣ የመጀመሪያው ያሳካ ይሸንፋል እና ሌሎቹን ይሰርዝ። አንዱ family query ሲጋድል ወይም ክፉ ሲሆን ሌላውን family አይጠበቅም።

Redirect በ default ከፍተኛ 5 hops፣ 301፣ 302፣ 303፣ 307፣ 308 ይደግፋል። 303 እና 301/302 non-idempotent requests ወደ `GET` ይቀየራሉ፣ request body ይቅይራሉ፣ ይህንን body የሚገልጹትን fieldsም ይሰርዛሉ፤ 307/308 method እና replayable request body ይጠብቃሉ፣ replay ሊደረግ ካልቻለው ምላሽ በቀላሉ ይመልሳል። Relative `Location` በ RFC 3986 መሠረት ይጣመራል፣ `#fragment` ምንጭ (fragment-only) references የአሁኑ path እና query string ይጠብቃሉ፣ cross-origin jumps `authorization`፣ `cookie`፣ `proxy-authorization` እና የቀድሞውን `host` fields ይሰርዛሉ። Hop count ሲጠናቀቅ `ReqError::TooManyRedirect` ይመልሳል፤ `with_max_redirect` 0 ሲቆይ አይከተልም፣ በቀጥታ `3xx` response ይመልሳል።

## የፋይሎች አደራደር

- `src/client/`፦ ክላይንት፣ ቢልደሮች፣ ጥያቄዎችና ምላሾች፣ እንዲሁም የነባር ክላይንትና የፕሮቶኮል ማከፋፈያ። በተግባር መሠረት `mod.rs` (የክላይንት ዋና ክፍልና የፕሮቶኮል ማከፋፈያ)፣ `builder.rs` (የክላይንት ፖሊሲዎችና የTLS አወቃቀር)፣ `h2_pool.rs` (የባለብዙ-ማስተላለፊያ ግንኙነቶች ሰንጠረዥና የባዶ ጊዜ ማጽዳት)፣ `request.rs` (የጥያቄ ሞዴልና ቢልደር)፣ `response.rs` (የምላሽ ራስና የፍሰት-ምላሽ አካል)፣ `conn.rs` (ማስተላለፍና የግንኙነት ቅዳ)፣ `redirect.rs` (የዳግም-ማስተላለፊያ ማጸደግ)፣ `default.rs` (በቀለበት-አካባቢ የነባር ክላይንት) ተከፍሏል።
- `src/mid.rs`፦ `AsyncFn` middleware፣ `Next`፣ `pipe`፣ `Middleware` እና retry፣ timeout፣ header injection።
- `src/auth.rs`፦ URL parsing እና 24-byte inline authority።
- `src/pool/`፦ በማዕከልና በጠቅላላ-ብዛት የሚቆጣጠር የባዶ-ግንኙነት ማከማቻ እና የመልሶ-ማግኛ ማስተላለፊያዎች፤ `mod.rs` (ፖሊሲ)፣ `inner.rs` (የማዕከል ሰንጠረዥና LRU ማከማቻ)፣ `lease.rs` (የማከማቻ ማያያዣዎችና ቅዳ)፣ `reclaim.rs` (የመልሶ-ማግኛ ማስተላለፊያዎች) ተከፍሏል።
- `src/h1/`፦ የHTTP/1.1 ራስ-እይታ፣ የክፍል-ክፍል ማንበብና የጥያቄ ኢንኮዲንግ፤ `scan.rs`፣ `head.rs`፣ `conn.rs`፣ `encode.rs` ተከፍሏል፤ የጋራ ግራማርና የማንበቢያ መስኮት ከ`hio_http1` ይመጣሉ፣ `scan.rs` ግን ለHTTP/1.1 የተለየ ቀላል ሽፋንን ብቻ ይይዛል።
- `src/h2/`፦ የHTTP/2 ክላይንት ባለብዙ-ማስተላለፊያ፣ የሁለት-አቅጣጫ ፍሰት-ቁጥጥር፣ የፍሰት-ሁኔታ ማሽንና የግንኙነት መግቢያ፤ `head.rs`፣ `state.rs`፣ `proto.rs`፣ `pump.rs`፣ `conn.rs`፣ `stream.rs` ተከፍሏል፤ የፍሬም ኢንኮዲንግና ዲኮዲንግ እንዲሁም ቋሚዎች ከ`hio_h2::frame` ይመጣሉ።
- `src/error.rs`፦ ሙሉ የተጣመረ `ReqError`፣ dependency errors በ ብቁነት (transparently) ይፈጸማሉ።
- `tests/client.rs`፦ HTTP/1.1፣ HTTP/2፣ file upload፣ redirect፣ JSON፣ middleware፣ default client እና TLS end-to-end cases።
- `tests/read_timeout.rs`፦ የማንበቢያ ባዶ-ጊዜ ማብቂያ፣ ዘግይተው የሚሄዱ ፍሰቶችን መዳርስ፣ ትልቅ የአካል መጠንን መቁረጥ፣ ዳግም-ማስተላለፊያን መቀበል እና የHTTP/2 ባለብዙ-ማስተላለፊያ ሞቱ ግንኙነቶችን ማስወገድ ሙከራዎች።
- `tests/h1.rs`፦ የHTTP/1.1 መልእክት ስካንና የራስ ትንተና ሙከራዎች።
- `tests/h2.rs`፦ HPACK encoding/decoding፣ frame state machine፣ flow control፣ cancellation እና wakeup regression cases።
- `tests/pool.rs`፦ የግንኙነት-ማከማቻ ቅዳ፣ የማዕከል ከፍተኛ ወሰን እና የመልሶ-ማግኛ ሙከራዎች።
- `tests/miri_mem.rs`፦ cancellation፣ half-packet retry፣ hundred-stream cancellation፣ reclaim-to-zero እና thousand-connection density audit።

## Tests

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` simulation portion በ Miri Tree Borrows እና strict provenance check ስር ይሰራል፤ real loopback portion በ Linux እና macOS ላይ 1000 keep-alive connections ይፍጠራል፣ `ktls_cnt`፣ `user_tls_size`፣ `rss_delta_kb` እና `kb_per_conn` ያሳያል፣ እና descriptor count ወደ መነሻው እንደነበረ መመለሱን ያረጋግጣል። Linux `ktls` ሲነቀጥ እና kernel `tls` module ሲከፈት፣ `ktls_cnt` 1000 ሆኑ፣ `user_tls_size` 0 ሆኑ፤ ያልሆነ ያልሆነ ወደ user-space TLS ይመልሳል፣ ከ connection በ 2 KB ዝቅ ይሆናል።

## የአፈጻጸም ግምገማ ዝርዝር

${ ./bench/detail.md }
