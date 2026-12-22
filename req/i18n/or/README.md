# hio_req

hio ର ଥ୍ରେଡ୍-ଲୋକାଲ୍ HTTP କ୍ଲାଇଣ୍ଟ।

ଏହା URL ସହ କନେକ୍ସନ୍ ପୁଲ୍, HTTP/1.1 ମେସେଜ୍, HTTP/2 ମଲ୍ଟିପ୍ଲେକ୍ସିଂ, HPACK, DNS, TLS ଏବଂ JSON କୁ ଏକ ସ୍ତରରେ ରଖେ, କିନ୍ତୁ ପ୍ରତ୍ୟେକ ଅଂଶ ପରସ୍ପରରୁ ସ୍ୱାଧୀନ: ପ୍ରତ୍ୟେକ କନେକ୍ସନ୍ କେବଳ ଗୋଟିଏ କୋର ସହ ଜଡ଼ିତ, ଅବସ୍ଥା `Rc`, `RefCell`, `Cell` ଦ୍ୱାରା ପରିଚାଳିତ, ଥର୍ମ ପାଥ୍‌ରେ ଲକ୍ କିମ୍ବା ଆଟମ୍ବିକ୍ ଅପରେସନ୍ ନାହିଁ।

ଉପର ସ୍ତରରେ ସାଧାରଣ କ୍ଲାଏଣ୍ଟ ଭଳି `get`, `post` ଏବଂ `.await` ଲେଖାଯାଇପାରେ, ତଳସ୍ତରରେ ସିଂଗଲ-କୋର କନେକ୍ସନ୍ ପୁଲ୍ ଏବଂ ମଲ୍ଟିପ୍ଲେକ୍ସଡ୍ କନେକ୍ସନ୍ ପୁନର୍ବ୍ୟବହୃତ ହୁଏ; ମିଡିଲ୍ୱେର୍ Rust 2024 ର `AsyncFn` ଦ୍ୱାରା ସମ୍ବୋଧିତ, ସମଗ୍ର ଚେନ୍ କମ୍ପାଇଲ୍-ଟାଇମ୍‌ରେ ମୋନୋର୍ମାଇଜ୍ଡ, `Box<dyn ...>` ଉତ୍ପନ୍ନ ହୁଏ ନାହିଁ।

## ପ୍ରଦର୍ଶନ ମୂଲ୍ୟାଙ୍କନ

${ ./bench.md }

## ମୂଳ ଲକ୍ଷଣ

- ସିଂଗଲ-କୋର ଲକ୍-ମୁକ୍ତ: କନେକ୍ସନ୍ ପୁଲ୍, ସ୍ଟ୍ରୀମ୍ ଟେବଲ୍, ଟ୍ରାଫିକ୍ ୱିଣ୍ଡୋ ସମସ୍ତେ ଥ୍ରେଡ୍-ଅନୁପ୍ରସ୍ଥତା ଅନୁଯାୟୀ ମଡେଲ୍ କରାଯାଏ, କୋର-ପାର୍ସ୍ୱେ ସେଆର ନହୁଏ।
- କନେକ୍ସନ୍ ପୁନର୍ବ୍ୟବହାର: HTTP/1.1 ଆଇଡଲ୍ କନେକ୍ସନ୍ ଘଟଣା ଅନୁଯାୟୀ ରିକୋଭରୀ ହୁଏ, `keep-alive` ରେସ୍ପନ୍ସ ଶୂନ୍ୟ ହେବା ପରେ ସ୍ୱୟଂସ୍ୱଳମ୍ ଭାବେ ପୁଲ୍‌କୁ ଫେରେ; HTTP/2 କନେକ୍ସନ୍ ଘଟଣା ଅନୁଯାୟୀ ସ୍ଥାୟୀ ଭାବେ ରହେ ଏବଂ ପୁନର୍ବ୍ୟବହୃତ ହୁଏ।
- ପ୍ରୋଟୋକଲ୍ ସ୍ୱୟଂସ୍ୱଳମ୍ ନିଗୋସିଏସନ୍: TLS `AlpnPolicy` ଅନୁଯାୟୀ `h2` ଏବଂ `http/1.1` ପ୍ରଦାନ କରେ, ହ୍ୟାନ୍ସହେକ୍ ପରେ `alpn_protocol` ଅନୁଯାୟୀ ମଲ୍ଟିପ୍ଲେକ୍ସିଂ କିମ୍ବା ମେସେଜ୍ କନେକ୍ସନ୍ ବାଛି; ପ୍ଲେଇନ୍‌ଟେକ୍ସଟ୍‌ରେ HTTP/2 ପ୍ରିଅର୍-କ୍ନୋଲେଜ୍ ସିଧାସଳଖ ବ୍ୟବହାର କରାଯାଏ।
- ଜିରୋ-କପ୍ ଉପଲୋଡ: `.body_file(file, offset, len)` ପ୍ଲେଇନ୍‌ଟେକ୍ସଟ୍ କିମ୍ବା କର୍ନେଲ୍-ଅଫ୍ଲୋଡ୍ କନେକ୍ସନ୍‌ରେ `send_file` ଦ୍ୱାରା ଯାଏ; ଯୁଜର-ସ୍ପେସ୍ TLS‌ରେ ସ୍ୱୟଂସ୍ୱଳମ୍ ଭାବେ ଏନକ୍ରିପ୍ଟେଡ୍ ରିଡ୍-ୱାଇଟ୍‌କୁ ଫେରେ, ରେକର୍ଡ ପ୍ରୋଟେକ୍ସନ କେବେ ନିଷ୍କାସନ କରେ ନାହିଁ।
- ଜିରୋ-କପ୍ ପ୍ରାପ୍ତ: HTTP/2 ର `chunk_managed` ସିଧାସଳଖ ପୁଲ୍ଡ ଫ୍ରେମ୍ ବ୍ଲକ୍ ଫିରାଏ; HTTP/1.1 କନେକ୍ସନ୍ ରିଡ୍ ୱିଣ୍ଡୋଠାରୁ ଏକ ପ୍ରତିକୃତି ରକ୍ରାଏ ତତ୍କାଳ ୱିଣ୍ଡୋ ଫେରାଏ।
- ମୋନୋର୍ମାଇଜ୍ଡ ମିଡିଲ୍ୱେର୍: `AsyncFn`, `Next`, `pipe` ଏବଂ `Middleware` ଜିରୋ-ବକ୍ସିଂ ପାଇପ୍‌ଲାଇନ୍ ଗଠନ କରେ, ରିଟ୍ରେ, ଟାଇମ୍ଆଉଟ୍ ଏବଂ ଓ୍ୱାଥେଣ୍ଟିକେସନ୍ ହେଡର୍ ସମସ୍ତେ କମ୍ପାଇଲ୍-ଟାଇମ୍‌ରେ ଇନଲାଇନ୍ ହୁଏ।
- ସଂକୀର୍ଣ୍ଣ ମେସେଜ୍ ପ୍ରତିରୋଧ: ପରସ୍ପରକୁ ବିରୋଧ କରୁଥିବା `Content-Length`, `Transfer-Encoding` ସହ `Content-Length` ଏକାସାଙ୍ଗରେ ରହିବା, obs-fold ଭଳି ରିକ୍ୱେଷ୍ଟ ସମର୍ଡିଂ ଝିଂକ୍ଷା ସମସ୍ତେ ପ୍ରତ୍ୟାକ୍ଷ ହୁଏ।
- ବିକଳ୍ପିକ JSON: କେବଳ `json` ଫିଚର୍ ସକ୍ରିୟ ହେଲେ `sonic-rs` ସମାବେଶିତ ହୁଏ, ଡିଫଲ୍ଟ ବାଲ୍ଡରେ JSON ନିର୍ଭରତା ନାହିଁ।
- ଡିଫଲ୍ଟ କଣ୍ଟେନ୍ଟ ନିଗୋସିଏସନ୍ ଓ ଷ୍ଟ୍ରିମିଂ ଡିକମ୍ପ୍ରେସନ୍: କଲ୍ଲର୍ ସ୍ପଷ୍ଟ ଭାବେ `accept-encoding` ଘୋଷଣା କରିନଥିଲେ ଏବଂ `Range`/`HEAD` ବ୍ୟବହାର କରିନଥିଲେ, ସ୍ୱୟଂଚାଳିତ ଭାବେ `zstd, br, gzip` ପଠାଯାଏ; ରେସ୍ପନ୍ସ ବଡି `chunk_managed`, `into_buf` ଏବଂ `json` ରେ ଇନକ୍ରିମେଣ୍ଟାଲି ଡିକୋଡ୍ ହୁଏ; `auto_decompress(false)` ମୂଳ କମ୍ପ୍ରେସଡ୍ ବାଇଟ୍ ରଖେ, ଡିକମ୍ପ୍ରେସନରେ ବିଫଳ ହେଲେ କନେକ୍ସନ୍ ପୋଇସନ୍ ହୁଏ ଏବଂ ପୁଲ୍‌ରେ ଫେରେ ନାହିଁ। `compress` ଫିଚର୍ ଡିଫଲ୍ଟରେ ଓନ୍ ରହିଛି।

