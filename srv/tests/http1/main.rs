//! End-to-end HTTP/1.1 behaviour over the deterministic mock transport.

pub(crate) use core::{
  cell::{Cell, RefCell},
  str::from_utf8,
  time::Duration,
};
pub(crate) use std::{rc::Rc, time::Instant};

pub(crate) use hio_buf::WriteRentExt;
pub(crate) use hio_exec::{Executor, spawn_local, timeout};
pub(crate) use hio_http_base::vocab::StatusCode;
pub(crate) use hio_mock::MockDriver;
pub(crate) use hio_net::NetCore;
pub(crate) use hio_signal::ShutdownFlag;
pub(crate) use hio_srv::{
  AttrValue, Ctx, Layer, MethodFilter, Response, Router, Server, Service, SrvCfg, StreamBody,
};
pub(crate) use hio_tcp::TcpStream;
pub(crate) use hio_test_http::{ClientConn, connect, listen};
pub(crate) use hio_trait::{DriverCfg, SignalKind};

#[test]
fn keep_alive_reuses_connection() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new()
      .get("/a", || async { Response::ok("one") })
      .get("/b", || async { Response::ok("two") });
    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(100)))
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client.send(b"GET /a HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let first = client.recv_response().await;
    assert_eq!(first.status, 200);
    assert_eq!(first.body, b"one");
    assert_eq!(first.header("connection"), Some("keep-alive"));

    client.send(b"GET /b HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let second = client.recv_response().await;
    assert_eq!(second.status, 200);
    assert_eq!(second.body, b"two");

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn zero_alt_svc_port_is_not_advertised() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/a", || async { Response::ok("one") });
    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(100)))
      .with_shutdown_flag(flag)
      .with_alt_svc(0);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client.send(b"GET /a HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let resp = client.recv_response().await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.header("alt-svc"), None);

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn chunked_request_and_streaming_response() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new()
      .post("/echo", |ctx: Ctx<()>| async move {
        Response::from_vec(StatusCode::OK, ctx.body().to_vec())
      })
      .get("/stream", || async move {
        let (tx, body) = StreamBody::channel(8);
        spawn_local(async move {
          for part in [b"a".as_slice(), b"bc", b"def"] {
            if tx.send(part.to_vec()).await.is_err() {
              return;
            }
          }
        })
        .detach();
        Response::stream(body)
      });
    let srv = Server::with_listener(listener).with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client
      .send(
        b"POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n\
          3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n",
      )
      .await;
    let echoed = client.recv_response().await;
    assert_eq!(echoed.status, 200);
    assert_eq!(echoed.body, b"abcde");

    client
      .send(b"GET /stream HTTP/1.1\r\nHost: x\r\n\r\n")
      .await;
    let streamed = client.recv_response().await;
    assert_eq!(streamed.status, 200);
    assert_eq!(streamed.header("transfer-encoding"), Some("chunked"));
    assert_eq!(streamed.body, b"abcdef");

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn deferred_head_waits_for_release() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/barrier", || async move {
      let (tx, body) = StreamBody::channel(8);
      spawn_local(async move {
        if tx.send(b"1".to_vec()).await.is_err() {
          return;
        }
        if tx.write_head().await.is_err() {
          return;
        }
        let _ = tx.send(b"2".to_vec()).await;
      })
      .detach();
      Response::stream_deferred(body)
    });
    let srv = Server::with_listener(listener).with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client
      .send(b"GET /barrier HTTP/1.1\r\nHost: x\r\n\r\n")
      .await;
    let resp = client.recv_response().await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"12");

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn client_disconnect_closes_chunk_tx() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let closed = Rc::new(Cell::new(false));
    let closed_for_app = Rc::clone(&closed);
    let app = Router::new().get("/drop", move || {
      let closed = Rc::clone(&closed_for_app);
      async move {
        let (tx, body) = StreamBody::channel(4);
        spawn_local(async move {
          for _ in 0..4096 {
            if tx.send(vec![b'z'; 4096]).await.is_err() {
              closed.set(true);
              return;
            }
          }
        })
        .detach();
        Response::stream(body)
      }
    });
    let srv = Server::with_listener(listener).with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client.send(b"GET /drop HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let _ = client.recv_head().await;
    drop(client);

    for _ in 0..20_000 {
      if closed.get() {
        break;
      }
      hio_exec::yield_now().await;
    }
    assert!(closed.get(), "producer saw the closed stream");

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn large_body_is_rejected() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().post("/big", |ctx: Ctx<()>| async move {
      Response::from_vec(StatusCode::OK, ctx.body().to_vec())
    });
    let cfg = SrvCfg::new().with_max_body_len(4);
    let srv = Server::with_listener(listener)
      .cfg(cfg)
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client
      .send(b"POST /big HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\n\r\nabcde")
      .await;
    let resp = client.recv_response().await;
    assert_eq!(resp.status, 413);

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn smuggling_shape_is_rejected() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/ok", || async { Response::ok("ok") });
    let cfg = SrvCfg::new().with_max_head_len(256).with_max_header_cnt(4);
    let srv = Server::with_listener(listener)
      .cfg(cfg)
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let bad_li: [&[u8]; 10] = [
      b"POST /ok HTTP/1.1\r\nHost: x\r\nContent-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
      b"POST /ok HTTP/1.1\r\nHost: x\r\nContent-Length: 3\r\nContent-Length: 4\r\n\r\nabcd",
      b"GET /ok HTTP/1.1\r\nHost: x\r\n folded\r\n\r\n",
      b"GET /ok HTTP/1.1\nHost: x\r\n\r\n",
      b"GET /ok HTTP/1.1\r\nHost: x\r\nBad Name: x\r\n\r\n",
      b"GET /ok HTTP/1.1\r\nHost: x\r\nA: 1\r\nB: 2\r\nC: 3\r\nD: 4\r\nE: 5\r\n\r\n",
      b"GET /ok HTTP/1.1\r\nHost: x\r\nHost: y\r\n\r\n",
      b"GET /ok HTTP/1.1\r\nHost: \r\n\r\n",
      b"POST /ok HTTP/1.0\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
      b"GET /ok HTTP/1.1\r\nHost: x\r\nX-Pad: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\r\n\r\n",
    ];
    for bad in bad_li {
      let mut client = connect(&driver, addr).await;
      client.send(bad).await;
      let resp = client.recv_response().await;
      assert!(
        matches!(resp.status, 400 | 431),
        "unexpected status {} for {:?}",
        resp.status,
        from_utf8(bad)
      );
    }

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

/// A malformed start line past the head limit is reported as too large.
///
/// The size check runs before the start-line grammar, so the two directions
/// agree on this boundary instead of one parsing an over-limit line.
#[test]
fn oversize_start_line_is_never_parsed() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/ok", || async { Response::ok("ok") });
    let cfg = SrvCfg::new().with_max_head_len(64);
    let srv = Server::with_listener(listener)
      .cfg(cfg)
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut bad = Vec::from(&b"BAD"[..]);
    bad.resize(200, b'x');
    bad.extend_from_slice(b"\r\n\r\n");
    let mut client = connect(&driver, addr).await;
    client.send(&bad).await;
    let resp = client.recv_response().await;
    assert_eq!(resp.status, 431);

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

/// Layer that records entry and exit order.
pub(crate) struct TraceLayer {
  /// Shared event log.
  log: Rc<RefCell<Vec<&'static str>>>,
  /// Event pushed before the inner service.
  enter: &'static str,
  /// Event pushed after the inner service.
  leave: &'static str,
}

impl<C> Layer<C> for TraceLayer {
  type Service = TraceService<C>;

  fn wrap(&self, inner: C) -> Self::Service {
    TraceService {
      inner,
      log: Rc::clone(&self.log),
      enter: self.enter,
      leave: self.leave,
    }
  }
}

/// Service produced by [`TraceLayer`].
pub(crate) struct TraceService<C> {
  /// Inner service.
  inner: C,
  /// Shared event log.
  log: Rc<RefCell<Vec<&'static str>>>,
  /// Entry event.
  enter: &'static str,
  /// Exit event.
  leave: &'static str,
}

impl<S, C: Service<S>> Service<S> for TraceService<C> {
  async fn call(&self, ctx: Ctx<S>) -> Response {
    self.log.borrow_mut().push(self.enter);
    let mut ctx = ctx;
    ctx.set_attr("trace", AttrValue::Text(self.enter.to_owned()));
    ctx.set_shared(Some(Rc::new(self.enter)));
    let resp = self.inner.call(ctx).await;
    self.log.borrow_mut().push(self.leave);
    resp
  }
}

#[test]
fn routing_layer_and_param() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let log = Rc::new(RefCell::new(Vec::new()));
    let handler_log = Rc::clone(&log);
    let app = Router::new()
      .get("/x", move || {
        let log = Rc::clone(&handler_log);
        async move {
          log.borrow_mut().push("handler");
          Response::ok("x")
        }
      })
      .get("/u/:id", |ctx: Ctx<()>| async move {
        Response::text(StatusCode::OK, ctx.param("id").unwrap_or("missing"))
      })
      .get("/attr", |ctx: Ctx<()>| async move {
        assert_eq!(ctx.head().authority(), Some("x"));
        let mut copy = ctx.without_state();
        copy.set_shared::<&str>(None);
        assert_eq!(copy.shared::<&str>(), None);
        assert_eq!(copy.attr_li().count(), 1);
        let ctx = ctx.into_without_state();
        assert_eq!(ctx.shared::<&str>(), Some(&"inner-in"));
        assert_eq!(ctx.shared::<String>(), None);
        assert_eq!(ctx.attr_li().count(), 1);
        let val = match ctx.attr("trace") {
          Some(AttrValue::Text(text)) => text.clone(),
          _ => String::new(),
        };
        Response::text(StatusCode::OK, val)
      })
      .get("/headers", || async {
        Response::new(StatusCode::OK)
          .header("x-a", "one")
          .header("x-a", "two")
          .set_cookie("a=1")
          .set_cookie("b=2")
          .body("ok")
      })
      .nest(
        "/api",
        Router::new().get("/q", || async { Response::ok("nested") }),
      )
      .merge(Router::new().get("/m", || async { Response::ok("merged") }))
      .layer(TraceLayer {
        log: Rc::clone(&log),
        enter: "inner-in",
        leave: "inner-out",
      })
      .layer(TraceLayer {
        log: Rc::clone(&log),
        enter: "outer-in",
        leave: "outer-out",
      });
    let srv = Server::with_listener(listener).with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client.send(b"GET /x HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let resp = client.recv_response().await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"x");
    assert_eq!(
      *log.borrow(),
      vec!["outer-in", "inner-in", "handler", "inner-out", "outer-out"]
    );

    client.send(b"GET /attr HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert_eq!(client.recv_response().await.body, b"inner-in");

    client.send(b"GET /u/42 HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert_eq!(client.recv_response().await.body, b"42");

    client.send(b"GET /api/q HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert_eq!(client.recv_response().await.body, b"nested");

    client.send(b"GET /m HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert_eq!(client.recv_response().await.body, b"merged");

    client
      .send(b"GET /missing HTTP/1.1\r\nHost: x\r\n\r\n")
      .await;
    assert_eq!(client.recv_response().await.status, 404);

    client
      .send(b"POST /x HTTP/1.1\r\nHost: x\r\nContent-Length: 0\r\n\r\n")
      .await;
    assert_eq!(client.recv_response().await.status, 404);

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn shutdown_drains_in_flight_request() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let entered = Rc::new(Cell::new(false));
    let entered_for_app = Rc::clone(&entered);
    let app = Router::new().get("/slow", move || {
      let entered = Rc::clone(&entered_for_app);
      async move {
        entered.set(true);
        hio_exec::sleep(Duration::from_millis(30)).await;
        Response::ok("done")
      }
    });
    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(500)))
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client.send(b"GET /slow HTTP/1.1\r\nHost: x\r\n\r\n").await;
    while !entered.get() {
      hio_exec::yield_now().await;
    }
    driver.inject_signal(SignalKind::Terminate);
    let resp = client.recv_response().await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"done");
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn method_filter_any_routes_unknown_method() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().route("/any", MethodFilter::Any, |ctx: Ctx<()>| async move {
      Response::text(StatusCode::OK, ctx.method_str())
    });
    let srv = Server::with_listener(listener).with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client.send(b"BREW /any HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let resp = client.recv_response().await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"BREW");

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn empty_chunk_does_not_end_stream() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/empty", || async {
      let (tx, body) = StreamBody::channel(8);
      spawn_local(async move {
        let _ = tx.send(Vec::<u8>::new()).await;
        let _ = tx.send(b"a".to_vec()).await;
        let _ = tx.send(Vec::<u8>::new()).await;
        let _ = tx.send(b"bc".to_vec()).await;
      })
      .detach();
      Response::stream(body)
    });
    let srv = Server::with_listener(listener).with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client.send(b"GET /empty HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let resp = client.recv_response().await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"abc");

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn deferred_head_released_first() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/first", || async {
      let (tx, body) = StreamBody::channel(4);
      spawn_local(async move {
        if tx.write_head().await.is_ok() {
          let _ = tx.send(b"x".to_vec()).await;
        }
      })
      .detach();
      Response::stream_deferred(body)
    });
    let srv = Server::with_listener(listener).with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client.send(b"GET /first HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert_eq!(client.recv_response().await.body, b"x");

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn deferred_head_applies_late_status_and_cookie() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/late", || async {
      let (tx, body) = StreamBody::channel(4);
      spawn_local(async move {
        hio_exec::sleep(Duration::from_millis(10)).await;
        tx.set_status(StatusCode::CREATED);
        tx.set_cookie("sid=1");
        tx.header("x-late", "yes");
        if tx.write_head().await.is_ok() {
          let _ = tx.send(b"ok".to_vec()).await;
        }
      })
      .detach();
      Response::stream_deferred(body)
    });
    let srv = Server::with_listener(listener).with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client.send(b"GET /late HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let resp = client.recv_response().await;
    assert_eq!(resp.status, 201);
    assert_eq!(resp.header("set-cookie"), Some("sid=1"));
    assert_eq!(resp.header("x-late"), Some("yes"));
    assert_eq!(resp.body, b"ok");

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

mod part2;
