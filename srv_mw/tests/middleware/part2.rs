use super::*;

#[test]
fn trace_log_counts_only_when_enabled() {
  let app = || {
    Router::new()
      .get("/hi", || async { "ok" })
      .layer(TraceLog::new())
  };

  // A disabled target measures nothing.
  init_test_logger(LevelFilter::Off);
  let resp = run_once(app(), &request("GET", "/hi", "x", &[], &[]));
  assert_eq!(resp.status, 200);
  assert_eq!(LOG_CNT.with(Cell::get), 0);

  // An enabled target writes exactly one line per request.
  init_test_logger(LevelFilter::Info);
  let resp = run_once(app(), &request("GET", "/hi", "x", &[], &[]));
  assert_eq!(resp.status, 200);
  assert_eq!(LOG_CNT.with(Cell::get), 1);
  let msg = LOG_MSG.with(|msg| msg.borrow().clone());
  assert!(msg.starts_with("GET /hi 200 127.0.0.1 "), "message: {msg}");
}

#[test]
fn trace_log_records_real_ip_and_stream_completion() {
  init_test_logger(LevelFilter::Info);
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let app = || {
      Router::new()
        .get("/stream", || async {
          let (tx, body) = StreamBody::channel(4);
          spawn_local(async move {
            sleep(Duration::from_millis(5)).await;
            tx.set_status(StatusCode::CREATED);
            let _ = tx.release_head();
            let _ = tx.send(LocalBuf::from_static(b"hello")).await;
            // The trace log must still be deferred while the stream is open.
            assert_eq!(LOG_CNT.with(Cell::get), 0);
            let _ = tx.send(LocalBuf::from_static(b"world")).await;
          })
          .detach();
          Response::stream_deferred(body)
        })
        .layer(TraceLog::new())
        .layer(RealIp::new().trusted())
    };
    let resp = request_once(
      &driver,
      app(),
      &request("GET", "/stream", "x", &[("x-real-ip", "203.0.113.9")], &[]),
    )
    .await;
    assert_eq!(resp.status, 201);
    assert_eq!(resp.body, b"helloworld");
    for _ in 0..16 {
      if LOG_CNT.with(Cell::get) > 0 {
        break;
      }
      yield_now().await;
    }
    assert_eq!(LOG_CNT.with(Cell::get), 1);
    assert_eq!(LOG_LVL.with(Cell::get), Some(Level::Info));
    assert_eq!(LOG_BYTE.with(Cell::get), Some(10));
    let msg = LOG_MSG.with(|msg| msg.borrow().clone());
    assert!(
      msg.starts_with("GET /stream 201 203.0.113.9 "),
      "unexpected trace message: {msg}"
    );
    assert!(
      msg.ends_with("us") || msg.ends_with("ms") || msg.ends_with('s'),
      "expected duration suffix: {msg}"
    );
  });
}

#[test]
fn trace_log_chains_with_user_on_done_callback() {
  init_test_logger(LevelFilter::Info);
  let user_done = Rc::new(Cell::new(None::<(u16, u64)>));
  let seen = Rc::clone(&user_done);
  let app = Router::new()
    .get("/chain", move || {
      let seen = Rc::clone(&seen);
      async move {
        let (tx, body) = StreamBody::channel(2);
        let body = body.on_done(move |done| {
          seen.set(Some((done.status.as_u16(), done.byte_cnt)));
        });
        let _ = tx.send(LocalBuf::from_static(b"abc")).await;
        Response::stream(body)
      }
    })
    .layer(TraceLog::new());

  let resp = run_once(app, &request("GET", "/chain", "x", &[], &[]));
  assert_eq!(resp.status, 200);
  assert_eq!(resp.body, b"abc");
  assert_eq!(user_done.get(), Some((200, 3)));
  assert_eq!(LOG_CNT.with(Cell::get), 1);
  assert_eq!(LOG_BYTE.with(Cell::get), Some(3));
}

