//! HTTP/1.1 read-idle timeouts, pooling and request overrides.

use std::{cell::Cell, io::ErrorKind, net::Ipv4Addr, rc::Rc, str::from_utf8, time::Duration};

use hio_buf::LocalBufMut;
use hio_exec::{Executor, sleep, spawn_local};
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_req::{
  AlpnPolicy, ClientBuilder, ReqError, clear_default_client, get, install_default_client,
};
use hio_tcp::TcpListener;
use hio_trait::{AsyncReadRent, AsyncWriteRent, DriverCfg, IoError, IoResult};

use super::common::{build_client, write_all_flush};

/// Reads until `\r\n\r\n` and returns `(path, remaining_buf)`.
async fn read_h1_path<S: AsyncReadRent>(stream: &mut S, buf: &mut Vec<u8>) -> IoResult<String> {
  loop {
    if let Some(pos) = buf.windows(4).position(|win| win == b"\r\n\r\n") {
      let head_len = pos + 4;
      let line = from_utf8(&buf[..head_len])
        .unwrap_or_default()
        .lines()
        .next()
        .unwrap_or_default();
      let path = line.split(' ').nth(1).unwrap_or("/").to_owned();
      buf.drain(..head_len);
      return Ok(path);
    }
    let chunk = LocalBufMut::with_cap(4096);
    let (res, chunk) = stream.read(chunk).await;
    match res {
      Ok(0) => return Err(IoError::from(ErrorKind::UnexpectedEof)),
      Ok(cnt) => buf.extend_from_slice(&chunk.as_slice()[..cnt]),
      Err(err) => return Err(err),
    }
  }
}

/// Serves one HTTP/1.1 script covering head delays, slow streams, stalls and redirects.
async fn serve_h1_script<S: AsyncReadRent + AsyncWriteRent>(mut stream: S) {
  let mut buf = Vec::new();
  loop {
    let Ok(path) = read_h1_path(&mut stream, &mut buf).await else {
      return;
    };
    match path.as_str() {
      "/delay-ok" => {
        sleep(Duration::from_millis(120)).await;
        if !write_all_flush(
          &mut stream,
          b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nslow",
        )
        .await
        {
          return;
        }
      }
      "/hang-head" => {
        sleep(Duration::from_secs(10)).await;
        return;
      }
      "/trickle-head" => {
        for part in [
          b"HTTP/1.1 200 OK\r\n".as_slice(),
          b"X-Slow: 1\r\n".as_slice(),
          b"Content-Length: 2\r\n\r\nok".as_slice(),
        ] {
          sleep(Duration::from_millis(60)).await;
          if !write_all_flush(&mut stream, part).await {
            return;
          }
        }
      }
      "/slow-chunked" => {
        if !write_all_flush(
          &mut stream,
          b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
        )
        .await
        {
          return;
        }
        for chunk in [
          b"5\r\nhello\r\n".as_slice(),
          b"1\r\n \r\n".as_slice(),
          b"5\r\nworld\r\n".as_slice(),
        ] {
          sleep(Duration::from_millis(60)).await;
          if !write_all_flush(&mut stream, chunk).await {
            return;
          }
        }
        sleep(Duration::from_millis(60)).await;
        if !write_all_flush(&mut stream, b"0\r\n\r\n").await {
          return;
        }
      }
      "/slow-len" => {
        if !write_all_flush(
          &mut stream,
          b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n",
        )
        .await
        {
          return;
        }
        for part in [b"hello".as_slice(), b" ".as_slice(), b"world".as_slice()] {
          sleep(Duration::from_millis(60)).await;
          if !write_all_flush(&mut stream, part).await {
            return;
          }
        }
      }
      "/stall-chunked" => {
        if !write_all_flush(
          &mut stream,
          b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nfirst\r\n",
        )
        .await
        {
          return;
        }
        sleep(Duration::from_secs(10)).await;
        return;
      }
      "/stall-len" => {
        if !write_all_flush(
          &mut stream,
          b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nfirst",
        )
        .await
        {
          return;
        }
        sleep(Duration::from_secs(10)).await;
        return;
      }
      "/stall-large" => {
        if !write_all_flush(
          &mut stream,
          b"HTTP/1.1 200 OK\r\nContent-Length: 300000\r\n\r\npart",
        )
        .await
        {
          return;
        }
        sleep(Duration::from_secs(10)).await;
        return;
      }
      "/redir-stall" => {
        if !write_all_flush(
          &mut stream,
          b"HTTP/1.1 302 Found\r\nLocation: /stall-chunked\r\nContent-Length: 0\r\n\r\n",
        )
        .await
        {
          return;
        }
      }
      "/redir-slow-307" => {
        if !write_all_flush(
          &mut stream,
          b"HTTP/1.1 307 Temporary Redirect\r\nLocation: /slow-chunked\r\nContent-Length: 0\r\n\r\n",
        )
        .await
        {
          return;
        }
      }
      _ => {
        if !write_all_flush(
          &mut stream,
          b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok",
        )
        .await
        {
          return;
        }
      }
    }
  }
}

