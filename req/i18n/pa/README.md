# hio_req

hio ਦਾ ਥ੍ਰੈਡ-ਲੋਕਲ HTTP ਕਲਾਇੰਟ।

ਇਹ URL ਅਤੇ ਕਨੈਕਸ਼ਨ ਪੂਲ, HTTP/1.1 ਖਬਰਾਂ, HTTP/2 ਮਲਟੀਪਲੈਕਸਿੰਗ, HPACK, DNS, TLS ਅਤੇ JSON ਨੂੰ ਇੱਕੋ ਪਰਸਤ ਵਿੱਚ ਰੱਖਦਾ ਹੈ, ਪਰ ਹਰ ਹਿੱਸਾ ਇੱਕ ਦੂਜੇ ਤੋਂ ਸੁਤੰਤਰ ਹੈ: ਹਰ ਕਨੈਕਸ਼ਨ ਸਿਰਫ਼ ਇੱਕ ਕੋਰ ਨਾਲ ਯੋਜਿਤ ਹੈ, ਸਟੇਟ `Rc`, `RefCell`, `Cell` ਦੁਆਰਾ ਪ੍ਰਬੰਧਿਤ ਹੈ, ਹਾਟ ਪਾਥ ਵਿੱਚ ਕੋਈ ਲਾਕ ਜਾਂ ਆਟਮਿਕ ਓਪਰੇਸ਼ਨ ਨਹੀਂ ਹੈ।

ਉੱਪਰਲੇ ਪੱਥਰ 'ਤੇ ਆਮ ਕਲਾਇੰਟਾਂ ਵਾਂਗ `get`, `post` ਅਤੇ `.await` ਲਿਖਿਆ ਜਾ ਸਕਦਾ ਹੈ, ਟਾਹਿਰੇ 'ਤੇ ਅਜੇ ਵੀ ਸਿੰਗਲ-ਕੋਰ ਕਨੈਕਸ਼ਨ ਪੂਲ ਅਤੇ ਮਲਟੀਪਲੈਕਸਡ ਕਨੈਕਸ਼ਨਾਂ ਦਾ ਰੀਅੁਸ ਕੀਤਾ ਜਾਂਦਾ ਹੈ; ਮਿਡਲਵੇਅਰ Rust 2024 ਦੇ `AsyncFn` ਦੁਆਰਾ ਜੋੜੇ ਜਾਂਦੇ ਹਨ, ਪੂਰੀ ਚੈਨ ਕੰਪਾਈਲ-ਟਾਈਮ 'ਤੇ ਮੋਨੋਮੋਰਫ਼ਾਈਜ਼ ਹੁੰਦੀ ਹੈ, `Box<dyn ...>` ਨਹੀਂ ਬਣਾਈ ਜਾਂਦੀ।

## ਪ੍ਰਦਰਸ਼ਨ ਮੁਲਾਂਕਣ

${ ./bench.md }

## ਮੁੱਖ ਵਿਸ਼ੇਸ਼ਤਾਵਾਂ

- ਸਿੰਗਲ-ਕੋਰ ਲਾਕ-ਫ੍ਰੀ: ਕਨੈਕਸ਼ਨ ਪੂਲ, ਸਟ੍ਰੀਮ ਟੇਬਲ, ਫਲੋ ਵੰਡ — ਸਾਰੇ ਥ੍ਰੈਡ-ਆਊਨਰਸ਼ਿਪ ਅਨੁਸਾਰ ਮਾਡਲ ਕੀਤੇ ਜਾਂਦੇ ਹਨ, ਕੋਰਾਂ ਵਿਚਕਾਰ ਸਾਂਧੇ ਨਹੀਂ ਕੀਤੇ ਜਾਂਦੇ।
- ਕਨੈਕਸ਼ਨ ਰੀਅੁਸ: HTTP/1.1 ਆਈਡਲ ਕਨੈਕਸ਼ਨ ਸਾਈਟ ਅਨੁਸਾਰ ਰੀਸਾਈਕਲ ਹੁੰਦੇ ਹਨ, `keep-alive` ਰਿਸਪਾਂਸ ਖਾਲੀ ਹੋਣ ਤੋਰ ਬਾਅਦ ਆਪ-ਆਪ ਅਨੁਸਾਰ ਪੂਲ ਵਿੱਚ ਵਾਪਸ ਜਾਂਦੇ ਹਨ; HTTP/2 ਕਨੈਕਸ਼ਨ ਸਾਈਟ ਅਨੁਸਾਰ ਰਹਿੰਦੇ ਹਨ ਅਤੇ ਰੀਅੁਸ ਹੁੰਦੇ ਹਨ।
- ਪ੍ਰੋਟੋਕੋਲ ਆਟੋ-ਨਗੋਸ਼ੇਸ਼ਨ: TLS `AlpnPolicy` ਅਨੁਸਾਰ `h2` ਅਤੇ `http/1.1` ਪ੍ਰਦਾਨ ਕਰਦਾ ਹੈ, ਹੈਂਡਸ਼ੇਕ ਤੋਰ ਬਾਅਦ `alpn_protocol` ਅਨੁਸਾਰ ਮਲਟੀਪਲੈਕਸਡ ਜਾਂ ਮੇਸੇਜ ਕਨੈਕਸ਼ਨ ਚੁਣੇ ਜਾਂਦੇ ਹਨ; ਪਲੇਨਟੈਕਸਟ ਸਿੱਧਾ HTTP/2 ਪ੍ਰਾਇਅਰ-ਕਨੋਲੈਂਡਜ਼ ਦੀ ਵਰਤੋਂ ਕਰ ਸਕਦਾ ਹੈ।
- ਜ਼ੀਰੋ-ਕਾਪੀ ਆਪਲੋਡ: `.body_file(file, offset, len)` ਪਲੇਨਟੈਕਸਟ ਜਾਂ ਕਰਨਲ-ਆਫਲੋਡ ਕਨੈਕਸ਼ਨਾਂ 'ਤੇ `send_file` ਰਾਹੀਂ ਚਲਦਾ ਹੈ; ਯੂਜ਼ਰ-ਸਪੇਸ TLS 'ਤੇ ਆਪ-ਆਪ ਅਨੁਸਾਰ ਐਨਕ੍ਰਿਪਟਿਡ ਰਿਡ/ਰਾਈਟ 'ਤੇ ਵਾਪਸ ਆਉਂਦਾ ਹੈ, ਕਦੇ ਵੀ ਰਿਕਾਰਡ ਪ੍ਰੋਟੈਕਸ਼ਨ ਨੂੰ ਛੱਡ ਨਹੀਂ ਜਾਂਦਾ।
- ਜ਼ੀਰੋ-ਕਾਪੀ ਰਿਸਿਥ: HTTP/2 ਦਾ `chunk_managed` ਸਿੱਧਾ ਪੂਲਡ ਫਰੇਮ ਚੰਕਸ ਵਾਪਸ ਕਰਦਾ ਹੈ; HTTP/1.1 ਕਨੈਕਸ਼ਨ ਤੋਰ ਰਿਡ ਵਿੰਡੋ ਦੀ ਇੱਕ ਕਾਪੀ ਕਰਕੇ ਫਿਰ ਜ਼ਾਤ ਵਾਪਸ ਕਰਦਾ ਹੈ।
- ਮੋਨੋਮੋਰਫ਼ਾਈਜ਼ਡ ਮਿਡਲਵੇਅਰ: `AsyncFn`, `Next`, `pipe` ਅਤੇ `Middleware` ਜ਼ੀਰੋ-ਬਾਕਸਿੰਗ ਪਾਈਪਲਾਈਨ ਬਣਾਉਂਦੇ ਹਨ, ਰੀਤਰਾਈ, ਟਾਈਮਆਊਟ ਅਤੇ ਔਥੈਂਟੀਕੇਸ਼ਨ ਹੈੱਡਰ ਕੰਪਾਈਲ-ਟਾਈਮ 'ਤੇ ਇਨਲਾਈਨ ਹੁੰਦੇ ਹਨ।
- ਸਖ਼ਤ ਮੇਸੇਜ ਪ੍ਰੋਟੈਕਸ਼ਨ: ਟੱਕਰ 'ਚ `Content-Length`, `Transfer-Encoding` ਅਤੇ `Content-Length` ਦਾ ਸੰਯੁਕਤ ਹੋਣਾ, obs-fold ਆਦਿ ਰਿਕੁੈਸਟ-ਸਮਿਗਲਿੰਗ ਖਤਰੇ ਸਾਰੇ ਰੱਦ ਕੀਤੇ ਜਾਂਦੇ ਹਨ।
- ਆਪਸ਼ਨਲ JSON: ਸਿਰਫ਼ `json` ਫੀਚਰ ਐਨੇਬਲ ਕਰਨ 'ਤੇ `sonic-rs` ਸ਼ਾਮਲ ਕੀਤਾ ਜਾਂਦਾ ਹੈ, ਡਿਫ਼ੋਲਟ ਬਿਲਡ ਵਿੱਚ JSON ਡਿਪੈਂਡੰਸੀ ਨਹੀਂ ਹੈ।
- ਡਿਫ਼ੋਲਟ ਕੰਟੀਂਟ ਨਿਗੋਸ਼ੀਅਸ਼ਨ ਅਤੇ ਸਟ੍ਰੀਮਿੰਗ ਡੀਕੰਪ੍ਰੈਸ਼ਨ: ਜਦੋਂ ਕਾਲਰ ਪੱਖ ਨੇ `accept-encoding` ਦਾ ਖ਼ੁਦ ਐਲਾਨ ਨਹੀਂ ਕੀਤਾ ਅਤੇ `Range`/`HEAD` ਵੀ ਵਰਤਿਆ ਨਹੀਂ, ਤਾਂ ਆਪ-ਆਪੇ `zstd, br, gzip` ਭੇਜਿਆ ਜਾਂਦਾ ਹੈ; ਰਿਸਪੋਂਸ ਬਾਡੀ ਨੂੰ `chunk_managed`, `into_buf` ਅਤੇ `json` ਵਿੱਚ ਕ੍ਰਮਵਾਰ ਡੀਕੋਡ ਕੀਤਾ ਜਾਂਦਾ ਹੈ; `auto_decompress(false)` ਅਸਲ ਕੰਪ੍ਰੈਸ਼ਡ ਬਾਈਟਾਂ ਨੂੰ ਬਰਾਬਰ ਰੱਖਦਾ ਹੈ, ਅਤੇ ਡੀਕੰਪ੍ਰੈਸ਼ਨ ਅਸਫ਼ਲ ਹੋਣ ’ਤੇ ਕਨੈਕਸ਼ਨ ਡੈਨਾਮਿਕ ਕਰ ਦਿੱਤਾ ਜਾਂਦਾ ਹੈ ਅਤੇ ਪੂਲ ਵਿੱਚ ਵਾਪਸ ਨਹੀਂ ਜਾਂਦਾ। `compress` ਫੀਚਰ ਡਿਫ਼ੋਲਟ ਨਾਲ ਚਾਲੂ ਹੈ।

