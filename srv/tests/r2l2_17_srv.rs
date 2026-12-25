//! Public integration tests migrated from internal `srv` unit hooks (`R2L2_17`).

use core::time::Duration;
use std::rc::Rc;

use hio_exec::{Executor, spawn_local};
use hio_mock::MockDriver;
use hio_signal::ShutdownFlag;
use hio_srv::{Ctx, Response, Router, Server, SrvCfg};
use hio_test_http::{connect, listen};
use hio_trait::{DriverCfg, SignalKind};

#[test]
fn router_param_capture_and_miss() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/:a/:b/end", |ctx: Ctx<()>| async move {
      Response::ok(
        format!(
          "a={};b={}",
          ctx.param("a").unwrap_or(""),
          ctx.param("b").unwrap_or("")
        )
        .into_bytes(),
      )
    });
    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(100)))
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client
      .send(b"GET /x/y/nope HTTP/1.1\r\nHost: x\r\n\r\n")
      .await;
    assert_eq!(client.recv_response().await.status, 404);

    client
      .send(b"GET /x/y/end HTTP/1.1\r\nHost: x\r\n\r\n")
      .await;
    let hit = client.recv_response().await;
    assert_eq!(hit.status, 200);
    assert_eq!(hit.body, b"a=x;b=y");

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn known_field_header_all_and_target_authority() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/a", |ctx: Ctx<()>| async move {
      let origins: Vec<&str> = ctx.head().header_all("ORIGIN").collect();
      let cookies: Vec<&str> = ctx.head().header_all("cookie").collect();
      let absent = ctx.head().header_all("content-length").count();
      let auth = ctx.head().authority().unwrap_or("");
      Response::ok(
        format!(
          "auth={auth};origins={};cookies={};absent={absent}",
          origins.join(","),
          cookies.join(",")
        )
        .into_bytes(),
      )
    });
    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(100)))
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client
      .send(
        b"GET http://example.org:80/a?b HTTP/1.1\r\n\
          origin: a\r\nX-A: 1\r\nHost: proxy\r\nCookie: c\r\n\
          origin: b\r\nX-B: 2\r\ncookie: d\r\n\r\n",
      )
      .await;
    let resp = client.recv_response().await;
    assert_eq!(resp.status, 200);
    assert_eq!(
      resp.body,
      b"auth=example.org:80;origins=a,b;cookies=c,d;absent=0"
    );

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn response_head_drops_invalid_and_framing_fields() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/hdr", || async {
      Response::ok("hi")
        .header("bad name", "x")
        .header("content-length", "99")
        .header("connection", "close")
        .header("x-ok", "1")
    });
    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(100)))
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client.send(b"GET /hdr HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let resp = client.recv_response().await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"hi");
    assert_eq!(resp.header("bad name"), None);
    assert_eq!(resp.header("x-ok"), Some("1"));
    assert_eq!(resp.header("content-length"), Some("2"));
    assert_eq!(resp.header("connection"), Some("keep-alive"));

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}