## ବ୍ୟବହାର ଏବଂ ଇଣ୍ଟରଫେସ୍

ନିମ୍ନଲିଖିତ ଉଦାହରଣ `examples/req_basic.rs` ସହ ସମ୍ବନ୍ଧିତ, ନିର୍ଦ୍ଦିଷ୍ଟ ସିମୁଲେସନ୍ ବିକେଣ୍ଡ ଉପରେ କିପ୍-ଆଲାଇଭ୍ ସର୍ଭର ଆରମ୍ଭ କରେ, କ୍ରମାକ୍ରମେ ରିଟ୍ରେ ମିଡିଲ୍ୱେର୍, ଓ୍ୱାଥେଣ୍ଟିକେସନ୍ ହେଡର୍ ମିଡିଲ୍ୱେର୍, ଥ୍ରେଡ୍-ଲୋକାଲ୍ `get`/`post` ଏବଂ `into_buf` ଦର୍ଶାଏ।

```rust
//! ନିର୍ଦ୍ଦିଷ୍ଟ ସିମୁଲେସନ୍ ବିକେଣ୍ଡ ଉପରେ ଚାଳିତ HTTP/1.1 ଡିମୋ।
//!
//! ପ୍ରୋଗ୍ରାମ ପ୍ରଥମେ ପ୍ରକ୍ରିୟା-ଭିତରରେ କିପ୍-ଆଲାଇଭ୍ ସର୍ଭର ଆରମ୍ଭ କରେ, ଉଦ୍ଦିଷ୍ଟ ଭାବେ ପ୍ରଥମ ରେସ୍ପନ୍ସକୁ କଟାଏ ଯାହାକୁ ରିଟ୍ରେ ମିଡିଲ୍ୱେର୍‌କ' ଦିଏ,
//! ତାପରେ ଟାଇପ୍ଡ କ୍ଲାଏଣ୍ଟ ଏବଂ ଥ୍ରେଡ୍-ଲୋକାଲ୍ କଂଭିନିଏନ୍ସ୍ ଫଙ୍ଗ୍ସନ୍ ମାଧ୍ୟମରୁ ଅନୁକ୍ରମେ ରିକ୍ୱେଷ୍ଟ ପଠାଏ।
//! ସମଗ୍ର ପ୍ରକ୍ରିୟାରେ ପ୍ରକୃତ ସକେଟ୍ ଛୁଆଇବା ହୁଏ ନାହିଁ, ତେଣୁ କୌଣସି ପ୍ଲାଟଫର୍ମରେ ତୁରନ୍ତ ଚାଲାଯାଏ।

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

/// ଡିମୋ ସର୍ଭରର ଏକଥାର ପ୍ରତି ଶୀର୍ଷ ବାଇଟ୍ ସଂଖ୍ୟା।
const READ_CHUNK: usize = 4096;

/// କନେକ୍ସନ୍ ସାଧାରଣ ହେବା ପରେ ସର୍ଭର ଫିରାଇଥିବା ରେସ୍ପନ୍ସ ବଡି।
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

    // ପ୍ରଥମ ରିକ୍ୱେଷ୍ଟ କଟାଯାଇଥିବା ରେସ୍ପନ୍ସ ସହ ଦେହାଏ, ରିଟ୍ରେ ମିଡିଲ୍ୱେର୍ ଏକ ନୂତନ କନେକ୍ସନ୍ ଖୋଲି ସଫଳ ହୁଏ।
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

    // ହେଡର୍ ମିଡିଲ୍ୱେର୍ ସାଧାରଣ ରିକ୍ୱେଷ୍ଟରେ ଗୋଟିଏ ଫିଲ୍ଡ ଅନ୍ତର୍ଭୁକ୍ତ କରେ।
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // କଂଭିନିଏନ୍ସ୍ ପାଥ୍ ଥ୍ରେଡ୍-ଲୋକାଲ୍ ଡିଫଲ୍ଟ କ୍ଲାଏଣ୍ଟ ବ୍ୟବହାର କରେ।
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

    // ମିଡିଲ୍ୱେର୍ କନ୍ସ୍ଟ୍ରକ୍ଟର କେବଳ ସାଧାରଣ ମାତ୍ରା; ଏହି ଲାଇନ୍ କେବଳ କ୍ଲାଏଣ୍ଟ ରଖି ନାହିଁ ଲେଉଆ ହେଡର୍ ହେଲ୍ପର ମାତ୍ରା ଗଠନ ଦର୍ଶାଏ।
    let _mid = header_mid("x-example", "value");
  });
}

/// ଅଧିକ ବାଇଟ୍ ପଢ଼ି `buf`‌ରେ ଲେଖେ, ଇନପୁଟ୍ ଶେଷ ହେଲେ `false` ଫିରାଏ।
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

/// ଏକ ରିକ୍ୱେଷ୍ଟ ହେଡର୍ ପଢ଼ି ଓହାର ଦୈର୍ଘ୍ୟ ଫିରାଏ।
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

/// କିପ୍-ଆଲାଇଭ୍ ରିକ୍ୱେଷ୍ଟ ସେଭା କରେ; ପ୍ରଥମ ରେସ୍ପନ୍ସ ଉଦ୍ଦିଷ୍ଟ ଭାବେ କଟାଯାଏ।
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

## ଫିଚର ଗେଟିଂ

ଡିଫଲ୍ଟ ଭାବେ କୌଣସି ବିକଳ୍ପିକ ନିର୍ଭରତା ସକ୍ରିୟ ନହୁଏ।

- `json`: `sonic-rs` କୋଡିଂ-ଡିକୋଡିଂ ସକ୍ରିୟ କରେ, `.json_body()`, `Response::json()` ଏବଂ `DefaultResponse::json()` ଯୋଗ କରେ।
- `tls`: `hio_tls`, `rustls` ଓ `webpki-roots` ସକ୍ରିୟ କରେ, HTTPS, ନିର୍ମିତ Mozilla ରୁଟ୍ ସର୍ଟିଫିକେଟ୍, ALPN ନିରୂପଣ, `ClientBuilder::with_tls_cfg` ଓ `with_root_cert` ଯୋଡ଼େ।

kTLS ର ସ୍ୱାଧୀନ `hio_req` ଫିଚର ନାହିଁ: ଏହା ନିର୍ଭରତା ଗ୍ରାଫ୍ ର `hio_tls/ktls` ଦ୍ୱାରା ନିର୍ଦ୍ଧାରିତ। `Client::ktls_conn_cnt()` ଓ `user_tls_size()` ଇଡଲ୍ କନେକ୍ସନ୍ ର ଅଫଲୋଡ୍ ସ୍ଥିତି ରିପୋର୍ଟ କରେ।

`Cargo.toml` ର ନିର୍ଭରତାରେ ଆବଶ୍ୟକ ଅନୁଯାୟୀ ଖୋଲନ୍ତୁ, ଯଥା ଏକସାଙ୍ଗରେ JSON ଏବଂ TLS ସକ୍ରିୟ: `features = ["json", "tls"]`।

## କ୍ଲାଏଣ୍ଟ

`ClientBuilder::new(driver)` ଏକ ଡ୍ରାଇଭର ଗ୍ରହଣ କରେ, ବାଲ୍ଡ ପରେ କ୍ଲୋନ୍-ସମର୍ଥ `Client` ପାଆଆଯାଏ। କ୍ଲୋନ୍ କେବଳ ଗୋଟିଏ ରେଫେରେନ୍ସ କାଉଣ୍ଟ ବଢ଼ାଏ, ସମସ୍ତ ହ୍ୟାଣ୍ଡଲ୍ କନେକ୍ସନ୍ ପୁଲ୍, ରିଜୋଲ୍ଭର ଏବଂ TLS ସଂଲଗ୍ନ ସେଆର କରେ।

`Client<D, C = SystemClock>` ଓ `ClientBuilder<D, C = SystemClock>` ର କ୍ଲକ୍ ଜେନେରିକ୍ ପାରାମିଟର, ଡିଫଲ୍ଟରେ ସିଷ୍ଟମ୍ କ୍ଲକ୍ ବ୍ୟବହାର କରେ।

ସାଧାରଣ ସଂଲଗ୍ନ:

- `with_timeout(Duration)`: ସମଗ୍ର ରିକ୍ୱେଷ୍ଟର ଡିଫଲ୍ଟ ଟାଇମ୍‌ଲିମିଟ୍, `.timeout()` ରିକ୍ୱେଷ୍ଟ ଅନୁଯାୟୀ ଓଭରାଇଡ୍ କରାଯାଇପାରେ।
- `with_read_timeout(Duration)`: ଏକକ ପଢ଼ା ଇଡଲ୍ ଟାଇମ୍ଆଉଟ୍, ଡିଫଲ୍ଟ `None`; TLS ହ୍ୟାଣ୍ଡଶେକ୍, ରିସ୍ପନ୍ସ ହେଡର ଓ ରିସ୍ପନ୍ସ ବଡି ଚଙ୍କ୍ ରିସିଭିଂ କୁ ଅତିଦୃଷ୍ଟ କରେ, ପ୍ରତିଥର ତଥ୍ୟ ପ୍ରାପ୍ତି ସମୟରେ ସ୍ୱୟଂସ୍ଫୂରକ ରିସେଟ୍, HTTP/2 ନୀର୍ବ କୁତର କନେକ୍ସନ୍ ସ୍ୱୟଂସ୍ଫୂରକ ବନ୍ଦ କରି ବାହାର କରିବ, `.read_timeout()` ପ୍ରତି ଅନୁରୋଧ ଅନୁସାରେ ଅତିଦୃଷ୍ଟ ହୋଇପାରେ।
- `with_pool_cfg(PoolCfg)`: ପ୍ରତ୍ୟେକ ଘଟଣା ଏବଂ ସମସ୍ତର ଆଇଡଲ୍ କନେକ୍ସନ୍ ଅଧିକଷ୍ମ, ଆଇଡଲ୍ ସର୍ଭାଇଭଲ୍ ଟାଇମ୍।
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` କିମ୍ବା `H2PriorKnowledge`。
- `with_max_redirect(u32)`: ଡିଫଲ୍ଟ 5; 0 ଧରିଲେ ରିଡାଇରେକ୍ଟ ଅନୁସରଣ ନହୁଏ।
- `with_resolver(Resolver)`: ଡିଫଲ୍ଟ DNS ରିଜୋଲଭର୍ ପ୍ରତିସ୍ଥାପନ (ଡିଫଲ୍ଟରେ `load_system_cfg` ଦ୍ୱାରା ସିଷ୍ଟମ୍ DNS କନଫିଗୁରେସନ୍ ଲୋଡ୍ ହୁଏ)।
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: ଇଡଲ୍ ଟାଇମଷ୍ଟ୍ୟାମ୍ପ ପାଇଁ ବ୍ୟବହୃତ କ୍ଲକ୍ ପ୍ରତିସ୍ଥାପନ କରେ, ଓ ବ୍ଲଡର୍ ର କ୍ଲକ୍ ପାରାମିଟର `C2` ରେ ବଦଳାଇ; ଡିଟର୍ମିନିଷ୍ଟିକ୍ ଟେଷ୍ଟରେ ସିମୁଲେଟେଡ୍ ଡ୍ରାଇଭର୍ ପାସ୍ କରାଯାଏ।
- `with_tls_cfg(ClientConfig)`: କଲର୍ ଦ୍ୱାରା ନିର୍ମିତ ସମ୍ପୂର୍ଣ୍ଣ rustls କନଫିଗୁରେସନ୍ ବ୍ୟବହାର କରେ (ନିର୍ମିତ ରୁଟ୍ ସର୍ଟିଫିକେଟ୍ ପ୍ରତିସ୍ଥାପନ); ବନେବା ସମୟରେ ମଧ୍ୟ `alpn_protocols` ଅତିଦୃଷ୍ଟ କରି ଟ୍ରାଫିକ୍ କି କି ଅନୁବାଦ ସକ୍ରିୟ କରେ।
- `with_root_cert(der)`: ନିର୍ମିତ Mozilla ରୁଟ୍ ସର୍ଟିଫିକେଟ୍ (`webpki-roots`) ଉପରେ ଏକ DER ଟ୍ରଷ୍ଟ୍ ଆଙ୍କର ଯୋଡ଼େ।

