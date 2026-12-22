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
