//! Middleware, default clients, DNS resolution and custom clocks.

use std::{
  cell::Cell,
  future::pending,
  net::{Ipv4Addr, SocketAddr},
  num::NonZeroU8,
  rc::Rc,
  str::from_utf8,
  time::Duration,
};

use hio_buf::{LocalBuf, WriteRentExt};
use hio_dns::{DnsCfg, DnsError, Resolver};
use hio_exec::{Executor, spawn_local};
use hio_fs::{File, OpenOpt, create_dir_all};
use hio_http_base::vocab::{Method, StatusCode};
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_req::{
  ClientBuilder, ReqError, Request, Response, clear_default_client, delete, get,
  install_default_client,
  mid::{Middleware, Next, RetryCfg, bearer_auth_mid, header_mid, pipe, retry_mid, timeout_mid},
  post, put, request,
};
use hio_tcp::TcpListener;
use hio_trait::{AsyncReadRent, AsyncWriteRent, Clock, DriverCfg};

use super::common::{
  build_client, build_localhost_client, content_len, fill, listen_h1, read_head, response,
};

/// Server that truncates the response of every connection it accepts.
async fn serve_truncate<S: AsyncReadRent + AsyncWriteRent>(mut stream: S, cnt: Rc<Cell<usize>>) {
  cnt.set(cnt.get() + 1);
  let mut buf = Vec::new();
  let Ok(head_end) = read_head(&mut stream, &mut buf).await else {
    return;
  };
  let head = buf[..head_end].to_vec();
  let len = content_len(&head);
  while buf.len() < head_end + len {
    if !fill(&mut stream, &mut buf).await {
      return;
    }
  }
  let _ = stream
    .write_all(LocalBuf::from_static(b"HTTP/1.1 200 OK\r\nContent-Len"))
    .await;
}

#[test]
fn retry_mid_does_not_replay_a_file_body() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("truncating address");
    let cnt = Rc::new(Cell::new(0usize));
    let accept_cnt = Rc::clone(&cnt);
    let _server = spawn_local(async move {
      loop {
        let Ok((stream, _peer)) = listener.accept().await else {
          return;
        };
        drop(spawn_local(serve_truncate(stream, Rc::clone(&accept_cnt))));
      }
    });
    let client = build_client(&driver);
    create_dir_all(&*driver, "/w")
      .await
      .expect("create mock root");
    let path = "/w/put.bin";
    let payload: Vec<u8> = (0..1024).map(|idx| (idx % 251) as u8).collect();
    let file = OpenOpt::new(Rc::clone(&driver))
      .read(true)
      .write(true)
      .create(true)
      .truncate(true)
      .open(path)
      .await
      .expect("open file");
    let (res, _) = file
      .write_all_at(LocalBuf::copy_from_slice(&payload), 0)
      .await;
    res.expect("write file");
    let file = File::open(Rc::clone(&driver), path).await.expect("reopen");
    let err = client
      .put(format!("http://127.0.0.1:{}/upload", addr.port()))
      .body_file(file, 0, payload.len() as u64)
      .send_with(retry_mid(
        RetryCfg::new().with_delay(Duration::from_millis(1)),
      ))
      .await
      .expect_err("a file body cannot be replayed");
    assert!(
      matches!(err, ReqError::UnexpectedEof),
      "unexpected error: {err:?}"
    );
    assert_eq!(cnt.get(), 1, "the request must not be retried");
  });
}

/// Server that truncates the first response and answers the second one.
async fn flaky_server(listener: TcpListener<MockDriver>) {
  let Ok((mut first, _peer)) = listener.accept().await else {
    return;
  };
  let mut buf = Vec::new();
  let _ = read_head(&mut first, &mut buf).await;
  let _ = first
    .write_all(LocalBuf::from_static(b"HTTP/1.1 200 OK\r\nContent-Len"))
    .await;
  drop(first);

  let Ok((mut second, _peer)) = listener.accept().await else {
    return;
  };
  let mut buf = Vec::new();
  if read_head(&mut second, &mut buf).await.is_ok() {
    let out = response("200 OK", b"recovered");
    let _ = second.write_all(LocalBuf::copy_from_slice(&out)).await;
    let _ = second.flush().await;
  }
}

#[test]
fn retry_middleware_recovers_from_a_truncated_response() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("flaky address");
    drop(spawn_local(flaky_server(listener)));
    let client = build_client(&driver);
    let cfg = RetryCfg::new()
      .with_max_retry(2)
      .with_delay(Duration::from_millis(1));
    let resp = client
      .get(format!("http://127.0.0.1:{}/flaky", addr.port()))
      .send_with(retry_mid(cfg))
      .await
      .expect("retried request");
    assert_eq!(
      resp.into_buf().await.expect("retried body").as_slice(),
      b"recovered"
    );
    // The failed connection was discarded and the healthy one is idle.
    assert_eq!(client.idle_conn_cnt(), 1);
    assert_eq!(client.buf_live_block_cnt(), 0);
  });
}