## ਵਰਤੋਂ ਤੇ ਇੰਟਰਫੇਸ

ਹੇਠਾਂ ਦਿੱਤਾ ਉਦਾਹਰਨ `examples/req_basic.rs` ਨਾਲ ਮੇਲ ਖਾਂਦਾ ਹੈ, ਇੱਕ ਡਿਟਰਮਿਨਿਸਟਿਕ ਸਿਮੂਲੇਟਿਡ ਬੈਕਏਂਡ 'ਤੇ ਕੀਪ-ਅਲਾਈਵ ਸਰਵਰ ਸਟਾਰਟ ਕਰਦਾ ਹੈ, ਕ੍ਰਮਵਾਰ ਰੀਤਰਾਈ ਮਿਡਲਵੇਅਰ, ਔਥੈਂਟੀਕੇਸ਼ਨ ਹੈੱਡਰ ਮਿਡਲਵੇਅਰ, ਥ੍ਰੈਡ-ਲੋਕਲ `get`/`post` ਅਤੇ `into_buf` ਦਾ ਪ੍ਰਦਰਸ਼ਨ ਕਰਦਾ ਹੈ।

```rust
//! ਡਿਟਰਮਿਨਿਸਟਿਕ ਸਿਮੂਲੇਟਿਡ ਬੈਕਏਂਡ 'ਤੇ ਚੱਲਣ ਵਾਲਾ HTTP/1.1 ਡੈਮੋ।
//!
//! ਪ੍ਰੋਗਰਾਮ ਪਹਿਲਾਂ ਪ੍ਰੋਸੈਸ-ਅੰਦਰ ਕੀਪ-ਅਲਾਈਵ ਸਰਵਰ ਸਟਾਰਟ ਕਰਦਾ ਹੈ, ਜਾਣ-ਬੁਝ ਕੇ ਪਹਿਲੇ ਰਿਸਪਾਂਸ ਨੂੰ ਕੱਟਣਾ ਹੈ ਤਾਂ ਜੋ ਰੀਤਰਾਈ ਮਿਡਲਵੇਅਰ ਕੰਮ ਦੇਵੇ,
//! ਫਿਰ ਕ੍ਰਮਵਾਰ ਟਾਈਪਿਡ ਕਲਾਇੰਟ ਅਤੇ ਥ੍ਰੈਡ-ਲੋਕਲ ਕੰਵੀਨੀਊਂਸ ਫੰਕਸ਼ਨ ਰਾਹੀਂ ਰਿਕੁੈਸਟ ਪੈਦਾ ਕਰਦਾ ਹੈ।
//! ਪੂਰੇ ਕੰਮ ਵਿੱਚ ਸੱਚੇ ਸਾਕੇਟ 'ਤੇ ਛੂਹ ਨਹੀਂ ਛੁਹਦੀ, ਇਸਲਈ ਕਿਸੇ ਵੀ ਪਲੇਟਫਾਰਮ 'ਤੇ ਤੁਰੰਤ ਚੱਲ ਸਕਦਾ ਹੈ।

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

/// ਡੈਮੋ ਸਰਵਰ ਦੇ ਇੱਕ ਰਿਡ ਵਿੱਚ ਅਧਿਕਤਮ ਬਾਈਟ ਗਿਣਤੀ।
const READ_CHUNK: usize = 4096;

/// ਕਨੈਕਸ਼ਨ ਠੀਕ ਹੋਣ ਬਾਅਦ ਸਰਵਰ ਦੁਆਰਾ ਵਾਪਸ ਕੀਤਾ ਰਿਸਪਾਂਸ ਬਾਡੀ।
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

    // ਪਹਿਲਾ ਰਿਕੁੈਸਟ ਕੱਟੇ ਗਏ ਰਿਸਪਾਂਸ ਨਾਲ ਮੁੱਖੋ ਮੁੱਖ ਹੁੰਦਾ ਹੈ, ਰੀਤਰਾਈ ਮਿਡਲਵੇਅਰ ਨਵੀਂ ਕਨੈਕਸ਼ਨ ਖੋਲ੍ਹ ਕੇ ਸਫ਼ਲ ਹੁੰਦਾ ਹੈ।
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

    // ਹੈੱਡਰ ਮਿਡਲਵੇਅਰ ਸਧਾਰਨ ਰਿਕੁੈਸਟ ਵਿੱਚ ਇੱਕ ਫੀਲਡ ਯੈਕਟ ਕਰਦਾ ਹੈ।
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // ਕੰਵੀਨੀਊਂਸ ਪਾਥ ਥ੍ਰੈਡ-ਲੋਕਲ ਡਿਫ਼ੋਲਟ ਕਲਾਇੰਟ ਦੀ ਵਰਤੋਂ ਕਰਦਾ ਹੈ।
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

    // ਮਿਡਲਵੇਅਰ ਕੰਸਟ੍ਰਕਟਰ ਸਿਰਫ਼ ਇੱਕ ਆਮ ਵੇਲਿਊ ਹੈ; ਇਹ ਲਾਈਨ ਸਿਰਫ਼ ਇਹ ਦਿਖਾਉਂਦੀ ਹੈ ਕਿ ਕਲਾਇੰਟ ਹੋਲਡ ਕੀਤੇ ਬਿਨਾਂ ਵੀ ਹੈੱਡਰ ਹੇਲਪਰ ਵੇਲਿਊ ਬਣਾਈ ਜਾ ਸਕਦੀ ਹੈ।
    let _mid = header_mid("x-example", "value");
  });
}

/// ਫਿਰ ਤੋਰ ਬਾਕੀ ਬਾਈਟ ਰਿਡ ਕਰਕੇ `buf` ਵਿੱਚ ਲਿਖਦਾ ਹੈ, ਇਨਪੁਟ ਖਤਮ ਹੋਣ 'ਤੇ `false` ਵਾਪਸ ਕਰਦਾ ਹੈ।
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

/// ਇੱਕ ਰਿਕੁੈਸਟ ਹੈੱਡਰ ਰਿਡ ਕਰਦਾ ਹੈ ਅਤੇ ਉਸਦੀ ਲੰਬਾਈ ਵਾਪਸ ਕਰਦਾ ਹੈ।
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

/// ਕੀਪ-ਅਲਾਈਵ ਰਿਕੁੈਸਟ ਸਰਵਿਸ ਕਰਦਾ ਹੈ; ਪਹਿਲਾ ਰਿਸਪਾਂਸ ਜਾਣ-ਬੁਝ ਕੇ ਕੱਟਿਆ ਹੋਇਆ ਹੈ।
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

## ਫੀਚਰ ਗੇਟਿੰਗ

ਡਿਫ਼ੋਲਟ 'ਤੇ ਕੋਈ ਵੀ ਆਪਸ਼ਨਲ ਡਿਪੈਂਡੰਸੀ ਐਨੇਬਲ ਨਹੀਂ ਹੁੰਦੀ।

- `json`: `sonic-rs` ਐਨਕੋਡ/ਡੀਕੋਡ ਐਨੇਬਲ ਕਰਦਾ ਹੈ, `.json_body()`, `Response::json()` ਅਤੇ `DefaultResponse::json()` ਸ਼ਾਮਲ ਕਰਦਾ ਹੈ।
- `tls` `hio_tls` `rustls` ਤੇ `webpki-roots` ਚਾਲੂ ਕਰਦਾ ਹੈ, HTTPS, ਭਾਈਤਕ Mozilla ਰੂਟ ਸਰਟੀਫਿਕੇਟ, ALPN ਮੁਸ਼ਾਹਰਾ, `ClientBuilder::with_tls_cfg` ਤੇ `with_root_cert` ਸ਼ਾਮਲ ਕਰਦਾ ਹੈ।

kTLS ਦਾ ਕੋਈ ਅਲੱਗ `hio_req` ਫੀਚਰ ਨਹੀਂ: ਇਹ ਨਿਰਭਰਤਾ ਚਾਰਟ ਵਿੱਚ `hio_tls/ktls` ਨਾਲ ਤੈਅ ਹੁੰਦਾ ਹੈ। `Client::ktls_conn_cnt()` ਤੇ `user_tls_size()` ਆਈਡਲ ਕਨੈਕਸ਼ਨਾਂ ਦੇ ਊਨਲੋਡ ਦੀ ਸਥਿਤੀ ਰਿਪੋਰਟ ਕਰਦੇ ਹਨ।

`Cargo.toml` ਦੀਆਂ ਡਿਪੈਂਡੰਸੀਜ਼ ਵਿੱਚ ਜਿਵੇਂ ਚਾਹੀਓ ਖੋਲ੍ਹੋ, ਜਿਵੇਂ JSON ਅਤੇ TLS ਦੋਵੇਂ ਇੱਕਸਾਰ ਐਨੇਬਲ ਕਰਨ ਲਈ: `features = ["json", "tls"]`।

## ਕਲਾਇੰਟ

`ClientBuilder::new(driver)` ਇੱਕ ਡ੍ਰਾਈਵਰ ਐਕਸੀਪਟ ਕਰਦਾ ਹੈ, ਬਿਲਡ ਤੋਰ ਬਾਅਦ ਕਲੋਨੇਬਲ `Client` ਮਿਲਦਾ ਹੈ। ਕਲੋਨ ਸਿਰਫ਼ ਇੱਕ ਵਾਰ ਰਿਫ਼ਰੈਂਸ ਕਾਊਂਟ ਵਧਾਉਂਦਾ ਹੈ, ਸਾਰੇ ਹੇਂਡਲ ਕਨੈਕਸ਼ਨ ਪੂਲ, ਪਰਸਰ ਅਤੇ TLS ਕਨਫ਼ਿਗ ਸਾਂਧੇ ਕਰਦੇ ਹਨ।

`Client<D, C = SystemClock>` ਤੇ `ClientBuilder<D, C = SystemClock>` ਦਾ ਕਲਾਕ ਜੈਨਰਿਕ ਪੈਰਾਮੀਟਰ ਹੈ, ਡਿਫੌਲਟ ਵਜੋਂ ਸਿਸਟਮ ਕਲਾਕ ਵਰਤਿਆ ਜਾਂਦਾ ਹੈ।

ਆਮ ਕਨਫ਼ਿਗਰੇਸ਼ਨ:

- `with_timeout(Duration)`: ਪੂਰੇ ਰਿਕੁੈਸਟ ਲਈ ਡਿਫ਼ੋਲਟ ਟਾਈਮਲਾਇਮਿਟ, `.timeout()` ਰਿਕੁੈਸਟ-ਅਨੁਸਾਰ ਓਵਰਰਾਈਡ ਕਰ ਸਕਦਾ ਹੈ।
- `with_read_timeout(Duration)`: ਇੱਕ ਵਾਰੀ ਰੀਡ ਆਈਡਲ ਟਾਈਮਆਊਟ, ਡਿਫੌਲਟ `None`; TLS ਹੈਂਡਸ਼ੇਕ, ਰਿਸਪਾਂਸ ਹੈੱਡਰ ਤੇ ਰਿਸਪਾਂਸ ਬੌਡੀ ਚੰਕ ਪ੍ਰਾਪਤੀ ਨੂੰ ਓਵਰਰਾਈਟ ਕਰਦਾ ਹੈ, ਹਰ ਵਾਰ ਡਾਟਾ ਮਿਲਣ 'ਤੇ ਆਪਣੇ ਆਪ ਰੀਸੈਟ ਹੁੰਦਾ ਹੈ, HTTP/2 ਮੋਲਚਾਨ ਮੁੱਤੇ ਲਿੰਕ ਆਪਣੇ ਆਪ ਬੰਦ ਕਰਕੇ ਦੂਸ਼ਰੇ ਕਰ ਦਿੱਤੇ ਜਾਂਦੇ ਹਨ, `.read_timeout()` ਰਿਕੁਐਸਟ ਅਨੁਸਾਰ ਓਵਰਰਾਈਟ ਕਰ ਸਕਦਾ ਹੈ।
- `with_pool_cfg(PoolCfg)`: ਹਰ ਸਾਈਟ ਅਤੇ ਗਲੋਬਲ ਆਈਡਲ ਕਨੈਕਸ਼ਨ ਦੀ ਸੀਮਾ, ਆਈਡਲ ਲਾਈਫਟਾਈਮ।
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` ਜਾਂ `H2PriorKnowledge`।
- `with_max_redirect(u32)`: ਡਿਫ਼ੋਲਟ 5; 0 'ਤੇ ਸੈਟ ਕਰਨ 'ਤੇ ਰੀਡਾਇਰੈਕਟ ਫੋਲੋ ਨਹੀਂ ਕੀਤਾ ਜਾਂਦਾ।
- `with_resolver(Resolver)`: ਡਿਫੌਲਟ DNS ਰੈਜ਼ੋਲਵਰ ਨੂੰ ਬਦਲਦਾ ਹੈ (ਡਿਫੌਲਟ ਵਜੋਂ `load_system_cfg` ਰਾਹੀਂ ਸਿਸਟਮ DNS ਕਨਫਿਗ ਲੋਡ ਹੁੰਦੀ ਹੈ)।
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: ਆਈਡਲ ਟਾਈਮਸਟੈਂਪ ਲਈ ਵਰਤੇ ਜਾਂਦੇ ਕਲਾਕ ਨੂੰ ਬਦਲਦਾ ਹੈ, ਤੇ ਬੁਈਲਡਰ ਦਾ ਕਲਾਕ ਪੈਰਾਮੀਟਰ `C2` ਵਿੱਚ ਬਦਲ ਦਿੰਦਾ ਹੈ; ਨਿਸ਼ਚਿਤ ਟੈਸਟਾਂ ਵਿੱਚ ਸਿਮੂਲੇਟਿਡ ਡ੍ਰਾਈਵਰ ਪਾਇਆ ਜਾਂਦਾ ਹੈ।
- `with_tls_cfg(ClientConfig)`: ਕਾਲਰ ਦੁਆਰਾ ਬਣਾਈ ਗਈ ਪੂਰੀ rustls ਕਨਫਿਗ ਵਰਤਦਾ ਹੈ (ਭਾਈਤਕ ਰੂਟ ਸਰਟੀਫਿਕੇਟ ਨੂੰ ਬਦਲਦਾ ਹੈ); ਬਿਲਡ ਦੌਰਾਨ `alpn_protocols` ਨੂੰ ਫਿਰ ਵੀ ਓਵਰਰਾਈਟ ਕੀਤਾ ਜਾਂਦਾ ਹੈ ਤੇ ਟਰਾਫਿਕ ਕੀ ਐਕਸਟਰੈਕਸ਼ਨ ਚਾਲੂ ਕੀਤੀ ਜਾਂਦੀ ਹੈ।
- `with_root_cert(der)`: ਭਾਈਤਕ Mozilla ਰੂਟ ਸਰਟੀਫਿਕੇਟ (`webpki-roots`) ਉੱਤੇ ਇੱਕ DER ਟਰੱਸਟ ਅੰਕਰ ਜੋੜਦਾ ਹੈ।