ଡିଫଲ୍ଟରେ ନିର୍ମିତ Mozilla ରୁଟ୍ ସର୍ଟିଫିକେଟ୍ (`webpki-roots`) ସକ୍ରିୟ, ସାଧାରଣ HTTPS ସାଇଟ୍ କୁ ପ୍ରତ୍ୟକ୍ଷ ଅନୁରୋଧ ପାଇଁ ଅତିରିକ୍ତ କନଫିଗୁରେସନ୍ ଆବଶ୍ୟକ ନାହିଁ; ସ୍ୱ-ସାକସିନିଆଡ୍ କିମ୍ବା ପ୍ରାଇଭେଟ୍ CA ଆବଶ୍ୟକ ହେଲେ, `.with_root_cert(der)` ଡାକି ଟ୍ରଷ୍ଟ୍ ଆଙ୍କର ଯୋଡ଼ିବ, କିମ୍ବା `.with_tls_cfg(cfg)` ଦ୍ୱାରା ସମ୍ପୂର୍ଣ୍ଣ କଷ୍ଟମାଇଜଡ୍ କନଫିଗୁରେସନ୍ ବ୍ୟବହାର କରିବ।

```rust
// ନିର୍ମିତ ରୁଟ୍ ସର୍ଟିଫିକେଟ୍ ଦ୍ୱାରା ପବ୍ଲିକ୍ HTTPS ପ୍ରବେଶ କରେ; ପ୍ରାଇଭେଟ୍ CA ପାଇଁ .with_root_cert(der) ଡାକି ଟ୍ରଷ୍ଟ୍ ଆଙ୍କର ଯୋଡ଼ିପାରିବ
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

`Client` `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ଓ `request(method, url)` ପ୍ରଦାନ କରେ। `RequestBuilder<'a, D, C>` ର ସମସ୍ତ ମେଥଡ୍ ଚେନ୍ ହୁଅନ୍ତି, URL ଓ ଫିଲ୍ଡ `Cow` ଦ୍ୱାରା କଲର୍ ଇନପୁଟ୍ ଭେଲୋ କରେ:

- `header(name, value)`: ଫିଲ୍ଡ ଯୋଡ଼େ, ନାମ ସମସ୍ତ ହରାଫ୍ ଡିଭିଜନ୍ କୁ ପରିଣତ ହୁଏ; ନାମ ଓ ମାନ `&str` ଭେଲୋ ହୋଇପାରିବ, ୮ ଟି ଫିଲ୍ଡଠାରୁ କମ୍ ହେଲେ ଇନଲାଇନ୍ ରଖାଯାଏ।
- `body_buf(impl IoBuf)`: ଦୃଶ୍ୟମାନ ପ୍ରାବଳ୍ପକୁ ମେମୋରୀ ବଡିରେ ପ୍ରତିକୃତି କରେ।
- `body_local(LocalBuf)`: ମେମୋରୀ ବଡି ସିଧାସଳଖ ହସ୍ତାନ୍ତର କରେ, ଆଉ ପ୍ରତିକୃତି ନାହିଁ।
- `body_file(file, offset, len)`: ଫାଇଲ୍ ରାଂଜ୍ ଡିଫୋ ରିକ୍ୱେଷ୍ଟ ବଡି ଭାବେ ଦିଏ।
- `timeout(Duration)`: ଏହି ରିକ୍ୱେଷ୍ଟର ଟାଇମ୍‌ଲିମିଟ୍ ଓଭରାଇଡ୍ କରେ।
- `read_timeout(Duration)`: ଏହି ଅନୁରୋଧର ପଢ଼ା ଇଡଲ୍ ଟାଇମ୍ଆଉଟ୍ ଅତିଦୃଷ୍ଟ କରେ।
- `json_body(&T)`: JSON ବଡିରେ ସିରିଆଲାଇଜ୍ କରେ ଏବଂ କଣ୍ଟେନ୍ଟ ଟାଇପ୍ ସେଟ୍ କରେ।
- `send()`: ଡିଫଲ୍ଟ ପାଇପ୍‌ଲାଇନ୍ ଦ୍ୱାରା ପଠାଏ।
- `send_with(mid)`: `Client::execute` ବାହାରେ ଆଉ ଏକ ମିଡିଲ୍ୱେର୍ ଲେୟାର ପକାଏ।
- `into_request()`: କେବଳ URL ପାର୍ସ୍ କରି `Request` ଫିରାଏ, କଷ୍ଟମ୍ ସର୍ଭିସ୍ ଗଠନ ପାଇଁ ସୁବିଧାଯୋଗ୍ୟ।

`Response` ପ୍ରଦାନ କରେ:

- `status()`: `StatusCode`, `as_u16()` ଓ `reason()` ପଢ଼ିହେବ, ଏବଂ `is_success()` / `is_bodyless()` ଦ୍ୱାରା କାଟେଗରୀ ନିର୍ଦ୍ଧାରଣ କରାଯାଏ।
- `header(name)`: ନାମ ଅନୁଯାୟୀ ପ୍ରଥମ ଫିଲ୍ଡ ଖୋଜେ, କେସ୍-ଇନସେନ୍ସିଟିଭ୍।
- `header_li()`: ସମସ୍ତ ଫିଲ୍ଡକୁ ଲାଇନ୍ କ୍ରମରେ ଟ୍ରାଭର୍ସ କରୁଥିବା ଜିରୋ-ଆଲୋକେସନ୍ ଇଟେରେଟର୍ ପ୍ରତିଦାନ କରେ।
- `chunk_managed()`: ପରବର୍ତ୍ତୀ `LocalBuf` ଚଙ୍କ୍ ଫିରାଏ, ଶେଷରେ `None` ଫିରାଏ।
- `into_buf()`: ବାକି ରିସ୍ପନ୍ସ ବଡିକୁ ଏକ `LocalBuf` ରେ ସଂଗଠନ କରେ। ଡିଫଲ୍ଟ କ୍ଲାଇଣ୍ଟ ରିସ୍ପନ୍ସ ପୂର୍ଣ୍ଣ ରିସ୍ପନ୍ସ ବଡି ଅଧିକାର କରିଛି, ଏହାର `into_buf()` ସିଙ୍କ୍ରୋନସ୍ ଭାବେ ବଫର୍ ପ୍ରତିଦାନ କରେ, `Result` ଲପେଟ୍ ନହୁଏ।
- `json::<T>()`: ବାକି ରେସ୍ପନ୍ସ ବଡିକୁ JSON ରୁ ଡିକୋଡ୍ କରେ।
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: ପରବର୍ତ୍ତୀ ରିସ୍ପନ୍ସ ବଡି ରିସିଭିଂ ପାଇଁ ଇଡଲ୍ ଟାଇମ୍ଆଉଟ୍ ପଢ଼ିବା କିମ୍ବା ଡାଇନାମିକ୍ ଭାବେ ସ୍ଥିର କରିବା।