/// Accept loop incrementing `accept_cnt` per connection.
async fn accept_h1(listener: TcpListener<MockDriver>, accept_cnt: Rc<Cell<usize>>) {
  loop {
    let Ok((stream, _)) = listener.accept().await else {
      return;
    };
    accept_cnt.set(accept_cnt.get() + 1);
    drop(spawn_local(serve_h1_script(stream)));
  }
}

#[test]
fn h1_default_read_timeout_none_and_head_stall_evicts_socket() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core, (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("addr");
    let accept_cnt = Rc::new(Cell::new(0usize));
    drop(spawn_local(accept_h1(listener, Rc::clone(&accept_cnt))));
    let base = format!("http://127.0.0.1:{}/", addr.port());

    // Default client has `read_timeout == None`, so a 120ms delayed head succeeds.
    let no_limit = build_client(&driver, None, AlpnPolicy::Http1Only);
    // Prime one pooled connection with a per-request 50ms timeout; `H1Lease::release` must clear
    // it back to `None` before pooling so the next request (120ms delay, no timeout) succeeds.
    let fast_ok = no_limit
      .get(format!("{base}ok"))
      .read_timeout(Duration::from_millis(50))
      .send()
      .await
      .expect("fast-ok")
      .into_buf()
      .await
      .expect("fast-ok body");
    assert_eq!(fast_ok.as_slice(), b"ok");
    assert_eq!(no_limit.idle_conn_cnt(), 1);
    let body = no_limit
      .get(format!("{base}delay-ok"))
      .send()
      .await
      .expect("delay-ok on cleaned pooled conn")
      .into_buf()
      .await
      .expect("delay-ok body");
    assert_eq!(body.as_slice(), b"slow");
    assert_eq!(no_limit.idle_conn_cnt(), 1);
    assert_eq!(accept_cnt.get(), 1);

    // With `with_read_timeout(80ms)`, a hung head returns Timeout without pooling.
    let timed = build_client(
      &driver,
      Some(Duration::from_millis(80)),
      AlpnPolicy::Http1Only,
    );
    let err = timed
      .get(format!("{base}hang-head"))
      .send()
      .await
      .expect_err("hung head must time out");
    assert!(matches!(err, ReqError::Timeout), "got {err:?}");
    assert_eq!(timed.idle_conn_cnt(), 0);
  });
}

#[test]
fn h1_slow_chunk_li_reset_idle_timer_and_stall_drops_socket() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core, (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("addr");
    let accept_cnt = Rc::new(Cell::new(0usize));
    drop(spawn_local(accept_h1(listener, Rc::clone(&accept_cnt))));
    let base = format!("http://127.0.0.1:{}/", addr.port());

    let client = build_client(
      &driver,
      Some(Duration::from_millis(100)),
      AlpnPolicy::Http1Only,
    );

    // 1. Slow chunked response: total 240ms > 100ms, each gap 60ms < 100ms -> succeeds & pools.
    let mut resp = client
      .get(format!("{base}slow-chunked"))
      .send()
      .await
      .expect("slow chunked head");
    assert_eq!(resp.read_timeout(), Some(Duration::from_millis(100)));
    let mut out = Vec::new();
    while let Some(chunk) = resp.chunk_managed().await.expect("chunk") {
      out.extend_from_slice(&chunk);
    }
    assert_eq!(out.as_slice(), b"hello world");
    assert_eq!(client.idle_conn_cnt(), 1);

    // 2. Slow Content-Length body reuses the pooled connection and succeeds via `into_buf`.
    let body = client
      .get(format!("{base}slow-len"))
      .send()
      .await
      .expect("slow len head")
      .into_buf()
      .await
      .expect("slow len body");
    assert_eq!(body.as_slice(), b"hello world");
    assert_eq!(client.idle_conn_cnt(), 1);
    assert_eq!(accept_cnt.get(), 1);

    // 3. Mid-body stall on chunked response -> returns first chunk, then Timeout & drops socket.
    let mut resp = client
      .get(format!("{base}stall-chunked"))
      .send()
      .await
      .expect("stall chunked head");
    let first = resp
      .chunk_managed()
      .await
      .expect("first chunk")
      .expect("non-empty first chunk");
    assert_eq!(first.as_slice(), b"first");
    let err = resp
      .chunk_managed()
      .await
      .expect_err("second chunk must time out");
    assert!(matches!(err, ReqError::Timeout), "got {err:?}");
    assert_eq!(client.idle_conn_cnt(), 0);

    // 4. Mid-body stall on Content-Length body -> `into_buf` returns Timeout & drops socket.
    let resp = client
      .get(format!("{base}stall-len"))
      .send()
      .await
      .expect("stall len head");
    let err = resp.into_buf().await.expect_err("stall len must time out");
    assert!(matches!(err, ReqError::Timeout), "got {err:?}");
    assert_eq!(client.idle_conn_cnt(), 0);

    // 5. Large fixed-length body (> 256 KiB owned-fallback path) stall -> Timeout & drops socket.
    let resp = client
      .get(format!("{base}stall-large"))
      .send()
      .await
      .expect("stall large head");
    let err = resp
      .into_buf()
      .await
      .expect_err("stall large body must time out");
    assert!(matches!(err, ReqError::Timeout), "got {err:?}");
    assert_eq!(client.idle_conn_cnt(), 0);
  });
}