ਡਿਫੌਲਟ ਵਜੋਂ ਭਾਈਤਕ Mozilla ਰੂਟ ਸਰਟੀਫਿਕੇਟ (`webpki-roots`) ਚਾਲੂ ਹੁੰਦੇ ਹਨ, ਆਮ HTTPS ਸਾਈਟਾਂ ਨੂੰ ਸਿੱਧਾ ਰਿਕੁਐਸਟ ਕਰਨ ਲਈ ਵਾਧੂ ਕਨਫਿਗ ਦੀ ਲੋੜ ਨਹੀਂ; ਸਵੈ-ਸਾਈਨ ਜਾਂ ਪ੍ਰਾਈਵੇਟ CA ਲਈ `.with_root_cert(der)` ਕਾਲ ਕਰਕੇ ਟਰੱਸਟ ਅੰਕਰ ਜੋੜ ਸਕਦੇ ਹੋ, ਜਾਂ `.with_tls_cfg(cfg)` ਰਾਹੀਂ ਪੂਰੀ ਤਰ੍ਹਾਂ ਕਸਟਮ ਕਨਫਿਗ ਲਾਗੂ ਕਰ ਸਕਦੇ ਹੋ।

```rust
// ਭਾਈਤਕ ਰੂਟ ਸਰਟੀਫਿਕੇਟ ਨਾਲ ਸਿੱਧਾ ਪਬਲਿਕ ਨੈੱਟਵਰਕ HTTPS ਐਕਸੈਸ ਕਰੋ; ਪ੍ਰਾਈਵੇਟ CA ਲਈ .with_root_cert(der) ਕਾਲ ਕਰਕੇ ਟਰੱਸਟ ਅੰਕਰ ਜੋੜੋ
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

`Client` ਵਿੱਚ `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ਤੇ `request(method, url)` ਉਪਲਬਧ ਹਨ। `RequestBuilder<'a, D, C>` ਦੀਆਂ ਸਾਰੀਆਂ ਮੈਥਡਾਂ ਚੇਨ-ਸਟਾਈਲ ਹਨ, URL ਤੇ ਫੀਲਡ `Cow` ਰਾਹੀਂ ਕਾਲਰ ਦੇ ਇਨਪੁਟ ਨੂੰ ਬੋਰੋ ਕਰਦੇ ਹਨ:

- `header(name, value)`: ਫੀਲਡ ਜੋੜਦਾ ਹੈ, ਨਾਮ ਯੂਨੀਫਾਈਡ ਰੂਪ ਵਿੱਚ ਲੋਅਰਕੇਸ ਵਿੱਚ ਬਦਲਿਆ ਜਾਂਦਾ ਹੈ; ਨਾਮ ਤੇ ਮੁੱਲ `&str` ਵਜੋਂ ਬੋਰੋ ਕੀਤੇ ਜਾ ਸਕਦੇ ਹਨ, 8 ਤੋਂ ਘੱਟ ਫੀਲਡ ਹੋਣ 'ਤੇ ਇੰਲਾਈਨ ਸਟੋਰ ਕੀਤੇ ਜਾਂਦੇ ਹਨ।
- `body_buf(impl IoBuf)`: ਡਿਸਪਲੇਅਸਿਬਲ ਪ੍ਰੀਫਿਕਸ ਦੀ ਇੱਕ ਕਾਪੀ ਮੈਮੋਰੀ ਬਾਡੀ ਵਜੋਂ ਬਣਾਉਂਦਾ ਹੈ।
- `body_local(LocalBuf)`: ਸਿੱਧਾ ਮੈਮੋਰੀ ਬਾਡੀ ਟ੍ਰਾਂਸਫ਼ਰ ਕਰਦਾ ਹੈ, ਕਾਪੀ ਨਹੀਂ ਕਰਦਾ।
- `body_file(file, offset, len)`: ਫਾਈਲ ਰੇਂਜ ਨੂੰ ਰਿਕੁੈਸਟ ਬਾਡੀ ਵਜੋਂ ਵਰਤਦਾ ਹੈ।
- `timeout(Duration)`: ਇਸ ਰਿਕੁੈਸਟ ਦਾ ਟਾਈਮਲਾਇਮਿਟ ਓਵਰਰਾਈਡ ਕਰਦਾ ਹੈ।
- `read_timeout(Duration)`: ਇਸ ਰਿਕੁਐਸਟ ਦਾ ਰੀਡ ਆਈਡਲ ਟਾਈਮਆਊਟ ਓਵਰਰਾਈਟ ਕਰਦਾ ਹੈ।
- `json_body(&T)`: JSON ਬਾਡੀ ਵਿੱਚ ਸੀਰੀਅਲਾਈਜ਼ ਕਰਦਾ ਹੈ ਅਤੇ ਕਾਂਟੈਂਟ ਟਾਈਪ ਸੈੱਟ ਕਰਦਾ ਹੈ।
- `send()`: ਡਿਫ਼ੋਲਟ ਪਾਈਪਲਾਈਨ ਰਾਹੀਂ ਭੇਜਦਾ ਹੈ।
- `send_with(mid)`: `Client::execute` ਦੇ ਬਾਹਰ ਇੱਕ ਹੋਰ ਮਿਡਲਵੇਅਰ ਪਰਸਤ ਲਾਪ੍ਤਾ ਕਰਦਾ ਹੈ।
- `into_request()`: ਸਿਰਫ਼ URL ਪਰਸ ਕਰਕੇ `Request` ਵਾਪਸ ਕਰਦਾ ਹੈ, ਸਟੂਮ ਸਰਵਿਸ ਕੰਪੋਜ਼ਿਸ਼ਨ ਲਈ ਸਹੂਲਤ ਦਿੰਦਾ ਹੈ।

`Response` ਇੰਝ ਪੇਸ਼ ਕਰਦਾ ਹੈ:

- `status()`: `StatusCode` ਹੁੰਦਾ ਹੈ, `as_u16()` ਤੇ `reason()` ਪੜ੍ਹੇ ਜਾ ਸਕਦੇ ਹਨ, ਤੇ `is_success()` / `is_bodyless()` ਨਾਲ ਸ਼੍ਰੇਣੀ ਦਾ ਨਿਰਣੈ ਕੀਤਾ ਜਾਂਦਾ ਹੈ।
- `header(name)`: ਨਾਮ ਅਨੁਸਾਰ ਪਹਿਲੀ ਫੀਲਡ ਲੱਭਦਾ ਹੈ, ਕੇਸ-ਅਨਸੈਂਸਿਟਿਵ।
- `header_li()`: ਲਾਈਨ ਕ੍ਰਮ ਵਿੱਚ ਸਾਰੇ ਫੀਲਡ ਟਰੈਵਰਸ ਕਰਨ ਵਾਲਾ ਜ਼ੀਰੋ-ਅਲੋਕੇਸ਼ਨ ਇਟਰੇਟਰ ਰਿਟਰਨ ਕਰਦਾ ਹੈ।
- `chunk_managed()`: ਅਗਲਾ `LocalBuf` ਚੰਕ ਵਾਪਸ ਕਰਦਾ ਹੈ, ਖਤਮ ਹੋਣ 'ਤੇ `None`।
- `into_buf()`: ਬਾਕੀ ਰਿਸਪਾਂਸ ਬੌਡੀ ਨੂੰ ਇੱਕ `LocalBuf` ਵਿੱਚ ਜੋੜਦਾ ਹੈ। ਡਿਫੌਲਟ ਕਲਾਇੰਟ ਰਿਸਪਾਂਸ ਪੂਰੀ ਰਿਸਪਾਂਸ ਬੌਡੀ ਪਹਿਲਾਂ ਹੀ ਹੋਲਡ ਕਰਦਾ ਹੈ, ਇਸਦਾ `into_buf()` ਸਿੰਕਰੋਨਸ ਰੂਪ ਵਿੱਚ ਬਫਰ ਰਿਟਰਨ ਕਰਦਾ ਹੈ, `Result` ਵਿੱਚ ਰੈਪ ਨਹੀਂ ਕੀਤਾ ਜਾਂਦਾ।
- `json::<T>()`: ਬਾਕੀ ਰਿਸਪਾਂਸ ਬਾਡੀ ਨੂੰ JSON ਵਿੱਚ ਡੀਕੋਡ ਕਰਦਾ ਹੈ।
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: ਅਗਲੀਆਂ ਰਿਸਪਾਂਸ ਬੌਡੀ ਪ੍ਰਾਪਤੀ ਦਾ ਆਈਡਲ ਟਾਈਮਆਊਟ ਪੜ੍ਹੋ ਜਾਂ ਡਾਇਨਾਮਿਕ ਰੂਪ ਵਿੱਚ ਐਡਜਸਟ ਕਰੋ।

