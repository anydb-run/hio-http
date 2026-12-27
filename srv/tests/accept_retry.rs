//! Transient and fatal accept failures of the server accept loop.

use core::time::Duration;
use std::rc::Rc;

use hio_exec::{Executor, spawn_local, yield_now};
use hio_mock::MockDriver;
use hio_signal::ShutdownFlag;
use hio_srv::{Response, Router, Server, SrvCfg};
use hio_test_http::{connect, listen};
use hio_trait::{DriverCfg, ErrorKind, SignalKind};

/// Nanoseconds the server is allowed to spend before the stop signal arrives.
const PRE_SIGNAL_NS: u64 = 2_000_000;
/// Backoff of a descriptor or buffer accept failure, mirrored from
/// `hio_net::retry_accept`; returning earlier proves the stop signal cut it.
const ACCEPT_BACKOFF_NS: u64 = 10_000_000;

#[test]
fn retries_a_transient_accept_error() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/a", || async { Response::ok("one") });
    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(50)))
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    // The listener stays valid: the loop reports the aborted connection and
    // keeps accepting.
    driver.inject_accept_err(ErrorKind::ConnectionAborted);
    let mut client = connect(&driver, addr).await;
    client.send(b"GET /a HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let resp = client.recv_response().await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"one");

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn stops_on_a_fatal_accept_error() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, _addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/a", || async { Response::ok("one") });
    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(50)))
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    driver.inject_accept_err(ErrorKind::PermissionDenied);
    let err = task
      .await
      .expect("server task")
      .expect_err("a fatal accept error ends the loop");
    assert_eq!(err.kind(), ErrorKind::PermissionDenied);
  });
}

#[test]
fn shutdown_wins_over_the_accept_backoff() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, _addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let app = Router::new().get("/a", || async { Response::ok("one") });
    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(50)))
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    // Let the server arm its signal watch and park in accept.
    yield_now().await;
    // An out-of-memory accept error backs off, and the stop signal arrives
    // while that backoff is pending: the loop must return at once, not after
    // the full backoff.
    driver.inject_accept_err(ErrorKind::OutOfMemory);
    let start_ns = driver.now_ns();
    // Let the backoff start before the stop signal arrives.
    while driver.now_ns() < start_ns + PRE_SIGNAL_NS {
      yield_now().await;
    }
    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("shutdown wins");
    assert!(
      driver.now_ns() - start_ns < ACCEPT_BACKOFF_NS,
      "the stop signal waited for the full backoff"
    );
  });
}

#[test]
fn ul1_33_shutdown_drains_a_preaccepted_request_until_sealed() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let mut client = connect(&driver, addr).await;
    let mut queued = Some(listener.accept().await.expect("accept before shutdown"));
    client
      .send(b"GET /pending HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
      .await;
    let flag = ShutdownFlag::new();
    flag.set();
    let app = Router::new().get("/pending", || async { Response::ok("queued") });
    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(50)))
      .with_shutdown_flag(flag);
    let mut calls = 0;
    srv
      .serve_with_accept(app, async |_, draining| {
        assert!(draining, "shutdown must not accept new connections");
        calls += 1;
        Ok(queued.take())
      })
      .await
      .expect("drain handed-off socket");
    assert_eq!(calls, 2, "take one socket and seal the source");
    let reply = client.recv_response().await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body, b"queued");
  });
}

#[test]
fn ul1_33_shutdown_returns_a_handoff_failure() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, _addr) = listen(&driver);
    let app = Router::new().get("/pending", || async { Response::ok("queued") });
    let flag = ShutdownFlag::new();
    flag.set();
    let err = Server::with_listener(listener)
      .with_shutdown_flag(flag)
      .serve_with_accept(app, async |_, draining| {
        assert!(draining);
        Err(ErrorKind::PermissionDenied.into())
      })
      .await
      .expect_err("failure to take a queued socket must reach the caller");
    assert_eq!(err.kind(), ErrorKind::PermissionDenied);
  });
}

#[test]
fn ul1_33_continuously_ready_handoffs_obey_the_original_drain_deadline() {
  const SOCKETS: usize = 8;
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  let ctx = exec.ctx();
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let mut clients = Vec::with_capacity(SOCKETS);
    let mut queued = Vec::with_capacity(SOCKETS);
    for _ in 0..SOCKETS {
      clients.push(connect(&driver, addr).await);
      queued.push(listener.accept().await.expect("preaccept"));
    }
    let flag = ShutdownFlag::new();
    flag.set();
    let app = Router::new().get("/pending", || async { Response::ok("queued") });
    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(2)))
      .with_shutdown_flag(flag);
    srv
      .serve_with_accept(app, async |_, draining| {
        assert!(draining);
        // Simulate time spent adopting a socket without ever yielding here.
        // The finite queue lets the test finish even if the deadline is ignored.
        driver.advance_clock(Duration::from_millis(1));
        let _ = ctx.advance_time(driver.now_ns());
        Ok(queued.pop())
      })
      .await
      .expect("bounded drain");
    assert_eq!(
      SOCKETS - queued.len(),
      2,
      "deadline must include the first batch"
    );
    drop(clients);
  });
}