/// Yields until the detached connection task emits at least one trace record.
async fn wait_for_log() {
  for _ in 0..20_000 {
    if LOG_CNT.with(Cell::get) > 0 {
      return;
    }
    yield_now().await;
  }
}

/// Outer test layer that drops the inner response before `write_response`.
#[derive(Clone, Copy)]
struct DropRespLayer;

/// Service produced by [`DropRespLayer`].
struct DropRespSvc<Inner> {
  /// Inner service whose response is dropped.
  inner: Inner,
}

impl<Inner> Layer<Inner> for DropRespLayer {
  type Service = DropRespSvc<Inner>;

  fn wrap(&self, inner: Inner) -> Self::Service {
    DropRespSvc { inner }
  }
}

impl<S, Inner: Service<S>> Service<S> for DropRespSvc<Inner> {
  async fn call(&self, ctx: Ctx<S>) -> Response {
    let _dropped = self.inner.call(ctx).await;
    Response::ok("aborted")
  }
}

/// Asserts compressed wire headers, `Vary` merge and `TraceLog` record.
async fn assert_compressed_trace(resp: &Resp, status: u16, raw_len: usize, prefix: &str) {
  assert_eq!(resp.status, status);
  assert_eq!(resp.header("content-encoding"), Some("zstd"));
  assert_eq!(resp.header("vary"), Some("Origin, accept-encoding"));
  assert_eq!(
    resp.header("access-control-allow-origin"),
    Some("https://app.example")
  );
  assert!(resp.body.len() < raw_len);
  wait_for_log().await;
  assert_eq!(LOG_CNT.with(Cell::get), 1);
  assert_eq!(LOG_LVL.with(Cell::get), Some(Level::Info));
  assert_eq!(LOG_BYTE.with(Cell::get), Some(resp.body.len() as u64));
  assert_eq!(LOG_OUTCOME.with(|cell| cell.borrow().clone()), None);
  let msg = LOG_MSG.with(|msg| msg.borrow().clone());
  assert!(msg.starts_with(prefix), "unexpected trace message: {msg}");
}

#[test]
fn trace_log_with_cors_real_ip_and_compression() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let payload = b"compressible-trace-payload-".repeat(32);
    let stream_payload = payload.clone();
    let deferred_payload = payload.clone();
    let app = move || {
      let stream_payload = stream_payload.clone();
      let deferred_payload = deferred_payload.clone();
      Router::new()
        .get("/stream", move || {
          let payload = stream_payload.clone();
          async move {
            let (tx, body) = StreamBody::channel(4);
            spawn_local(async move {
              let _ = tx.send(LocalBuf::from_vec(payload)).await;
            })
            .detach();
            Response::stream(body)
          }
        })
        .get("/deferred", move || {
          let payload = deferred_payload.clone();
          async move {
            let (tx, body) = StreamBody::channel(4);
            spawn_local(async move {
              tx.set_status(StatusCode::CREATED);
              let _ = tx.send(LocalBuf::from_vec(payload)).await;
            })
            .detach();
            Response::stream_deferred(body)
          }
        })
        .layer(Cors::new().with_origin(CorsOrigin::Echo))
        .layer(TraceLog::new())
        .layer(RealIp::new().trusted())
    };

    let header_li = [
      ("accept-encoding", "zstd"),
      ("origin", "https://app.example"),
      ("x-real-ip", "203.0.113.9"),
    ];

    // Streaming response with builtin compression enabled.
    init_test_logger(LevelFilter::Info);
    let resp = request_once(
      &driver,
      app(),
      &request("GET", "/stream", "x", &header_li, &[]),
    )
    .await;
    assert_compressed_trace(&resp, 200, payload.len(), "GET /stream 200 203.0.113.9 ").await;

    // Deferred-head response upgraded to compressed buffered body.
    init_test_logger(LevelFilter::Info);
    let resp = request_once(
      &driver,
      app(),
      &request("GET", "/deferred", "x", &header_li, &[]),
    )
    .await;
    assert_compressed_trace(&resp, 201, payload.len(), "GET /deferred 201 203.0.113.9 ").await;
  });
}