ਰਿਕੁਐਸਟ ਬੌਡੀ, ਮੈਥਡ ਤੇ ਸਟੇਟਸ ਕੋਡ ਟਾਈਪ ਕ੍ਰਮਵਾਰ `Body`, `Method`, `StatusCode` ਤੇ `HeaderPair` ਹਨ; `Method` ਤੇ `StatusCode` `hio_http_base::vocab` ਤੋਂ ਆਉਂਦੇ ਹਨ, ਸਰਵਰ ਨਾਲ ਇੱਕ ਸਾਂਝੀ ਕਾਪੀ ਵਰਤਦੇ ਹਨ। ਵਿਸ਼ੇਸ਼ਤਾ ਮੈਥਡ `custom_method(name)` ਰਾਹੀਂ RFC 9110 ਦੇ ਟੋਕਨ ਸਿੰਟੈਕਸ ਨਾਲ ਵੈਲੀਡੇਟ ਕੀਤੀ ਜਾਂਦੀ ਹੈ, ਮੈਥਡ ਵੇਰੀਐਂਟ ਤੇ ਮੂਲ ਟੋਕਨ ਰਿਟਰਨ ਕਰਦੀ ਹੈ; ਬੁਈਲਡਰ ਦੀ `method(name)` ਮੈਥਡ ਨੂੰ ਸਿੱਧਾ ਬਦਲਦੀ ਹੈ।

## ਮਿਡਲਵੇਅਰ

ਮਿਡਲਵੇਅਰ `AsyncFn` 'ਤੇ ਅਧਾਰਿਤ ਹੈ: ਸਰਵਿਸ ਕਿਸੇ ਵੀ `AsyncFn(Request) -> Result<Response>` ਹੋ ਸਕਦੀ ਹੈ, ਮਿਡਲਵੇਅਰ `AsyncFn(Request, Next<&S>) -> Result<Response>` ਹੈ। `pipe` ਦੋਵਾਂ ਨੂੰ ਜੋੜਦਾ ਹੈ, `Middleware` ਜੋੜੇ ਨਤਿਜ਼ੇ ਨੂੰ ਅੱਗੇ ਵਰੈਪ ਕਰਦਾ ਹੈ, ਪੂਰੀ ਚੈਨ ਵਿੱਚ ਕੋਈ ਡਾਇਨਾਮਿਕ ਡਿਸਪੈਚਿੰਗ ਨਹੀਂ ਹੈ।

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

ਕਨਫ਼ਿਗ ਸੇਵ ਕਰਨ ਵਾਲੇ ਮਿਡਲਵੇਅਰ `Mid` ਨਾਲ ਲਾਗੂ ਹੁੰਦੇ ਹਨ: ਇਸਦਾ `run` ਮੈਥਡ ਅੰਦਰੂਨੀ ਸਰਵਿਸ ਨੂੰ ਜੇਨੈਰਿਕ ਪੈਰਾਮੀਟਰ ਵਜੋਂ ਲੈਂਦਾ ਹੈ, ਇਸਲਈ ਹੇਲਪਰ ਫੰਕਸ਼ਨਾਂ ਨੂੰ ਖਾਸ ਸਰਵਿਸ ਟਾਈਪ ਦਾ ਨਾਮ ਨਹੀਂ ਲਿਖਣਾ ਪੈਂਦਾ, ਫਿਰ ਵੀ ਪੂਰੀ ਤਰ੍ਹਾਂ ਮੋਨੋਮੋਰਫ਼ਾਈਜ਼ਡ ਰਹਿੰਦਾ ਹੈ।

- `retry_mid(RetryCfg)`: ਸਿਰਫ਼ ਐਡੀਡੇਮਪੋਟੈਂਟ ਮੈਥਡਾਂ ਦੀ ਰੀਟ੍ਰਾਈ ਕਰਦਾ ਹੈ; ਡਿਫੌਲਟ ਵਜੋਂ ਦੋ ਵਾਰ ਰੀਟ੍ਰਾਈ ਹੁੰਦੀ ਹੈ। `RetryCfg` ਵਿੱਚ `with_max_retry`, `with_delay` ਤੇ `with_backoff` ਸਪੋਰਟ ਹਨ, ਭਾਈਤਕ ਜਾਂਚ `UnexpectedEof`, ਕਨੈਕਸ਼ਨ ਰੀਸੈੱਟ, ਬਰੋਕਨ ਪਾਈਪ ਤੇ ਟਾਈਮਆਊਟ ਨੂੰ ਕਵਰ ਕਰਦੀ ਹੈ। ਜਿੱਥੇ ਰਿਸਪਾਂਸ ਬੌਡੀ ਰੀਪਲੇ ਨਹੀਂ ਕੀਤੀ ਜਾ ਸਕਦੀ (ਜਿਵੇਂ ਖੁੱਲ੍ਹਾ ਫਾਈਲ), ਉੱਥੇ ਰੀਟ੍ਰਾਈ ਨਹੀਂ ਹੁੰਦੀ।
- `timeout_mid(Duration)`: ਇੱਕ ਟ੍ਰਾਈ ਲਈ ਟਾਈਮਲਾਇਮਿਟ, ਟਾਈਮਆਊਟ 'ਤੇ `ReqError::Timeout` ਵਾਪਸ ਕਰਦਾ ਹੈ।
- `header_mid(name, value)`: ਜੇ ਫੀਲਡ ਮਿਸ਼ਰ ਹੈ ਤਾਂ ਇੱਕ ਕਰਦਾ ਹੈ।
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` ਇੱਕ ਕਰਦਾ ਹੈ।

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` ਅਸਲ `AsyncFn` ਮਿਡਲਵੇਅਰ ਨੂੰ ਜੋੜਦਾ ਹੈ, `Middleware::with_mid` `Mid` ਕੰਸਟ੍ਰਕਟਰ ਨੂੰ ਜੋੜਦਾ ਹੈ, ਦੋਵੇਂ ਬਦਲ-ਬਦਲ ਕੇ ਚੇਨ ਕਰ ਸਕਦੇ ਹਨ।

## ਥ੍ਰੈਡ-ਲੋਕਲ ਡਿਫ਼ੋਲਟ ਕਲਾਇੰਟ

`install_default_client(client)` ਕੁਦਰਤੀ ਕਲਾਇੰਟ ਨੂੰ ਮੌਜੂਦਾ ਥ੍ਰੈਡ 'ਤੇ ਇੰਸਟਾਲ ਕਰਦਾ ਹੈ, `clear_default_client()` ਹਟਾਉਂਦਾ ਹੈ। ਇਸ ਤੋਰ ਬਾਅਦ ਫ੍ਰੀ ਫੰਕਸ਼ਨਾਂ ਦਾ ਸਿੱਧਾ ਕਾਲ ਕੀਤਾ ਜਾ ਸਕਦਾ ਹੈ, ਕਲਾਇੰਟ ਖੁੱਲ੍ਹ ਕੇ ਹੋਲਡ ਕਰਨ ਦੀ ਲੋੜ ਨਹੀਂ:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