ଅନୁରୋଧ ବଡି, ମେଥଡ୍, ସ୍ଟାଟସ୍ କୋଡ୍ ଓ ହେଡର ପ୍ରକାର ଯଥାକ୍ରମେ `Body`, `Method`, `StatusCode` ଓ `HeaderPair`; `Method` ଓ `StatusCode` `hio_http_base::vocab` ରୁ ଆସିଛି, ସର୍ଭର ସହିତ ଏକ କପି ସେୟାର୍। ପ୍ରସାରଣ ମେଥଡ୍ `custom_method(name)` RFC 9110 ର ଟୋକେନ୍ ସିଣ୍ଟ୍ୟାକ୍ସ ଅନୁସାରେ ମଞ୍ଜୁର କରେ, ମେଥଡ୍ ଭେରିଆଣ୍ଟ ଓ ମୂଳ ଟୋକେନ୍ ପ୍ରତିଦାନ କରେ; ବ୍ଲଡର୍ ର `method(name)` ସିଧାସଳଖ ମେଥଡ୍ ପ୍ରତିସ୍ଥାପନ କରେ।

## ମିଡିଲ୍ୱେର୍

ମିଡିଲ୍ୱେର୍ `AsyncFn` ଉପରେ ଆଧାରିତ: ସର୍ଭିସ୍ କୌଣସି `AsyncFn(Request) -> Result<Response>`, ମିଡିଲ୍ୱେର୍ `AsyncFn(Request, Next<&S>) -> Result<Response>`। `pipe` ଦ୍ୱୟକୁ ସମ୍ବୋଧିତ, `Middleware` ସମ୍ବୋଧିତ ଫଳାଫଳକୁ ଆଉ ଲେୟାର୍‌ରେ ପକାଏ, ସମଗ୍ର ଚେନ୍‌ରେ ଡାଇନାମିକ୍ ଡିସ୍ପାଚ୍ ନାହିଁ।

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

ସଂଲଗ୍ନ ସଂରକ୍ଷଣ ଆବଶ୍ୟକ ମିଡିଲ୍ୱେର୍ ପାଇଁ `Mid` ପ୍ରୟୋଗ କରାଯାଏ: ଓହାର `run` ମାଥ୍ଡ୍ ଆନ୍ତର୍ବିହîn ସର୍ଭିସ୍‌କୁ ଜେନେରିକ୍ ପ୍ରାମାନିକ ଭାବେ ଆହୁରି, ତେଣୁ ହେଲ୍ପର ଫଙ୍ଗ୍ସନ୍ ସ୍ପଷ୍ଟ ସର୍ଭିସ୍ ଟାଇପ୍ ନାମକରନ୍ତି ନାହିଁ, ସମ୍ପୂର୍ଣ୍ଣ ଭାବେ ମୋନୋର୍ମାଇଜ୍ଡ ହୁଏ।

- `retry_mid(RetryCfg)`: କେବଳ ଇଡିଓଟେନ୍ଟ ମେଥଡ୍ ପୁନରୁଚ୍ଚୟ କରେ; ଡିଫଲ୍ଟରେ ଦୁଇଥର ପୁନରୁଚ୍ଚୟ। `RetryCfg` `with_max_retry`, `with_delay` ଓ `with_backoff` ସମର୍ଥନ କରେ, ନିର୍ମିତ ନିର୍ଦ୍ଧାରଣ `UnexpectedEof`, କନେକ୍ସନ୍ ରିସେଟ୍, ବ୍ରୋକେନ୍ ପାଇପ୍ ଓ ଟାଇମ୍ଆଉଟ୍ କୁ ଅବମୁଖ୍ୟ କରେ। ରିସ୍ପନ୍ସ ବଡି ରିପ୍ଲେ-ଅସମର୍ଥ ଅନୁରୋଧ (ଯେପରି ଖୋଲିଥିବା ଫାଇଲ୍) ପୁନରୁଚ୍ଚୟ ନହୁଏ।
- `timeout_mid(Duration)`: ଏକକ ପ୍ରୟତନର ଟାଇମ୍‌ଲିମିଟ୍, ଟାଇମ୍ଆଉଟ୍ ହେଲେ `ReqError::Timeout` ଫିରାଏ।
- `header_mid(name, value)`: ଫିଲ୍ଡ ଅନୁପସ୍ଥିତ ଥିଲେ ଅନ୍ତର୍ଭୁକ୍ତ କରେ।
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` ଅନ୍ତର୍ଭୁକ୍ତ କରେ।

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` ମୂଳ `AsyncFn` ମିଡିଲ୍ୱେର୍ ସହ ଡକାଏ, `Middleware::with_mid` `Mid` କନ୍ସ୍ଟ୍ରକ୍ଟର ସହ ଡକାଏ, ଦ୍ୱୟ ପରସ୍ପର ପରିବର୍ତ୍ତେ ଚେଇନ୍ଡ୍ ଗଠନ କରିପାରେ।

## ଥ୍ରେଡ୍-ଲୋକାଲ୍ ଡିଫଲ୍ଟ କ୍ଲାଏଣ୍ଟ

`install_default_client(client)` ଏକ ସ୍ପଷ୍ଟ କ୍ଲାଏଣ୍ଟକୁ ବର୍ତ୍ତମାନ ଥ୍ରେଡ୍‌ରେ ସ୍ଥାପନ କରେ, `clear_default_client()` ସ୍ଵଚ୍ଛ କରେ। ତାପରେ ଫ୍ରି ଫଙ୍ଗ୍ସନ୍ ସିଧାସଳଖ ଡକାଯାଇପାରେ, କ୍ଲାଏଣ୍ଟ ସ୍ପଷ୍ଟ ଭାବେ ରଖିବା ଆବଶ୍ୟକ ନାହିଁ:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