/// Server that accepts a request and never answers.
async fn stalled_server(listener: TcpListener<MockDriver>) {
  let Ok((mut stream, _peer)) = listener.accept().await else {
    return;
  };
  let mut buf = Vec::new();
  let _ = read_head(&mut stream, &mut buf).await;
  pending::<()>().await;
}

/// Server that answers one `302` with a chunked body that never ends.
async fn redirect_drip_server(listener: TcpListener<MockDriver>) {
  let Ok((mut stream, _peer)) = listener.accept().await else {
    return;
  };
  let mut buf = Vec::new();
  let _ = read_head(&mut stream, &mut buf).await;
  let head = b"HTTP/1.1 302 Found\r\nLocation: /next\r\nTransfer-Encoding: chunked\r\n\r\n";
  if stream
    .write_all(LocalBuf::copy_from_slice(head))
    .await
    .0
    .is_err()
  {
    return;
  }
  let _ = stream.flush().await;
  loop {
    if stream
      .write_all(LocalBuf::copy_from_slice(b"1\r\nx\r\n"))
      .await
      .0
      .is_err()
    {
      return;
    }
    if stream.flush().await.is_err() {
      return;
    }
  }
}

/// Server that advertises a huge body but sends one byte and closes.
async fn short_body_server(listener: TcpListener<MockDriver>) {
  let Ok((mut stream, _peer)) = listener.accept().await else {
    return;
  };
  let mut buf = Vec::new();
  let _ = read_head(&mut stream, &mut buf).await;
  let response = b"HTTP/1.1 200 OK\r\nContent-Length: 1073741824\r\n\r\nx";
  let _ = stream.write_all(LocalBuf::copy_from_slice(response)).await;
  let _ = stream.flush().await;
}

#[test]
fn huge_content_length_does_not_preallocate_the_body() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("short body address");
    let _server = spawn_local(short_body_server(listener));
    let client = build_client(&driver);
    let resp = client
      .get(format!("http://127.0.0.1:{}/short", addr.port()))
      .send()
      .await
      .expect("short body head");
    let err = resp.into_buf().await.expect_err("truncated body");
    assert!(matches!(err, ReqError::UnexpectedEof), "{err:?}");
  });
}

#[test]
fn total_timeout_bounds_redirect_body_drain() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("drip address");
    let _server = spawn_local(redirect_drip_server(listener));
    let client = build_client(&driver);
    // The server keeps streaming a `3xx` body; the one-shot deadline must cut
    // the drain instead of leaving the call parked on the read timeout.
    let out = hio_exec::timeout(
      Duration::from_secs(2),
      client
        .get(format!("http://127.0.0.1:{}/drip", addr.port()))
        .timeout(Duration::from_millis(50))
        .send(),
    )
    .await
    .expect("the request must not hang");
    assert!(matches!(out, Err(ReqError::Timeout)), "{out:?}");
  });
}

#[test]
fn timeout_middleware_cancels_a_stalled_exchange() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("stalled address");
    // Keep the join handle: a task parked on a pure future has no I/O owner,
    // so the handle is what keeps it alive until the test ends.
    let _server = spawn_local(stalled_server(listener));
    let client = build_client(&driver);
    let err = client
      .get(format!("http://127.0.0.1:{}/stall", addr.port()))
      .send_with(timeout_mid(Duration::from_millis(10)))
      .await
      .expect_err("timeout");
    match err {
      ReqError::Timeout => {}
      other => panic!("expected a timeout, got {other:?}"),
    }
  });
}

#[test]
fn header_mid_injects_missing_field() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let client = build_client(&driver);
    let url = format!("http://127.0.0.1:{}/mirror", addr.port());
    let resp = client
      .get(url.clone())
      .send_with(header_mid("x-extra", "v1"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("mirror body");
    let text = from_utf8(body.as_slice()).expect("mirror text");
    assert!(text.to_ascii_lowercase().contains("x-extra: v1"));

    let resp = client
      .get(url)
      .send_with(bearer_auth_mid("token"))
      .await
      .expect("bearer middleware");
    let body = resp.into_buf().await.expect("bearer body");
    let text = from_utf8(body.as_slice()).expect("bearer text");
    assert!(
      text
        .to_ascii_lowercase()
        .contains("authorization: bearer token")
    );
  });
}

