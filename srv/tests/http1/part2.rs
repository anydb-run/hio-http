use super::*;

#[test]
fn deferred_head_drop_without_release_sends_buffered() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/drop", || async {
      let (tx, body) = StreamBody::channel(4);
      spawn_local(async move {
        let _ = tx.send(b"a".to_vec()).await;
        drop(tx);
      })
      .detach();
      Response::stream_deferred(body)
    });
    let srv = Server::with_listener(listener).with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client.send(b"GET /drop HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert_eq!(client.recv_response().await.body, b"a");

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn deferred_head_late_cookie_after_bulk_send() {
  const CHUNK_LEN: usize = 64 * 1024;
  const CHUNK_CNT: usize = 32;
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/cap", || async {
      let (tx, body) = StreamBody::channel(8);
      let producer = tx.clone();
      spawn_local(async move {
        for _ in 0..CHUNK_CNT {
          if producer.send(vec![b'x'; CHUNK_LEN]).await.is_err() {
            return;
          }
        }
      })
      .detach();
      spawn_local(async move {
        hio_exec::sleep(Duration::from_millis(40)).await;
        tx.set_cookie("late=1");
        let _ = tx.write_head().await;
      })
      .detach();
      Response::stream_deferred(body)
    });
    let srv = Server::with_listener(listener).with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client.send(b"GET /cap HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let resp = client.recv_response().await;
    assert_eq!(resp.header("set-cookie"), Some("late=1"));
    assert_eq!(resp.body.len(), CHUNK_LEN * CHUNK_CNT);
    assert!(resp.body.iter().all(|&byte| byte == b'x'));

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn deferred_head_streams_past_one_mib_before_release() {
  const CHUNK_LEN: usize = 64 * 1024;
  const CHUNK_CNT: usize = 32;
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/bulk", || async {
      let (tx, body) = StreamBody::channel(8);
      spawn_local(async move {
        for _ in 0..CHUNK_CNT {
          if tx.send(vec![b'x'; CHUNK_LEN]).await.is_err() {
            return;
          }
        }
        if tx.write_head().await.is_err() {
          return;
        }
        let _ = tx.send(b"end".to_vec()).await;
      })
      .detach();
      Response::stream_deferred(body)
    });
    let srv = Server::with_listener(listener).with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client.send(b"GET /bulk HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let resp = timeout(Duration::from_secs(2), client.recv_response())
      .await
      .expect("head release must not deadlock behind a full channel");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body.len(), CHUNK_LEN * CHUNK_CNT + 3);

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn chunked_boundary_errors() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().post("/echo", |ctx: Ctx<()>| async move {
      Response::from_vec(StatusCode::OK, ctx.body().to_vec())
    });
    let cfg = SrvCfg::new().with_max_body_len(4);
    let srv = Server::with_listener(listener)
      .cfg(cfg)
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let bad_li: [(&[u8], u16); 6] = [
      (
        b"POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\nFFFFFFFFFFFFFFFFF\r\n",
        400,
      ),
      (
        b"POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n3;\x01\r\nabc\r\n0\r\n\r\n",
        400,
      ),
      (
        b"POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabcX\r\n0\r\n\r\n",
        400,
      ),
      (
        b"POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\nContent-Length: 1\r\n\r\n",
        400,
      ),
      (
        b"POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\nTransfer-Encoding: chunked\r\n\r\n",
        400,
      ),
      (
        b"POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nabcde\r\n0\r\n\r\n",
        413,
      ),
    ];
    for (raw, want) in bad_li {
      let mut client = connect(&driver, addr).await;
      client.send(raw).await;
      assert_eq!(
        client.recv_response().await.status,
        want,
        "request {:?}",
        from_utf8(raw)
      );
    }

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn expect_continue_and_failures() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().post("/echo", |ctx: Ctx<()>| async move {
      Response::from_vec(StatusCode::OK, ctx.body().to_vec())
    });
    let cfg = SrvCfg::new().with_max_body_len(2);
    let srv = Server::with_listener(listener)
      .cfg(cfg)
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client
      .send(b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 2\r\nExpect: 100-continue\r\n\r\n")
      .await;
    assert_eq!(client.recv_response().await.status, 100);
    client.send(b"ab").await;
    let done = client.recv_response().await;
    assert_eq!(done.status, 200);
    assert_eq!(done.body, b"ab");

    let mut bad = connect(&driver, addr).await;
    bad.send(b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 2\r\nExpect: 200-ok\r\n\r\n")
      .await;
    assert_eq!(bad.recv_response().await.status, 417);

    let mut multi = connect(&driver, addr).await;
    multi
      .send(b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 2\r\nExpect: 100-continue\r\nExpect: other\r\n\r\n")
      .await;
    assert_eq!(multi.recv_response().await.status, 417);

    let mut large = connect(&driver, addr).await;
    large
      .send(b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 3\r\nExpect: 100-continue\r\n\r\n")
      .await;
    assert_eq!(large.recv_response().await.status, 413);

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn nest_falls_back_to_sibling() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new()
      .get("/api/other", || async { Response::ok("outer") })
      .nest(
        "/api",
        Router::new().get("/q", || async { Response::ok("inner") }),
      );
    let srv = Server::with_listener(listener).with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client
      .send(b"GET /api/other HTTP/1.1\r\nHost: x\r\n\r\n")
      .await;
    assert_eq!(client.recv_response().await.body, b"outer");
    client.send(b"GET /api/q HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert_eq!(client.recv_response().await.body, b"inner");

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn informational_status_becomes_internal_error() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new()
      .get("/early", || async {
        Response::new(StatusCode::from_u16(103))
      })
      .get("/ok", || async { Response::ok("ok") });
    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(100)))
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client.send(b"GET /early HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let early = client.recv_response().await;
    assert_eq!(early.status, 500, "1xx must not reach the wire as final");
    assert_eq!(early.header("connection"), Some("keep-alive"));

    // The connection stays aligned: the next request still gets its response.
    client.send(b"GET /ok HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let ok = client.recv_response().await;
    assert_eq!(ok.status, 200);
    assert_eq!(ok.body, b"ok");

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

/// The request target is validated per form before any route or handler runs.
#[test]
fn request_target_form_is_validated() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let hits = Rc::new(Cell::new(0usize));
    let query = Rc::new(RefCell::new(String::new()));
    let counter = Rc::clone(&hits);
    let seen_query = Rc::clone(&query);
    let app = Router::new()
      .route("/a", MethodFilter::Any, move |ctx: Ctx<()>| {
        let counter = Rc::clone(&counter);
        let seen_query = Rc::clone(&seen_query);
        async move {
          counter.set(counter.get() + 1);
          *seen_query.borrow_mut() = ctx.query().to_owned();
          Response::ok("ok")
        }
      })
      .route("/%C3%A9", MethodFilter::Any, || async {
        Response::ok("ok")
      });
    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(100)))
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let bad_li: [&[u8]; 12] = [
      b"GET foo HTTP/1.1\r\nHost: x\r\n\r\n",
      b"GET /caf\xc3\xa9 HTTP/1.1\r\nHost: x\r\n\r\n",
      b"POST * HTTP/1.1\r\nHost: x\r\n\r\n",
      b"CONNECT * HTTP/1.1\r\nHost: x\r\n\r\n",
      b"CONNECT /a HTTP/1.1\r\nHost: x\r\n\r\n",
      b"GET http://caf\xc3\xa9/a HTTP/1.1\r\nHost: x\r\n\r\n",
      b"GET http://x/a?\x80 HTTP/1.1\r\nHost: x\r\n\r\n",
      b"GET http://x/a?b\xff HTTP/1.1\r\nHost: x\r\n\r\n",
      b"GET /a?b\x00 HTTP/1.1\r\nHost: x\r\n\r\n",
      b"GET /a?b\x7f HTTP/1.1\r\nHost: x\r\n\r\n",
      b"GET http://x/a?\x1f HTTP/1.1\r\nHost: x\r\n\r\n",
      b"GET http://x/a?b\x7f HTTP/1.1\r\nHost: x\r\n\r\n",
    ];
    for bad in bad_li {
      let mut client = connect(&driver, addr).await;
      client.send(bad).await;
      let resp = client.recv_response().await;
      assert_eq!(
        resp.status,
        400,
        "unexpected status {} for {:?}",
        resp.status,
        from_utf8(bad)
      );
    }
    assert_eq!(hits.get(), 0, "handler ran for an invalid target");

    let ok_li: [&[u8]; 4] = [
      b"GET /a HTTP/1.1\r\nHost: x\r\n\r\n",
      b"GET /a?b=c HTTP/1.1\r\nHost: x\r\n\r\n",
      b"GET http://x/a HTTP/1.1\r\nHost: x\r\n\r\n",
      b"GET http://x/a?b=c HTTP/1.1\r\nHost: x\r\n\r\n",
    ];
    for ok in ok_li {
      let mut client = connect(&driver, addr).await;
      client.send(ok).await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200, "unexpected status {}", resp.status);
    }
    assert_eq!(&*query.borrow(), "b=c");

    let mut client = connect(&driver, addr).await;
    client
      .send(b"GET /%C3%A9 HTTP/1.1\r\nHost: x\r\n\r\n")
      .await;
    assert_eq!(client.recv_response().await.status, 200);

    let mut client = connect(&driver, addr).await;
    client.send(b"OPTIONS * HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert_ne!(client.recv_response().await.status, 400);

    let mut client = connect(&driver, addr).await;
    client
      .send(b"CONNECT x:443 HTTP/1.1\r\nHost: x\r\n\r\n")
      .await;
    assert_ne!(client.recv_response().await.status, 400);

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

/// A head dripped past the total budget is answered with 408 and closed.
///
/// The drip runs on the host clock so every gap stays under `read_timeout`
/// while the whole head outlasts the `head_timeout` budget. Without a total
/// budget the server keeps the connection open until the drip finishes.
#[test]
fn head_timeout_bounds_a_dripped_head() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::new(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/ok", || async { Response::ok("ok") });
    let cfg = SrvCfg::new()
      .with_head_timeout(Duration::from_millis(100))
      .with_read_timeout(Some(Duration::from_millis(2000)));
    let srv = Server::with_listener(listener)
      .cfg(cfg)
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    // A raw stream bypasses `ClientConn::send`, which panics on the write that
    // fails once the server closes mid-drip.
    let mut stream = TcpStream::connect(NetCore::new(Rc::clone(&driver)), addr)
      .await
      .expect("client connect");
    let start = Instant::now();
    let mut closed = false;
    for byte in b"GET /ok HTTP/1.1\r\nHost: x\r\nA: b\r\nA: c\r\n" {
      let (res, _) = stream.write_all(vec![*byte]).await;
      if res.is_err() {
        closed = true;
        break;
      }
      hio_exec::sleep(Duration::from_millis(20)).await;
    }
    let mut client = ClientConn::new(stream);
    let resp = client.recv_response().await;
    assert_eq!(resp.status, 408);
    assert!(
      closed,
      "the server must close while the head is still dripping"
    );
    assert!(
      start.elapsed() < Duration::from_millis(500),
      "the head budget must bound the whole drip"
    );

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

/// The head budget never bounds a slow body or an idle keep-alive wait.
#[test]
fn head_timeout_does_not_bound_body_or_idle_wait() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().post("/echo", |ctx: Ctx<()>| async move {
      Response::from_vec(StatusCode::OK, ctx.body().to_vec())
    });
    let cfg = SrvCfg::new()
      .with_head_timeout(Duration::from_millis(60))
      .with_read_timeout(Some(Duration::from_millis(200)));
    let srv = Server::with_listener(listener)
      .cfg(cfg)
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client
      .send(b"POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n")
      .await;
    // 13 body bytes at 20 ms each spend 260 ms, far past the 60 ms head budget.
    for byte in b"3\r\nabc\r\n0\r\n\r\n" {
      client.send(&[*byte]).await;
      hio_exec::sleep(Duration::from_millis(20)).await;
    }
    let echo = client.recv_response().await;
    assert_eq!(echo.status, 200);
    assert_eq!(echo.body, b"abc");

    // An idle keep-alive wait longer than the head budget keeps the connection.
    hio_exec::sleep(Duration::from_millis(100)).await;
    client
      .send(b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 0\r\n\r\n")
      .await;
    assert_eq!(client.recv_response().await.status, 200);

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

/// A `Duration::MAX` head budget saturates and never overflows the deadline.
#[test]
fn max_head_timeout_serves_a_dripped_head() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/ok", || async { Response::ok("ok") });
    let cfg = SrvCfg::new().with_head_timeout(Duration::MAX);
    let srv = Server::with_listener(listener)
      .cfg(cfg)
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    // Two writes make the first byte arrive with the head still incomplete, so
    // the budget arms before the head completes.
    client.send(b"GET /ok HTTP/1.1\r\nHost: x\r\n").await;
    hio_exec::sleep(Duration::from_millis(10)).await;
    client.send(b"X-Test: v\r\n\r\n").await;
    let resp = timeout(Duration::from_secs(5), client.recv_response())
      .await
      .expect("response before the outer bound");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"ok");

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

/// The head budget runs on the executor clock, not on the host clock.
#[test]
fn head_timeout_is_driven_by_the_executor_clock() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/ok", || async { Response::ok("ok") });
    let cfg = SrvCfg::new()
      .with_head_timeout(Duration::from_millis(100))
      .with_read_timeout(Some(Duration::from_millis(2000)));
    let srv = Server::with_listener(listener)
      .cfg(cfg)
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    // The virtual clock advances with every sleep, so the drip outlasts the
    // budget without spending host time.
    let mut stream = TcpStream::connect(NetCore::new(Rc::clone(&driver)), addr)
      .await
      .expect("client connect");
    let mut closed = false;
    for byte in b"GET /ok HTTP/1.1\r\nHost: x\r\nA: b\r\nA: c\r\n" {
      let (res, _) = stream.write_all(vec![*byte]).await;
      if res.is_err() {
        closed = true;
        break;
      }
      hio_exec::sleep(Duration::from_millis(20)).await;
    }
    let mut client = ClientConn::new(stream);
    let resp = client.recv_response().await;
    assert_eq!(resp.status, 408);
    assert!(
      closed,
      "the server must close a head past its virtual budget"
    );

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn body_timeout_survives_progress_and_frees_server_capacity() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let app = Router::new().get("/", || async { Response::ok("ready") });
    let cfg = SrvCfg::new()
      .with_max_request(1)
      .with_body_timeout(Duration::from_millis(100))
      .with_read_timeout(Some(Duration::from_millis(90)));
    let _task = spawn_local(Server::with_listener(listener).cfg(cfg).serve(app));
    let mut slow = connect(&driver, addr).await;
    slow
      .send(b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\n\r\na")
      .await;
    hio_exec::sleep(Duration::from_millis(40)).await;
    let mut other = connect(&driver, addr).await;
    let get = b"GET / HTTP/1.1\r\nHost: x\r\n\r\n";
    other.send(get).await;
    assert_eq!(other.recv_response().await.status, 503);
    slow.send(b"b").await;
    hio_exec::sleep(Duration::from_millis(40)).await;
    slow.send(b"c").await;
    let resp = timeout(Duration::from_millis(50), slow.recv_response())
      .await
      .expect("total deadline");
    assert_eq!(resp.status, 408);
    let mut next = connect(&driver, addr).await;
    next.send(get).await;
    assert_eq!(next.recv_response().await.status, 200);
  });
}

#[test]
fn idle_server_arms_no_shutdown_poll_timer_and_wakes_immediately_on_cross_thread_set() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  let (listener, _addr) = listen(&driver);
  let flag = ShutdownFlag::new();
  let app = Router::new().get("/", || async { Response::ok("ok") });
  let srv = Server::with_listener(listener)
    .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(20)))
    .with_shutdown_flag(flag.clone());
  let task = exec.spawn(async move { srv.serve(app).await });
  let step = exec.poll_step(64).expect("poll_step");
  assert_eq!(step.next_user_deadline_ns, None);

  let setter = exec.spawn_blocking(move || {
    flag.set();
  });
  exec.block_on(task).expect("server task").expect("serve");
  exec.block_on(setter).expect("setter task");
}