ଫ୍ରୀ ଫଙ୍କସନ୍ମାନ `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ଓ `request(method, url)` ରହିଛି, `DefaultRequestBuilder` ପ୍ରତିଦାନ କରେ, ପଠାଯିବା ପରେ `DefaultResponse` ପ୍ରାପ୍ତ ହୁଏ। ଡିଫଲ୍ଟ ସ୍ଲଟ୍ `thread_local! { LazyCell<RefCell<Option<...>>> }` ଦ୍ୱାରା ରକ୍ଷା ହୁଏ, ବ୍ୟବହାର ନହେଲେ ଆଲୋକେସନ୍ ନାହିଁ।

ଏହି କଂଭିନିଏନ୍ସ୍ ପାଥ୍ ସ୍ପଷ୍ଟ ଡ୍ରାଇଭର ଟାଇପ୍ ଅସତ୍ ସାଧାରଣ କରାବଶ୍ୟ, ତେଣୁ ପ୍ରତ୍ୟେକ ଡକ୍‌ରେ ଏକ ଲୋକାଲ୍ ଫ୍ୟୁଚର୍ ବକ୍ସେଡ୍ ହୁଏ; ଟାଇପ୍ଡ `Client` ଏବଂ ସମଗ୍ର ମିଡିଲ୍ୱେର୍ ପାଇପ୍‌ଲାଇନ୍ ଜିରୋ-ବକ୍ସିଂ ରକ୍ଷା କରେ। କ୍ଲାଏଣ୍ଟ ସ୍ଥାପିତ ନହେଲେ ପଠାୟ `ReqError::NoDefaultClient` ଫିରାଏ।

## କନେକ୍ସନ୍ ପୁନର୍ବ୍ୟବହାର ଏବଂ ପ୍ରୋଟୋକଲ୍ ନିଗୋସିଏସନ୍

HTTP/1.1 କନେକ୍ସନ୍ ସାଇଟ୍ ଅନୁସାରେ `ConnPool` ରେ ରଖାଯାଏ। ରିସ୍ପନ୍ସ ବଡି ସମ୍ପୂର୍ଣ୍ଣ ଖାଲି ହୋଇ ଓ `keep-alive` ପ୍ରଭାବଶାଳୀ ହେଲେ, ଲିଜ୍ `mark_reusable` ଦ୍ୱାରା ପୁଲ୍ କୁ ଫେରେ; ଅନୁରୋଧ ହେଡରରେ `Connection: close` ଥିଲେ ରିସ୍ପନ୍ସ ପର୍ୟ୍ୟାୟ କନେକ୍ସନ୍ ଘୋଷଣା କଲେ ମଧ୍ୟ ପୁଲ୍ କୁ ନଫେରିବ, ଆଗରୁ ଟିପିଦେଇ, ପ୍ରୋଟୋକୋଲ୍ ତ୍ରୁଟି କିମ୍ବା ଟାଇମ୍ଆଉଟ୍ ହୋଇଥିବା କନେକ୍ସନ୍ ସିଧା ବନ୍ଦ ହୁଏ। ଏକ୍ଜେକ୍ୟୁଟର୍ ଉପରେ 1 Hz ରିକ୍ଲେମ୍ ହୁକ୍ ଏକ୍ସପାଇରିଡ୍ ଇଡଲ୍ କନେକ୍ସନ୍ ସଫା କରେ, `Client::idle_conn_cnt()`, `idle_site_cnt()` ଦ୍ୱାରା ପୁଲ୍ ସ୍ଥିତି ପର୍ଯ୍ୟବେକ୍ଷଣ କରାଯାଏ; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` ଓ `driver` ବାକି ପର୍ଯ୍ୟବେକ୍ଷଣ ପ୍ରବେଶ ମାର୍ଗ।

HTTP/2 କନେକ୍ସନ୍‌ଗୁଡ଼ିକୁ ସାଇଟ୍ ଅନୁସାରେ ସିଙ୍ଗଲ-କୋର୍ ମ୍ୟାପ୍‌ରେ ସଂରକ୍ଷିତ ରଖାଯାଏ; ସମାନ କନେକ୍ସନ୍‌ରେ ଥିବା ଏକାଧିକ ରିକ୍ୱେଷ୍ଟ ପ୍ରତ୍ୟେକ ନିଜସ୍ୱ ସ୍ୱାଧୀନ `H2Stream` ରଖେ। କନେକ୍ସନ୍‌କୁ `GOAWAY` ମିଳିଲେ, ଟ୍ରାନ୍ସଫର ବିଫଳ ହେଲେ କିମ୍ବା ବନ୍ଦ ହେଲେ, ପରବର୍ତ୍ତୀ ଲୁକ୍ଅପ୍‌ରେ ଏହାକୁ ହଟାଇ ଆବଶ୍ୟକତାନୁସାରେ ନୂଆ କନେକ୍ସନ୍ ସୃଷ୍ଟି କରାଯାଏ; ମ୍ୟାପ୍‌ରେ ସାଇଟ୍‌ର ସର୍ବାଧିକ ସୀମା ରହିଛି, ଏହା ଅତିକ୍ରମ ହେଲେ ପ୍ରଥମେ ଅନୁପଲବ୍ଧ କନେକ୍ସନ୍‌ଗୁଡ଼ିକୁ ବାଦ୍ ଦିଆଯାଏ। କନକର୍ରେଣ୍ଟ ଷ୍ଟ୍ରିମ୍ ସଂଖ୍ୟା RFC 9113 §5.1.2 ଅନୁସାରେ ରେଜିଷ୍ଟରଡ୍ ଷ୍ଟ୍ରିମ୍‌ଗୁଡ଼ିକୁ ଗଣନା କରାଯାଏ: ସ୍ଥାନୀୟ ଭାବେ `END_STREAM` ପଠାଯାଇଥିବା ଷ୍ଟ୍ରିମ୍‌କୁ ଆଉ ମଧ୍ୟ half-closed ଭାବେ ଗଣାଯାଏ, ଏବଂ ରେସ୍ପନ୍ସ ଦିଗଟି ମଧ୍ୟ ଶେଷ ନହେବା ପର୍ଯ୍ୟନ୍ତ ପ୍ରତିପକ୍ଷର କୋଟା ଦଖଲ କରିଥାଏ। `1xx` ଇଣ୍ଟରମିଡିଏଟ୍ ରେସ୍ପନ୍ସଗୁଡ଼ିକୁ ଫିଙ୍ଗି ଦିଆଯାଏ ଏବଂ କନକର୍ରେନସି ସୀମାରେ ଗଣନା କରାଯାଏ ନାହିଁ; `END_STREAM` ଥିବା `1xx` ଏବଂ 8ଟିରୁ ଅଧିକ `1xx` ଉଭୟକୁ ଷ୍ଟ୍ରିମ୍ ଏରର ଭାବେ ରିସେଟ୍ କରାଯାଏ; `te` କେବଳ ମୂଲ୍ୟ `trailers` ହେଲେ ଫରୱାର୍ଡ କରାଯାଏ, ଅନ୍ୟା କନେକ୍ସନ୍-ସମ୍ବନ୍ଧୀୟ ଫିଲ୍ଡଗୁଡ଼ିକ ଅନଲାଇନ୍ ହୁଏ ନାହିଁ। ବନ୍ଦ ହୋଇସାରିଥିବା ଷ୍ଟ୍ରିମ୍‌ରେ ଡେରିରେ ଆସୁଥିବା `DATA` ଏବେ ମଧ୍ୟ କନେକ୍ସନ୍ ୱିଣ୍ଡୋରେ ଗଣନା ହୁଏ; ଏହାର କୋଟା ସାଧାରଣ ରିସିଭ୍ ପାଥ୍ ପରି ଅର୍ଧ-ୱିଣ୍ଡୋ ଆକାରରେ ବାଚ୍‌ରେ ଫେରାଯାଏ, ଫ୍ରେମ୍-ବି-ଫ୍ରେମ୍ ଭାବେ `WINDOW_UPDATE` ବଢ଼ାଏ ନାହିଁ।

ପ୍ରୋଟୋକଲ୍ ବାଛିବା ସମୟରେ:

- ପ୍ଲେଇନ୍‌ଟେକ୍ସଟ୍ ସହ `H2PriorKnowledge`: ସିଧାସଳ୍କେ `TcpStream` ଭାଗିତ, HTTP/2 ପ୍ରିଅର୍-କ୍ନୋଲେଜ୍ ପଠାଏ।
- ପ୍ଲେଇନ୍‌ଟେକ୍ସଟ୍ ସହ ଅନ୍ୟ ନୀତି: HTTP/1.1 ବ୍ୟବହାର।
- TLS: ହ୍ୟାଣ୍ଡସେକ୍ ପରେ ALPN ପଢ଼ାଯାଏ; `h2` ଉପରେ ସହମତି ହେଲେ TLS ଷ୍ଟ୍ରିମ୍‌କୁ ବିଭକ୍ତ କରି HTTP/2ରେ ପ୍ରବେଶ କରାଯାଏ; `H2PriorKnowledge` ଉପରେ `h2` ସହମତି ନହେଲେ ସିଧାସଳଖ ପ୍ରୋଟୋକଲ୍ ଏରର ଫେରାଯାଏ, ଅନ୍ୟା ଷ୍ଟ୍ରାଟେଜିଗୁଡ଼ିକ HTTP/1.1କୁ ଫିଲ୍‌ବେକ୍ କରନ୍ତି।

URL ହୋଷ୍ଟ IPv4 କିମ୍ବା IPv6 ଲିଟେରାଲ୍ ଥିଲେ ସିଧାସଳ୍କେ କନେକ୍ଟ, DNS ଉତ୍ସର୍ଣ୍ଣ ନହୁଏ; ଅନ୍ୟ ହୋଷ୍ଟ RFC 8305 ର Happy Eyeballs v2 ଅନୁଯାୟୀ ପ୍ରକ୍ରିୟା କରେ: ସମସ୍ତ AAAA ଏବଂ A ଉତ୍ସର୍ଣ୍ଣ, ପାରୀକର୍ମା ଅନୁକ୍ରମେ ସଜାଯାଏ, ପ୍ରତ୍ୟେକ 250 ମିଲିସେକେଣ୍ଡରେ ପରବର୍ତ୍ତୀ କନେକ୍ସନ୍ ଆରମ୍ଭ, ପ୍ରଥମ ସଫଳତା ବିଜୟୀ ଓ ଅନ୍ୟାନ୍ୟ ପ୍ରୟତନ ବାତିଲ୍। ଗୋଟିଏ ପାରୀକର୍ମା ଉତ୍ସର୍ଣ୍ଣ ବିଫଳ କିମ୍ବା ଖାଲି ହେଲେ ଅନ୍ୟ ପାରୀକର୍ମାକୁ ଆଟକାଏ ନାହିଁ।

ରିଡାଇରେକ୍ଟ ଡିଫଲ୍ଟ ଅଧିକଷ୍ମ 5 ଟି, 301, 302, 303, 307, 308 ସମର୍ଥନ। 303 ଏବଂ 301/302 ର ଅଣ-ଆଇଡେମ୍ପୋଟେଣ୍ଟ ରିକ୍ୱେଷ୍ଟ `GET`‌ରେ ରୂପାନ୍ତରିତ ହୁଏ ଏବଂ ରିକ୍ୱେଷ୍ଟ ବଡି ତ୍ୟାଗ, ସହ ସେହି ରିକ୍ୱେଷ୍ଟ ବଡି ବର୍ଣ୍ଣନା କରୁଥିବା ଫିଲ୍ଡ ମଧ୍ୟ କାଟାଯାଏ; 307/308 ମେଥଡ୍ ଏବଂ ପୁନଃବ୍ୟବହାର-ସମର୍ଥ ବଡି ରକ୍ଷା କରେ, ପୁନଃବ୍ୟବହାର ନହେଲେ ରେସ୍ପନ୍ସ ସେହିଭଳି ଫିରାଏ। ତୁଳନାତ୍ମକ `Location` RFC 3986 ଅନୁଯାୟୀ ମିଶ୍ରଣ, `#fragment` ଭଳି ଫ୍ରାଗମେଣ୍ଟ-ମାତ୍ର ରେଫରେନ୍ସ ବର୍ତ୍ତମାନ ପାଥ୍ ଏବଂ ଖୋଜ ଚେନ୍ ରକ୍ଷା କରେ, କ୍ରସ୍-ସୋର୍ସ ଟିପ୍ରିତ `authorization`, `cookie`, `proxy-authorization` ଏବଂ ପୁରୁଣା `host` ଫିଲ୍ଡ କାଟେ। ଟିପ୍ରିଟ୍ ସଂଖ୍ୟା ଶେଷ ହେଲେ `ReqError::TooManyRedirect` ଫିରାଏ; `with_max_redirect` 0 ଧରିଲେ ଅନୁସରଣ ନହୁଏ, ସିଧାସଳ୍କେ `3xx` ରେସ୍ପନ୍ସ ଫିରାଏ।

## ଫାଇଲ୍ ବିନ୍ୟାସ