#[test]
fn pipe_composes_raw_async_fn_mid() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let client = build_client(&driver);
    let url = format!("http://127.0.0.1:{}/ok", addr.port());
    let req_client = Rc::clone(&client);
    let service =
      async move |req: Request<MockDriver>| -> Result<Response<MockDriver, MockDriver>, ReqError> {
        client.execute(req).await
      };
    let stack = pipe(service, async |req, next: Next<_>| {
      let out = next.run(req).await?;
      let tag = out.header("x-test").map(str::to_owned);
      assert_eq!(tag.as_deref(), Some("yes"));
      Ok(out)
    });
    let req = req_client.get(url).into_request().expect("build request");
    let resp = stack(req).await.expect("piped request");
    assert_eq!(resp.into_buf().await.expect("piped body").as_slice(), b"ok");
  });
}

#[test]
fn default_client_serves_free_fn() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let client = build_client(&driver);
    install_default_client((*client).clone());
    let base = format!("http://127.0.0.1:{}/", addr.port());

    let body = get(format!("{base}ok"))
      .send()
      .await
      .expect("default get")
      .into_buf();
    assert_eq!(body.as_slice(), b"ok");

    let body = post(format!("{base}echo"))
      .body_buf(b"default-post".as_slice())
      .send()
      .await
      .expect("default post")
      .into_buf();
    assert_eq!(body.as_slice(), b"default-post");

    let body = put(format!("{base}echo"))
      .body_buf(b"default-put".as_slice())
      .send()
      .await
      .expect("default put")
      .into_buf();
    assert_eq!(body.as_slice(), b"default-put");

    let status = delete(format!("{base}gone"))
      .send()
      .await
      .expect("default delete")
      .status();
    assert_eq!(status, StatusCode::from_u16(200));

    let resp = request(Method::Patch, format!("{base}echo"))
      .header("x-patch", "1")
      .body_buf(b"patched".as_slice())
      .send()
      .await
      .expect("default patch");
    assert_eq!(resp.into_buf().as_slice(), b"patched");

    clear_default_client();
    let err = get(format!("{base}ok"))
      .send()
      .await
      .expect_err("no default client");
    assert!(matches!(err, ReqError::NoDefaultClient));
  });
}

#[test]
fn custom_resolver_resolves_localhost() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let client = build_localhost_client(&driver, &core);
    let resp = client
      .get(format!("http://localhost:{}/ok", addr.port()))
      .send()
      .await
      .expect("resolved request");
    assert_eq!(
      resp.into_buf().await.expect("resolved body").as_slice(),
      b"ok"
    );
  });
}

#[test]
fn dns_timeout_surfaces_dns_error() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let cfg = DnsCfg::new()
      .with_nameserver_li(vec![SocketAddr::from(([127, 0, 0, 1], 5353))])
      .with_timeout(Duration::from_millis(5))
      .with_attempt_cnt(NonZeroU8::new(1).unwrap());
    let resolver = Resolver::new(core, cfg);
    let client = ClientBuilder::new(Rc::clone(&driver))
      .with_clock(Rc::clone(&driver))
      .with_resolver(resolver)
      .build()
      .expect("client");
    let err = client
      .get("http://missing.example/")
      .send()
      .await
      .expect_err("dns timeout");
    assert!(matches!(err, ReqError::Dns(DnsError::Timeout)), "{err:?}");

    let cnt = Rc::new(Cell::new(0usize));
    let cnt_ref = Rc::clone(&cnt);
    let svc = async |req: Request<MockDriver>| {
      cnt_ref.set(cnt_ref.get() + 1);
      client.execute(req).await
    };
    let stack = Middleware::new(svc).with_mid(retry_mid(RetryCfg::new().with_max_retry(2)));
    let req = client
      .get("http://missing.example/")
      .into_request()
      .expect("request");
    let err = stack.run(req).await.expect_err("retried dns timeout");
    assert!(matches!(err, ReqError::Dns(DnsError::Timeout)), "{err:?}");
    assert_eq!(cnt.get(), 3, "initial attempt + 2 retries");
  });
}

/// Clock with a fixed origin, used to prove the builder accepts a caller type.
struct FixedClock;

impl Clock for FixedClock {
  fn now_ns(&self) -> u64 {
    0
  }
}

#[test]
fn with_clock_accepts_a_custom_clock() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let clock = Rc::new(FixedClock);
  let client = ClientBuilder::new(Rc::clone(&driver))
    .with_clock(Rc::clone(&clock))
    .build()
    .expect("client builds with a custom clock");

  // The core keeps the caller clock alive beside the local handle.
  assert_eq!(Rc::strong_count(&clock), 2);
  drop(client);
  assert_eq!(Rc::strong_count(&clock), 1);
}