ਫ੍ਰੀ ਫੰਕਸ਼ਨਾਂ ਵਿੱਚ `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ਤੇ `request(method, url)` ਸ਼ਾਮਲ ਹਨ, ਇਹ `DefaultRequestBuilder` ਰਿਟਰਨ ਕਰਦੇ ਹਨ, ਭੇਜਣ ਬਾਅਦ `DefaultResponse` ਮਿਲਦਾ ਹੈ। ਡਿਫੌਲਟ ਸਲੋਟ `thread_local! { LazyCell<RefCell<Option<...>>> }` ਰਾਹੀਂ ਸੰਭਾਲੇ ਜਾਂਦੇ ਹਨ, ਵਰਤਿਆ ਨਾ ਜਾਵੇ ਤਾਂ ਅਲੋਕੇਸ਼ਨ ਨਹੀਂ ਹੁੰਦੀ।

ਇਹ ਕੰਵੀਨੀਊਂਸ ਪਾਥ ਖਾਸ ਡ੍ਰਾਈਵਰ ਟਾਈਪ ਨੂੰ ਈਰੇਜ਼ ਕਰਨਾ ਚਾਹੀਦਾ ਹੈ, ਇਸਲਈ ਹਰ ਕਾਲ 'ਤੇ ਇੱਕ ਲੋਕਲ ਫਿਊਚਰ ਬਾਕਸ ਕੀਤਾ ਜਾਂਦਾ ਹੈ; ਟਾਈਪਿਡ `Client` ਅਤੇ ਪੂਰਾ ਮਿਡਲਵੇਅਰ ਪਾਈਪਲਾਈਨ ਜ਼ੀਰੋ-ਬਾਕਸਿੰਗ ਰਹਿੰਦਾ ਹੈ। ਕਲਾਇੰਟ ਇੰਸਟਾਲ ਨਹੀਂ ਕੀਤਾ ਜਾਂਦਾ ਤਾਂ ਭੇਜਣ 'ਤੇ `ReqError::NoDefaultClient` ਵਾਪਸ ਕੀਤਾ ਜਾਂਦਾ ਹੈ।

## ਕਨੈਕਸ਼ਨ ਰੀਅੁਸ ਅਤੇ ਪ੍ਰੋਟੋਕੋਲ ਨਗੋਸ਼ੇਸ਼ਨ

HTTP/1.1 ਕਨੈਕਸ਼ਨ ਸਾਈਟ ਅਨੁਸਾਰ `ConnPool` ਵਿੱਚ ਰਖੇ ਜਾਂਦੇ ਹਨ। ਰਿਸਪਾਂਸ ਬੌਡੀ ਪੂਰੀ ਤਰ੍ਹਾਂ ਖਾਲੀ ਹੋਣ 'ਤੇ ਤੇ `keep-alive` ਮਾਨਵੀ ਹੋਣ 'ਤੇ, ਲੀਜ਼ `mark_reusable` ਨਾਲ ਪੂਲ ਵੱਲ ਵਾਪਸ ਜਾਂਦੀ ਹੈ; ਰਿਕੁਐਸਟ ਹੈੱਡਰ ਵਿੱਚ `Connection: close` ਹੋਣ 'ਤੇ ਭਾਵੇਂ ਰਿਸਪਾਂਸ ਪਿਰਸਿਸਟੈਂਟ ਕਨੈਕਸ਼ਨ ਦੱਸੇ, ਪੂਲ ਵਿੱਚ ਨਹੀਂ ਫਿਰਦਾ, ਅਗਲੇ-ਪਿੱਛੇ ਛੱਡੇ, ਪ੍ਰੋਟੋਕੋਲ ਗਲਤੀ ਜਾਂ ਟਾਈਮਆਊਟ ਵਾਲੇ ਕਨੈਕਸ਼ਨ ਸਿੱਧੇ ਬੰਦ ਹੋ ਜਾਂਦੇ ਹਨ। ਐਕਜ਼ੈਕਿਊਟਰ ਉੱਤੇ 1 Hz ਗਾਰਬੇਜ-ਰਿਕਵਰੀ ਹੁੱਕ ਮਿਆਦ-ਮੁਤਾਹਿਰਾ ਆਈਡਲ ਕਨੈਕਸ਼ਨ ਸਾਫ਼ ਕਰਦਾ ਹੈ, `Client::idle_conn_cnt()`, `idle_site_cnt()` ਰਾਹੀਂ ਪੂਲ ਸਥਿਤੀ ਮੋਨੀਟਰ ਕੀਤੀ ਜਾ ਸਕਦੀ ਹੈ; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` ਤੇ `driver` ਬਾਕੀ ਨਿਰੀਖਣ ਦਾਖਲ ਹਨ।

HTTP/2 ਕਨੈਕਸ਼ਨਾਂ ਨੂੰ ਸਾਈਟ ਅਨੁਸਾਰ ਸਿੰਗਲ-ਕੋਰ ਮੈਪ ਵਿੱਚ ਰੱਖਿਆ ਜਾਂਦਾ ਹੈ; ਇੱਕੋ ਕਨੈਕਸ਼ਨ ਉੱਤੇ ਕਈ ਰਿਕੁੈਸਟਾਂ ਵਿੱਚੋਂ ਹਰੇਕ ਦੀ ਆਪਣੀ ਸੁਤੰਤਰ `H2Stream` ਹੁੰਦੀ ਹੈ। ਕਨੈਕਸ਼ਨ ਨੂੰ `GOAWAY` ਮਿਲਣ, ਟ੍ਰਾਂਸਫ਼ਰ ਅਸਫ਼ਲ ਹੋਣ ਜਾਂ ਬੰਦ ਹੋਣ ਤੋਂ ਬਾਅਦ, ਅਗਲੇ ਲੁੱਭ ਵਿੱਚ ਇਹਨਾਂ ਨੂੰ ਹਟਾ ਦਿੱਤਾ ਜਾਂਦਾ ਹੈ ਅਤੇ ਲੋੜ ਮੁਤਾਬਕ ਨਵਾਂ ਬਣਾਇਆ ਜਾਂਦਾ ਹੈ; ਮੈਪ ਵਿੱਚ ਸਾਈਟਾਂ ਦੀ ਉੱਪਰੀ ਸੀਮਾ ਹੈ, ਜੋ ਪਾਰ ਕਰਨ ’ਤੇ ਪਹਿਲਾਂ ਅਸਮਰੱਥ ਕਨੈਕਸ਼ਨਾਂ ਨੂੰ ਛੁਟਕਾਰਾ ਦਿੱਤਾ ਜਾਂਦਾ ਹੈ। ਸਮਾਂਤਰ ਸਟ੍ਰੀਮਾਂ ਦੀ ਗਿਣਤੀ RFC 9113 §5.1.2 ਅਨੁਸਾਰ ਰਿਜ਼ਿਸਟਰਡ ਸਟ੍ਰੀਮਾਂ ’ਤੇ ਆਧਾਰਿਤ ਹੈ: ਸਥਾਨਕ ਪੱਖ ਵੱਲੋਂ `END_STREAM` ਭੇਜੀਆਂ ਸਟ੍ਰੀਮਾਂ ਨੂੰ ਹਾਲੇ ਵੀ half-closed ਮੰਨਿਆ ਜਾਂਦਾ ਹੈ, ਜੋ ਦੂਜੇ ਪਾਸੇ ਦੀ ਸੀਟ ਉੱਤੇ ਜਾਗ੍ਰਿਤ ਰਹਿੰਦੀਆਂ ਹਨ ਜਦੋਂ ਤੱਕ ਰਿਸਪੋਂਸ ਪਾਸੇ ਵੀ ਖ਼ਤਮ ਨਹੀਂ ਹੁੰਦਾ। `1xx` ਵਿਚਕਾਰਲੇ ਰਿਸਪੋਂਸ ਛੱਡ ਦਿੱਤੇ ਜਾਂਦੇ ਹਨ ਅਤੇ ਸਮਾਂਤਰ ਸੀਮਾ ਵਿੱਚ ਨਹੀਂ ਗਿਣੇ ਜਾਂਦੇ; `END_STREAM` ਵਾਲੇ `1xx` ਅਤੇ 8 ਤੋਂ ਵੱਧ `1xx` ਦੋਵੇਂ ਸਟ੍ਰੀਮ ਟਰੁੱਟੀ ਮੰਨ ਕੇ ਰੀਸੈੱਟ ਕੀਤੇ ਜਾਂਦੇ ਹਨ; `te` ਸਿਰਫ਼ ਤਦ ਹੀ ਅੱਗੇ ਭੇਜਿਆ ਜਾਂਦਾ ਹੈ ਜਦੋਂ ਇਸਦੀ ਮੁੱਲ `trailers` ਹੋਵੇ, ਬਾਕੀ ਕਨੈਕਸ਼ਨ-ਸੰਬੰਧੀ ਫ਼ੀਲਡਾਂ ਲਾਈਨ ਉੱਤੇ ਨਹੀਂ ਆਉਂਦੀਆਂ। ਬੰਦ ਸਟ੍ਰੀਮ ਉੱਤੇ ਮੁਹਿਣ ਵਾਲੀ `DATA` ਨੂੰ ਹਾਲੇ ਕਨੈਕਸ਼ਨ ਵਿੰਡੋ ਵਿੱਚ ਗਿਣਿਆ ਜਾਂਦਾ ਹੈ; ਇਸਦੀ ਸੀਮਾ ਨੂੰ ਅਸਲ ਰਿਸਿਵਿੰਗ ਰਾਹ ਵਾਂਗ ਅੱਧੀ ਵਿੰਡੋ ਦੇ ਟੁਕੜਿਆਂ ਵਿੱਚ ਵਾਪਸ ਕੀਤਾ ਜਾਂਦਾ ਹੈ, ਅਤੇ ਇਹ ਫ਼ਰੇਮ-ਦਰ-ਫ਼ਰੇਮ `WINDOW_UPDATE` ਨੂੰ ਵਧਾਉਂਦਾ ਨਹੀਂ ਹੈ।

ਪ੍ਰੋਟੋਕੋਲ ਚੁਣਦੇ ਸਮੇਂ:

- ਪਲੇਨਟੈਕਸਟ + `H2PriorKnowledge`: ਸਿੱਧਾ `TcpStream` ਵੰਡਿਆ ਜਾਂਦਾ ਹੈ, HTTP/2 ਪ੍ਰਾਇਅਰ-ਕਨੋਲੈਂਡਜ਼ ਭੇਜਿਆ ਜਾਂਦਾ ਹੈ।
- ਪਲੇਨਟੈਕਸਟ + ਹੋਰ ਸਟ੍ਰੈਟਜੀ: HTTP/1.1 ਦੀ ਵਰਤੋਂ ਕੀਤੀ ਜਾਂਦੀ ਹੈ।
- TLS: ਹੈਂਡਸ਼ੇਕ ਤੋਂ ਬਾਅਦ ALPN ਪੜ੍ਹਿਆ ਜਾਂਦਾ ਹੈ; ਜੇਕਰ `h2` ’ਤੇ ਸਹਿਮਤੀ ਹੋ ਜਾਂਦੀ ਹੈ, ਤਾਂ TLS ਸਟ੍ਰੀਮ ਵੰਡ ਕੇ HTTP/2 ਵਿੱਚ ਲੈ ਜਾਂਦਾ ਹੈ; `H2PriorKnowledge` ਵੱਲੋਂ `h2` ’ਤੇ ਸਹਿਮਤੀ ਨਾ ਹੋਣ ’ਤੇ ਸਿੱਧਾ ਪ੍ਰੋਟੋਕੋਲ ਟਰੁੱਟੀ ਰਿਟਰਨ ਕੀਤੀ ਜਾਂਦੀ ਹੈ, ਹੋਰ ਸਟ੍ਰੈਟਜੀਆਂ HTTP/1.1 ’ਤੇ ਵਾਪਸ ਆਉਂਦੀਆਂ ਹਨ।

ਜੇ URL ਦਾ ਹੋਸਟ IPv4 ਜਾਂ IPv6 ਲਿਟੇਰਲ ਹੈ ਤਾਂ ਸਿੱਧਾ ਕਨੈਕਟ ਕੀਤਾ ਜਾਂਦਾ ਹੈ, DNS ਕੁਛੜੀ ਨਹੀਂ ਕੀਤੀ ਜਾਂਦੀ; ਹੋਰ ਹੋਸਟਾਂ ਲਈ RFC 8305 ਦੇ ਹੈਪੀ ਐਬਲਸ v2 ਅਨੁਸਾਰ: AAAA ਅਤੇ A ਦੀ ਪੁੰਜ ਕੁਛੜੀ, ਫੈਮਿਲੀ-ਅਨੁਸਾਰ ਇੰਟਰਲੀਵਿਡ ਸॉਰਟ, ਹਰ 250 ਮਿਲੀਸਿਕੰਟ ਬਾਅਦ ਅਗਲੀ ਕਨੈਕਸ਼ਨ ਸ਼ੁਰੂ ਕੀਤੀ ਜਾਂਦੀ ਹੈ, ਪਹਿਲੀ ਸਫ਼ਲ ਕਨੈਕਸ਼ਨ ਜਿੱਤਦੀ ਹੈ ਅਤੇ ਬਾਕੀ ਚੇਤਨਾਂ ਰੱਦ ਕੀਤੀਆਂ ਜਾਂਦੀਆਂ ਹਨ। ਕਿਸੇ ਵੀ ਫੈਮਿਲੀ ਦੀ ਕੁਛੜੀ ਫੇਲ੍ਹ ਜਾਂ ਖਾਲੀ ਹੋਣਾ ਦੂਜੀ ਫੈਮਿਲੀ ਨੂੰ ਰੋਕਦਾ ਨਹੀਂ।

ਰੀਡਾਇਰੈਕਟ ਡਿਫ਼ੋਲਟ ਅਧਿਕਤਮ 5 ਹਓਪ, 301, 302, 303, 307, 308 ਦੇ ਸਮਰੱਥਨ ਨਾਲ। 303 ਅਤੇ 301/302 ਦਾ ਗੈਰ-ਆਈਡੀਓਟੈਂਟ ਰਿਕੁੈਸਟ `GET` ਵਿੱਚ ਬਦਲ ਜਾਂਦਾ ਹੈ ਅਤੇ ਰਿਕੁੈਸਟ ਬਾਡੀ ਛੱਡ ਦਿੱਤੀ ਜਾਂਦੀ ਹੈ, ਇਸ ਲਈ ਰਿਕੁੈਸਟ ਬਾਡੀ ਦੱਸਣ ਵਾਲੇ ਫੀਲਡ ਹਟਾਏ ਜਾਂਦੇ ਹਨ; 307/308 ਮੈਥਡ ਅਤੇ ਰੀਪਲੇਬਲ ਰਿਕੁੈਸਟ ਬਾਡੀ ਬਰਕਰਾਰ ਰੱਖਦੇ ਹਨ, ਰੀਪਲੇ ਨਹੀਂ ਹੋ ਸਕਿਆ ਤਾਂ ਰਿਸਪਾਂਸ ਜਿਵੇਂ ਹੈ ਉਹੀ ਵਾਪਸ ਕੀਤਾ ਜਾਂਦਾ ਹੈ। ਰਿਲੇਟਿਵ `Location` RFC 3986 ਅਨੁਸਾਰ ਜੋੜਿਆ ਜਾਂਦਾ ਹੈ, `#fragment` ਵਰਗੇ ਸਿਰਫ਼ ਫਰੈਗਮੈਂਟ ਰਿਫ਼ਰੈਂਸ ਮੌਜੂਦਾ ਪਾਥ ਅਤੇ ਕੁਛੜੀ ਸਟ੍ਰਿੰਗ ਬਰਕਰਾਰ ਰੱਖਦੇ ਹਨ, ਕ੍ਰਾਸ-ਸੋਰਸ ਹਓਪ 'ਤੇ `authorization`, `cookie`, `proxy-authorization` ਅਤੇ ਪੁਰਾਣਾ `host` ਫੀਲਡ ਹਟਾਏ ਜਾਂਦੇ ਹਨ। ਹਓਪ ਖਤਮ ਹੋਣ 'ਤੇ `ReqError::TooManyRedirect` ਵਾਪਸ ਕੀਤਾ ਜਾਂਦਾ ਹੈ; `with_max_redirect` ਨੂੰ 0 'ਤੇ ਸੈਟ ਕਰਨ 'ਤੇ ਫੋਲੋ ਨਹੀਂ ਕੀਤਾ ਜਾਂਦਾ, ਸਿੱਧਾ `3xx` ਰਿਸਪਾਂਸ ਵਾਪਸ ਕੀਤਾ ਜਾਂਦਾ ਹੈ।

## ਫ਼ਾਈਲ ਵਿਵਸਥਾ