- `src/client/`: କ୍ଲାଏଣ୍ଟ, ବିଲ୍ଡର୍, ଅନୁରୋଧ ଓ ପ୍ରତିକ୍ରିୟା, ଡିଫଲ୍ଟ କ୍ଲାଏଣ୍ଟ ଓ ପ୍ରୋଟୋକଲ୍ ବଣ୍ଟନ। କାର୍ଯ୍ୟାନୁସାରେ ଏହା `mod.rs` (କ୍ଲାଏଣ୍ଟ କୋର୍ ଓ ପ୍ରୋଟୋକଲ୍ ବଣ୍ଟନ), `builder.rs` (କ୍ଲାଏଣ୍ଟ ନୀତି ଓ TLS କନଫିଗରେସନ୍), `h2_pool.rs` (ମଲ୍ଟିପ୍ଲେକ୍ସ ସଂଯୋଗ ତାଲିକା ଓ ନିଷ୍କ୍ରିୟ ସଫେଇ), `request.rs` (ଅନୁରୋଧ ମଡେଲ୍ ଓ ବିଲ୍ଡର୍), `response.rs` (ପ୍ରତିକ୍ରିୟା ହେଡର୍ ଓ ଷ୍ଟ୍ରିମ୍ ପ୍ରତିକ୍ରିୟା ବଡି), `conn.rs` (ସ୍ଥାନାନ୍ତରଣ ଓ ସଂଯୋଗ ଲିଜ୍), `redirect.rs` (ରିଡାଇରେକ୍ଟ ପୁନଃପ୍ରୟୋଗ), `default.rs` (ଥ୍ରେଡ୍-ଲୋକାଲ୍ ଡିଫଲ୍ଟ କ୍ଲାଏଣ୍ଟ) ଭାବେ ବିଭକ୍ତ।
- `src/mid.rs`: `AsyncFn` ମିଡିଲ୍ୱେର୍, `Next`, `pipe`, `Middleware` ଏବଂ ରିଟ୍ରେ, ଟାଇମ୍ଆଉଟ୍, ହେଡର୍ ଅନ୍ତର୍ଭୁକ୍ତି।
- `src/auth.rs`: URL ପାର୍ସିଂ ଏବଂ 24 ବାଇଟ୍ ଇନଲାଇନ୍ ଅଥୋରିଟି।
- `src/pool/`: ସାଇଟ୍ ଏବଂ ମୋଟ ସଂଖ୍ୟା ଅନୁସାରେ ନିୟନ୍ତ୍ରିତ ନିଷ୍କ୍ରିୟ ସଂଯୋଗ ପୁଲ୍ ଓ ପୁନରୁଦ୍ଧାର ହୁକ୍; ଏହା `mod.rs` (ନୀତି), `inner.rs` (ସାଇଟ୍ ତାଲିକା ଓ LRU ହିପ୍), `lease.rs` (ପୁଲ୍ ହ୍ୟାଣ୍ଡଲ୍ ଓ ଲିଜ୍), `reclaim.rs` (ପୁନରୁଦ୍ଧାର ହୁକ୍) ଭାବେ ବିଭକ୍ତ।
- `src/h1/`: HTTP/1.1 ହେଡର୍ ଦୃଶ୍ୟ, ଚଙ୍କ୍ ପଠନ ଏବଂ ଅନୁରୋଧ ଏନ୍‌କୋଡିଂ; ଏହା `scan.rs`, `head.rs`, `conn.rs`, `encode.rs` ଭାବେ ବିଭକ୍ତ। ସାଧାରଣ ବ୍ୟାକରଣ ଓ ପଠନ ୱିଣ୍ଡୋ `hio_http1`ରୁ ଆସେ, `scan.rs` କେବଳ HTTP/1.1 ପାଇଁ ସ୍ୱତନ୍ତ୍ର ସୂକ୍ଷ୍ମ ଫ୍ରେମ୍‌କୁ ରଖେ।
- `src/h2/`: HTTP/2 କ୍ଲାଏଣ୍ଟ ମଲ୍ଟିପ୍ଲେକ୍ସିଂ, ଦ୍ୱିମୁଖୀ ଫ୍ଲୋ କଣ୍ଟ୍ରୋଲ୍, ଧାରା ଷ୍ଟେଟ୍‌ମେସିନ୍ ଓ ସଂଯୋଗ ପ୍ରବେଶପଥ; ଏହା `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs` ଭାବେ ବିଭକ୍ତ। ଫ୍ରେମ୍ ଏନ୍‌କୋଡିଂ/ଡିକୋଡିଂ ଓ ସ୍ଥିରାଙ୍କଗୁଡ଼ିକ `hio_h2::frame`ରୁ ଆସେ।
- `src/error.rs`: ଏକୀକୃତ `ReqError`, ନିର୍ଭରତା ତ୍ରୁଟି ପ୍ରସ୍ପର ଫରୱାର୍ଡିଂ।
- `tests/client.rs`: HTTP/1.1, HTTP/2, ଫାଇଲ୍ ଉପଲୋଡ, ରିଡାଇରେକ୍ଟ, JSON, ମିଡିଲ୍ୱେର୍, ଡିଫଲ୍ଟ କ୍ଲାଏଣ୍ଟ ଏବଂ TLS ଏଣ୍ଡ-ଟୁ-ଏଣ୍ଡ୍ କେସ୍।
- `tests/read_timeout.rs`: ପଠନ ନିଷ୍କ୍ରିୟତା ଟାଇମ୍‌ଆଉଟ୍, ଧୀର ଧାରା ରିସେଟ୍, ବଡ଼ ବଡି ଟ୍ରଙ୍କେସନ୍, ରିଡାଇରେକ୍ଟ ଉତ୍ତରାଧିକାର ଏବଂ HTTP/2 ମଲ୍ଟିପ୍ଲେକ୍ସିଂର ଜମ୍ବି ସଂଯୋଗ ନିଷ୍କାସନ ପରୀକ୍ଷଣ କେସ୍।
- `tests/h1.rs`: HTTP/1.1 ସନ୍ଦେଶ ସ୍କାନିଂ ଓ ହେଡର୍ ପାର୍ସିଂ ପରୀକ୍ଷଣ କେସ୍।
- `tests/h2.rs`: HPACK କୋଡିଂ-ଡିକୋଡିଂ, ଫ୍ରେମ୍ ସ୍ଟେଟ୍ ମେସିନ୍, ଟ୍ରାଫିକ୍ ନିୟନ୍ତ୍ରଣ, କ୍ୟାନ୍ସେଲ୍ ଏବଂ ୱେକ୍-ଅପ୍ ରିଗ୍ରେସନ୍ କେସ୍।
- `tests/pool.rs`: ସଂଯୋଗ ପୁଲ୍ ଲିଜ୍, ସାଇଟ୍ ସର୍ବାଧିକ ସୀମା ଓ ପୁନରୁଦ୍ଧାର ପରୀକ୍ଷଣ କେସ୍।
- `tests/miri_mem.rs`: କ୍ୟାନ୍ସେଲ୍, ଅଧା-ପ୍ୟାକେଟ୍ ରିଟ୍ରେ, ଶତ ସ୍ଟ୍ରୀମ୍ କ୍ୟାନ୍ସେଲ୍, ରିକୋଭରୀ ଶୂନୀକରଣ ଏବଂ ହଜାର କନେକ୍ସନ୍ ଘନତ୍ୱ ଅଡିଟ୍।

## ଟେଷ୍ଟ

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` ର ସିମୁଲେସନ୍ ଅଂଶ Miri ର Tree Borrows ଏବଂ କଡାକଡ଼ା ସୂତ୍ର ଚେକ୍ ଅଧୀନରେ ଚାଲେ; ପ୍ରକୃତ ଲୁପ୍‌ବ୍ୟାକ୍ ଅଂଶ Linux ଏବଂ macOS ଉପରେ ଶତକୋଡିଏ କିପ୍-ଆଲାଇଭ୍ କନେକ୍ସନ୍ ସ୍ଥାପନ କରେ, `ktls_cnt`, `user_tls_size`, `rss_delta_kb` ଏବଂ `kb_per_conn` ପ୍ରିଣ୍ଟ କରେ, ଏବଂ ଡେସ୍କ୍ରିପ୍ଟର୍ ସଂଖ୍ୟା ଆରମ୍ବ ବିନ୍ଦୁକୁ ଫେରିଥିବାର ପ୍ରମାଣ କରେ। Linux ଉପରେ `ktls` ସକ୍ରିୟ ଓ କର୍ନେଲ୍‌ରେ `tls` ମୋଡ୍ୟୁଲ୍ ଲୋଡ୍ ଥିଲେ, `ktls_cnt` 1000, `user_tls_size` 0 ହେବା ଉଚ୍ଚିତ; ନଚେତ୍ ଯୁଜର-ସ୍ପେସ୍ TLS‌କୁ ଫେରେ, ପ୍ରତି କନେକ୍ସନ୍ 2 KB ଠାରୁ କମ୍ ଅଧିକାର।

## କାର୍ଯ୍ୟଦକ୍ଷତା ମୂଲ୍ୟାୟନର ବିସ୍ତୃତ ବିବରଣୀ

${ ./bench/detail.md }