#[test]
fn h1_per_request_override_redirect_default_client_and_response_setter() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core, (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("addr");
    let accept_cnt = Rc::new(Cell::new(0usize));
    drop(spawn_local(accept_h1(listener, Rc::clone(&accept_cnt))));
    let base = format!("http://127.0.0.1:{}/", addr.port());

    // Client has short read_timeout (50ms), per-request overrides to 100ms across 307 redirect.
    let client = build_client(
      &driver,
      Some(Duration::from_millis(50)),
      AlpnPolicy::Http1Only,
    );
    let body = client
      .post(format!("{base}redir-slow-307"))
      .body_buf(b"abc".as_slice())
      .read_timeout(Duration::from_millis(100))
      .send()
      .await
      .expect("307 slow head")
      .into_buf()
      .await
      .expect("307 slow body");
    assert_eq!(body.as_slice(), b"hello world");

    // 302 redirect preserves per-request `read_timeout` into the final response body.
    let mut resp = client
      .get(format!("{base}redir-stall"))
      .read_timeout(Duration::from_millis(60))
      .send()
      .await
      .expect("302 stall head");
    assert_eq!(resp.read_timeout(), Some(Duration::from_millis(60)));
    let first = resp.chunk_managed().await.expect("first").expect("chunk");
    assert_eq!(first.as_slice(), b"first");
    let err = resp.chunk_managed().await.expect_err("stalled after redir");
    assert!(matches!(err, ReqError::Timeout), "got {err:?}");

    // `Response::set_read_timeout(Some(..))` applies dynamically even if request had `None`.
    let unrestricted = build_client(&driver, None, AlpnPolicy::Http1Only);
    let mut resp = unrestricted
      .get(format!("{base}stall-chunked"))
      .send()
      .await
      .expect("unrestricted head");
    let first = resp.chunk_managed().await.expect("first").expect("chunk");
    assert_eq!(first.as_slice(), b"first");
    resp.set_read_timeout(Some(Duration::from_millis(50)));
    assert_eq!(resp.read_timeout(), Some(Duration::from_millis(50)));
    let err = resp
      .chunk_managed()
      .await
      .expect_err("dynamic read_timeout");
    assert!(matches!(err, ReqError::Timeout), "got {err:?}");

    // `DefaultRequestBuilder::read_timeout` works through the thread-local client.
    install_default_client(unrestricted);
    let err = get(format!("{base}hang-head"))
      .read_timeout(Duration::from_millis(50))
      .send()
      .await
      .expect_err("default builder read_timeout");
    clear_default_client();
    assert!(matches!(err, ReqError::Timeout), "got {err:?}");
  });
}

#[test]
fn h1_total_timeout_composes_with_read_timeout() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core, (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("addr");
    let accept_cnt = Rc::new(Cell::new(0usize));
    drop(spawn_local(accept_h1(listener, Rc::clone(&accept_cnt))));
    let base = format!("http://127.0.0.1:{}/", addr.port());

    // Header arrives in 3 parts spaced by 60ms (total 180ms).
    // Each read gap < read_timeout (100ms), yet overall `timeout` (130ms) fires first.
    let client = ClientBuilder::new(Rc::clone(&driver))
      .with_clock(Rc::clone(&driver))
      .with_timeout(Duration::from_millis(130))
      .with_read_timeout(Duration::from_millis(100))
      .build()
      .expect("client");
    let err = client
      .get(format!("{base}trickle-head"))
      .send()
      .await
      .expect_err("total deadline must win");
    assert!(matches!(err, ReqError::Timeout), "got {err:?}");
  });
}