#[test]
fn trace_log_records_aborted_outcome() {
  init_test_logger(LevelFilter::Info);
  let app = Router::new()
    .get("/abort", || async {
      let (_tx, body) = StreamBody::channel(2);
      Response::stream(body)
    })
    .layer(TraceLog::new())
    .layer(DropRespLayer);

  let resp = run_once(app, &request("GET", "/abort", "x", &[], &[]));
  assert_eq!(resp.status, 200);
  assert_eq!(resp.body, b"aborted");
  assert_eq!(LOG_CNT.with(Cell::get), 1);
  assert_eq!(LOG_LVL.with(Cell::get), Some(Level::Warn));
  assert_eq!(LOG_BYTE.with(Cell::get), Some(0));
  assert_eq!(
    LOG_OUTCOME.with(|cell| cell.borrow().clone()),
    Some("aborted".to_owned())
  );
}

#[test]
fn trace_log_records_io_err_on_client_drop() {
  init_test_logger(LevelFilter::Info);
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let dropped = Rc::new(Cell::new(false));
    let dropped_in = Rc::clone(&dropped);
    let app = Router::new()
      .get("/io-err", move || {
        let dropped = Rc::clone(&dropped_in);
        async move {
          let (tx, body) = StreamBody::channel(2);
          spawn_local(async move {
            let _ = tx.send(LocalBuf::from_static(b"first")).await;
            while !dropped.get() {
              yield_now().await;
            }
            for _ in 0..4096 {
              if tx.send(LocalBuf::from_vec(vec![b'z'; 4096])).await.is_err() {
                break;
              }
            }
          })
          .detach();
          Response::stream(body)
        }
      })
      .layer(TraceLog::new());

    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(50)))
      .with_shutdown_flag(flag);
    let srv_task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client.send(&request("GET", "/io-err", "x", &[], &[])).await;
    let _ = client.recv_head().await;
    drop(client);
    dropped.set(true);

    wait_for_log().await;
    drop(srv_task);

    assert_eq!(LOG_CNT.with(Cell::get), 1);
    assert_eq!(LOG_LVL.with(Cell::get), Some(Level::Error));
    assert_eq!(
      LOG_OUTCOME.with(|cell| cell.borrow().clone()),
      Some("io_err".to_owned())
    );
  });
}

#[test]
fn trace_log_maps_4xx_and_5xx_status() {
  let app = || {
    Router::new()
      .get("/err", || async {
        Response::new(StatusCode::INTERNAL_SERVER_ERROR)
      })
      .layer(TraceLog::new())
  };

  init_test_logger(LevelFilter::Info);
  let resp = run_once(app(), &request("GET", "/missing", "x", &[], &[]));
  assert_eq!(resp.status, 404);
  assert_eq!(LOG_CNT.with(Cell::get), 1);
  assert_eq!(LOG_LVL.with(Cell::get), Some(Level::Warn));
  assert_eq!(LOG_OUTCOME.with(|cell| cell.borrow().clone()), None);
  let msg = LOG_MSG.with(|msg| msg.borrow().clone());
  assert!(msg.starts_with("GET /missing 404 127.0.0.1 "), "msg: {msg}");

  init_test_logger(LevelFilter::Info);
  let resp = run_once(app(), &request("GET", "/err", "x", &[], &[]));
  assert_eq!(resp.status, 500);
  assert_eq!(LOG_CNT.with(Cell::get), 1);
  assert_eq!(LOG_LVL.with(Cell::get), Some(Level::Error));
  assert_eq!(LOG_OUTCOME.with(|cell| cell.borrow().clone()), None);
  let msg = LOG_MSG.with(|msg| msg.borrow().clone());
  assert!(msg.starts_with("GET /err 500 127.0.0.1 "), "msg: {msg}");
  assert_eq!(DurFmt(Duration::from_micros(42)).to_string(), "42us");
  assert_eq!(DurFmt(Duration::from_millis(12)).to_string(), "12ms");
  let _header_li: HeaderLi = Default::default();
  let _ver = Version::Http11;
}
