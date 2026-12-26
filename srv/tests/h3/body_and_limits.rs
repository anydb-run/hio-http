//! Request rejection and stream resources: malformed heads, the body ceiling,
//! informational statuses and stream-limit release.

use std::{cell::Cell, future::pending, rc::Rc, time::Duration};

use hio_exec::timeout;
use hio_h3::{HEADERS, code};
use hio_http_base::vocab::StatusCode;
use hio_quic::Error as QuicError;
use hio_srv::{Response, Router, SrvCfg};

use super::common::{
  Runtime, connect_h3, expect_close_code, field_section, h3_head, put_frame, start_app, start_echo,
  wait_until,
};

#[test]
fn h3_max_body_len_is_enforced() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let (addr, flag, server_task) = start_echo(SrvCfg::new().with_max_body_len(4)).await;
    let (h3, client_flag) = connect_h3(addr).await;
    let result = timeout(
      Duration::from_secs(5),
      h3.request(h3_head("POST", "/echo"), &[7; 16]),
    )
    .await
    .expect("body-limit timeout");
    assert!(result.is_err(), "an oversized body must fail the request");
    // The body ceiling fails the whole connection, so the client must observe
    // the HTTP/3 excessive-load code instead of an ordinary disconnect.
    expect_close_code(
      h3.conn(),
      "an oversized request body",
      code::H3_EXCESSIVE_LOAD,
    )
    .await;

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn h3_malformed_authority_resets_the_stream() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let called = Rc::new(Cell::new(false));
    let app = Router::new().get("/echo", {
      let called = Rc::clone(&called);
      move || {
        let called = Rc::clone(&called);
        async move {
          called.set(true);
          Response::ok("hello")
        }
      }
    });
    let (addr, flag, server_task) = start_app(app, SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr).await;

    let stream = h3.conn().open_bidi().await.expect("open bidi");
    let (send, recv) = stream.split();
    let mut out = Vec::new();
    put_frame(
      &mut out,
      HEADERS,
      &field_section(&[
        (b":method", b"GET"),
        (b":scheme", b"https"),
        (b":path", b"/echo"),
        (b":authority", b"a/b"),
      ]),
    );
    send.send(&out).await.expect("request frames");
    send.finish().expect("finish");

    let mut buf = [0_u8; 64];
    let reset = timeout(Duration::from_secs(5), recv.recv(&mut buf))
      .await
      .expect("reset timeout")
      .expect_err("a malformed :authority must be reset");
    assert!(
      matches!(reset, QuicError::StreamReset(reset_code) if reset_code == code::H3_MESSAGE_ERROR),
      "unexpected reset {reset:?}"
    );
    assert!(!called.get(), "the router must never see the request");

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn informational_status_becomes_internal_error() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let app = Router::new()
      .get("/early", || async {
        Response::new(StatusCode::from_u16(103))
      })
      .get("/ok", || async { Response::ok("ok") });
    let (addr, flag, server_task) = start_app(app, SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr).await;

    let early = h3
      .request(h3_head("GET", "/early"), b"")
      .await
      .expect("early response");
    assert_eq!(early.status, 500, "1xx must not reach the wire as final");
    assert!(early.body.is_empty());

    let ok = h3
      .request(h3_head("GET", "/ok"), b"")
      .await
      .expect("ok response");
    assert_eq!(ok.status, 200);
    assert_eq!(ok.body, b"ok");

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn stop_sending_drops_the_route_future_and_releases_its_permit() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let started = Rc::new(Cell::new(false));
    let app = Router::new()
      .get("/hold", {
        let started = Rc::clone(&started);
        move || {
          let running = Rc::clone(&started);
          async move {
            running.set(true);
            pending::<Response>().await
          }
        }
      })
      .get("/", || async { Response::ok("ok") });
    let cfg = SrvCfg::new()
      .with_max_stream_limit(1)
      .with_drain_timeout(Duration::from_millis(100));
    let (addr, flag, task) = start_app(app, cfg).await;
    let (h3, client_flag) = connect_h3(addr).await;
    let stream = h3
      .open_request(h3_head("GET", "/hold"), b"")
      .await
      .expect("stream");
    wait_until(|| started.get()).await;
    assert!(started.get());
    assert!(h3.request(h3_head("GET", "/"), b"").await.is_err());
    stream.cancel(code::H3_REQUEST_CANCELLED).expect("stop");
    wait_until(|| Rc::strong_count(&started) == 2).await;
    assert_eq!(Rc::strong_count(&started), 2);
    assert!(h3.request(h3_head("GET", "/"), b"").await.is_ok());
    client_flag.set();
    flag.set();
    task.await.expect("server");
  });
}