- `src/client/`: ਕਲਾਇੰਟ, ਬਿਲਡਰ, ਰਿਕਵੈਸਟ ਅਤੇ ਰਿਸਪਾਂਸ, ਡਿਫ਼ਾਲਟ ਕਲਾਇੰਟ ਅਤੇ ਪ੍ਰੋਟੋਕੋਲ ਡਿਸਪੈਚ। ਕਾਰਜ ਅਨੁਸਾਰ ਇਸਨੂੰ `mod.rs` (ਕਲਾਇੰਟ ਕੋਰ ਅਤੇ ਪ੍ਰੋਟੋਕੋਲ ਡਿਸਪੈਚ), `builder.rs` (ਕਲਾਇੰਟ ਨੀਤੀਆਂ ਅਤੇ TLS ਸੰਰਚਨਾ), `h2_pool.rs` (ਮਲਟੀਪਲੈਕਸਡ ਕਨੈਕਸ਼ਨ ਸੂਚੀ ਅਤੇ ਖਾਲੀ ਸਫ਼ਾਈ), `request.rs` (ਰਿਕਵੈਸਟ ਮਾਡਲ ਅਤੇ ਬਿਲਡਰ), `response.rs` (ਰਿਸਪਾਂਸ ਹੈਡਰ ਅਤੇ ਸਟ੍ਰੀਮ ਕੀਤਾ ਰਿਸਪਾਂਸ ਬਾਡੀ), `conn.rs` (ਟ੍ਰਾਂਸਫ਼ਰ ਅਤੇ ਕਨੈਕਸ਼ਨ ਲੀਜ਼), `redirect.rs` (ਰੀਡਾਇਰੈਕਸ਼ਨ ਮੁੜ-ਪਲੇ), ਅਤੇ `default.rs` (ਥ੍ਰੈੱਡ-ਲੋਕਲ ਡਿਫ਼ਾਲਟ ਕਲਾਇੰਟ) ਵਿੱਚ ਵੰਡਿਆ ਗਿਆ ਹੈ।
- `src/mid.rs`: `AsyncFn` ਮਿਡਲਵੇਅਰ, `Next`, `pipe`, `Middleware` ਅਤੇ ਰੀਤਰਾਈ, ਟਾਈਮਆਊਟ, ਹੈੱਡਰ ਇੰਜੈਕਸ਼ਨ।
- `src/auth.rs`: URL ਪਰਸਿੰਗ ਅਤੇ 24 ਬਾਈਟ ਇਨਲਾਈਨ ਔਥਾਰਿਟੀ।
- `src/pool/`: ਸਾਈਟ ਅਤੇ ਕੁੱਲ ਪਰਿਮਾਣ ਅਨੁਸਾਰ ਨਿਯੰਤਰਿਤ ਖਾਲੀ ਕਨੈਕਸ਼ਨ ਪੂਲ ਅਤੇ ਰੀਕਲੇਮ ਹੁੱਕ, ਜਿਨ੍ਹਾਂ ਨੂੰ `mod.rs` (ਨੀਤੀਆਂ), `inner.rs` (ਸਾਈਟ ਸੂਚੀ ਅਤੇ LRU ਹੀਪ), `lease.rs` (ਪੂਲ ਹੈਂਡਲ ਅਤੇ ਲੀਜ਼), ਅਤੇ `reclaim.rs` (ਰੀਕਲੇਮ ਹੁੱਕ) ਵਿੱਚ ਵੰਡਿਆ ਗਿਆ ਹੈ।
- `src/h1/`: HTTP/1.1 ਹੈਡਰ ਵਿਊ, ਚੰਕਡ ਰੀਡਿੰਗ ਅਤੇ ਰਿਕਵੈਸਟ ਐਨਕੋਡਿੰਗ, ਜਿਨ੍ਹਾਂ ਨੂੰ `scan.rs`, `head.rs`, `conn.rs`, ਅਤੇ `encode.rs` ਵਿੱਚ ਵੰਡਿਆ ਗਿਆ ਹੈ; ਆਮ ਗ੍ਰਾਮਰ ਅਤੇ ਰੀਡ ਵਿੰਡੋ `hio_http1` ਤੋਂ ਆਉਂਦੀਆਂ ਹਨ, `scan.rs` ਵਿੱਚ ਕੇਵਲ HTTP/1.1 ਲਈ ਵਿਸ਼ੇਸ਼ ਹਲਕਾ ਢਾਂਚਾ ਰੱਖਿਆ ਗਿਆ ਹੈ।
- `src/h2/`: HTTP/2 ਕਲਾਇੰਟ ਮਲਟੀਪਲੈਕਸਿੰਗ, ਦੋ-ਤਰਫ਼ਾ ਫਲੋ ਕੰਟਰੋਲ, ਸਟ੍ਰੀਮ ਸਟੇਟ ਮਸ਼ੀਨ ਅਤੇ ਕਨੈਕਸ਼ਨ ਐਂਟਰੀ ਪੁਆਇੰਟ, ਜਿਨ੍ਹਾਂ ਨੂੰ `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, ਅਤੇ `stream.rs` ਵਿੱਚ ਵੰਡਿਆ ਗਿਆ ਹੈ; ਫ੍ਰੇਮ ਐਨਕੋਡਿੰਗ/ਡੀਕੋਡਿੰਗ ਅਤੇ ਸਥਿਰਾਂਕ `hio_h2::frame` ਤੋਂ ਆਉਂਦੇ ਹਨ।
- `src/error.rs`: ਇੱਕਜੋਟੀ `ReqError`, ਡਿਪੈਂਡੰਸੀ ਗਲਤੀਆਂ ਸਪਸ਼ਟ ਤੌਰ 'ਤੇ ਫਾਰਵਾਰਡ ਕੀਤੀਆਂ ਜਾਂਦੀਆਂ ਹਨ।
- `tests/client.rs`: HTTP/1.1, HTTP/2, ਫਾਈਲ ਆਪਲੋਡ, ਰੀਡਾਇਰੈਕਟ, JSON, ਮਿਡਲਵੇਅਰ, ਡਿਫ਼ੋਲਟ ਕਲਾਇੰਟ ਅਤੇ TLS ਈਂਡ-ਟੂ-ਈਂਡ ਕੇਸ।
- `tests/read_timeout.rs`: ਰੀਡਿੰਗ ਆਈਡਲ ਟਾਈਮਆਊਟ, ਹੌਲੀ ਸਟ੍ਰੀਮ ਰੀਸੈੱਟ, ਵੱਡੀ ਬਾਡੀ ਟ੍ਰੰਕੇਸ਼ਨ, ਰੀਡਾਇਰੈਕਸ਼ਨ ਇਨਹੈਰਿਟੈਂਸੀ ਅਤੇ HTTP/2 ਮਲਟੀਪਲੈਕਸਡ ਜ਼ੌਂਬੀ ਕਨੈਕਸ਼ਨਾਂ ਦੇ ਨਿਕਾਸੀ ਲਈ ਟੈਸਟ ਕੇਸ।
- `tests/h1.rs`: HTTP/1.1 ਮੈਸੇਜ ਸਕੈਨਿੰਗ ਅਤੇ ਹੈਡਰ ਪਾਰਸਿੰਗ ਲਈ ਟੈਸਟ ਕੇਸ।
- `tests/h2.rs`: HPACK ਐਨਕੋਡ/ਡੀਕੋਡ, ਫਰੇਮ ਸਟੇਟ ਮੈਸ਼ੀਨ, ਫਲੋ ਕੰਟਰੋਲ, ਕੈਂਸਲ ਅਤੇ ਵੇਕਅੱਪ ਰਿਗ੍ਰੈਸ਼ਨ ਕੇਸ।
- `tests/pool.rs`: ਕਨੈਕਸ਼ਨ ਪੂਲ ਲੀਜ਼, ਸਾਈਟ ਉੱਪਰੀ ਸੀਮਾ ਅਤੇ ਰੀਕਲੇਮ ਲਈ ਟੈਸਟ ਕੇਸ।
- `tests/miri_mem.rs`: ਕੈਂਸਲ, ਅੱਧੀ-ਪੈਕੇਟ ਰੀਤਰਾਈ, ਸੱਟ੍ਰੀ ਕੈਂਸਲ, ਰੀਸਾਈਕਲ ਜ਼ੀਰੋ ਅਤੇ ਹਜ਼ਾਰ ਕਨੈਕਸ਼ਨ ਡੈਨਸਿਟੀ ਆਡਿਟ।

## ਟੈਸਟ

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` ਦੀ ਸਿਮੂਲੇਸ਼ਨ ਹਿੱਸੀ Miri ਦੇ ਟ੍ਰੀ ਬੋਰੋਜ਼ ਅਤੇ ਸਖ਼ਤ ਸੋਰਸ ਚੈੱਕ ਅਧੀਨ ਚੱਲਦੀ ਹੈ; ਅਸਲ ਲੂਪਬੈਕ ਹਿੱਸੀ Linux ਅਤੇ macOS 'ਤੇ ਹਜ਼ਾਰ ਕੀਪ-ਅਲਾਈਵ ਕਨੈਕਸ਼ਨ ਬਣਾਉਂਦੀ ਹੈ, `ktls_cnt`, `user_tls_size`, `rss_delta_kb` ਅਤੇ `kb_per_conn` ਪ੍ਰਿੰਟ ਕਰਦੀ ਹੈ, ਅਤੇ ਵੈਰੀਫਾਈ ਕਰਦੀ ਹੈ ਕਿ ਡਿਸਕ੍ਰਿਪਟਰ ਗਿਣਤੀ ਸ਼ੁਰੂਆਤੀ ਪੜਾਅ 'ਤੇ ਵਾਪਸ ਆਈ ਹੈ। Linux 'ਤੇ `ktls` ਐਨੇਬਲ ਹੈ ਅਤੇ ਕਰਨਲ ਵਿੱਚ `tls` ਮਾਡਿਊਲ ਲੋਡ ਹੈ ਤਾਂ `ktls_cnt` 1000 ਹੋਣਾ ਚਾਹੀਦਾ ਹੈ, `user_tls_size` 0 ਹੋਣਾ ਚਾਹੀਦਾ ਹੈ; ਨਹੀਂ ਤਾਂ ਯੂਜ਼ਰ-ਸਪੇਸ TLS 'ਤੇ ਵਾਪਸ ਆਉਂਦਾ ਹੈ, ਪ੍ਰਤੀ-ਕਨੈਕਸ਼ਨ ਆਕਾਈਲਪਤੀ 2 KB ਤੋਂ ਘੱਟ ਹੈ।

## ਪ੍ਰਦਰਸ਼ਨ ਮੁਲਾਂਕਣ ਵੇਰਵਾ

${ ./bench/detail.md }
