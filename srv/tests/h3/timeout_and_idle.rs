//! Timing behaviour of one connection: the per-read and total head budgets, the
//! body deadline, connection idle detection and the drain window.

use std::{
  rc::Rc,
  time::{Duration, Instant},
};

use hio_exec::{sleep, spawn_local, timeout};
use hio_h3::{DATA, HEADERS, code};
use hio_http_base::vocab::StatusCode;
use hio_quic::{ClientCfg, Endpoint, EndpointCfg, Error as QuicError};
use hio_signal::ShutdownFlag;
use hio_srv::{Response, Router, SrvCfg};
use hio_udp::UdpSock;

use super::common::{
  Runtime, SERVER_NAME, connect_h3, current_net_core, expect_close_code, field_section, h3_head,
  put_frame, put_qpack_int, read_varint, start_app, start_echo, tls_pair, wait_close,
};

#[test]
fn h3_read_timeout_leaves_an_idle_connection_open() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let (addr, flag, server_task) =
      start_echo(SrvCfg::new().with_read_timeout(Some(Duration::from_millis(300)))).await;
    let (h3, client_flag) = connect_h3(addr).await;
    // The handshake and both SETTINGS are done; no request stream is opened.
    // `read_timeout` must not turn into a connection idle timeout, so three
    // read windows pass without a close.
    sleep(Duration::from_millis(900)).await;
    assert!(
      h3.conn().close_reason().is_none(),
      "an established idle connection must outlive the read timeout"
    );

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn h3_read_timeout_closes_a_stalled_request_head() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let (addr, flag, server_task) =
      start_echo(SrvCfg::new().with_read_timeout(Some(Duration::from_millis(50)))).await;
    let (h3, client_flag) = connect_h3(addr).await;
    let stream = h3.conn().open_bidi().await.expect("open bidi");
    // One byte of the frame type opens the stream and then stalls.
    stream.send(&[1]).await.expect("partial frame");
    // The stalled read fails the connection with the HTTP/3 internal code the
    // timeout reports, not an ordinary QUIC idle shutdown.
    expect_close_code(h3.conn(), "a stalled request head", code::H3_INTERNAL_ERROR).await;

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn h3_settings_timeout_closes_a_silent_peer() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let (addr, flag, server_task) =
      start_echo(SrvCfg::new().with_read_timeout(Some(Duration::from_millis(50)))).await;
    // A raw QUIC client opens a request stream but never the HTTP/3 control
    // stream, so the server can only leave `wait_peer_ready` by timing out.
    let (client_tls, _) = tls_pair();
    let client = Rc::new(
      Endpoint::client(
        UdpSock::bind(current_net_core(), "127.0.0.1:0").expect("client socket"),
        ClientCfg {
          cfg: EndpointCfg::default(),
          tls: client_tls,
        },
      )
      .expect("client endpoint"),
    );
    let client_flag = ShutdownFlag::new();
    spawn_local({
      let client = Rc::clone(&client);
      let flag = client_flag.clone();
      async move {
        let _ = client.run(&flag).await;
      }
    })
    .detach();
    let conn = timeout(Duration::from_secs(10), client.connect(addr, SERVER_NAME))
      .await
      .expect("handshake timeout")
      .expect("handshake");

    let stream = conn.open_bidi().await.expect("open bidi");
    let (send, _recv) = stream.split();
    let mut out = Vec::new();
    put_frame(
      &mut out,
      HEADERS,
      &field_section(&[
        (b":method", b"GET"),
        (b":scheme", b"https"),
        (b":path", b"/echo"),
        (b":authority", SERVER_NAME.as_bytes()),
      ]),
    );
    send.send(&out).await.expect("request frames");
    send.finish().expect("finish");

    let _ = wait_close(&conn, "a peer that never sends SETTINGS").await;

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn head_timeout_bounds_a_dripped_request_head() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let (addr, flag, server_task) = start_echo(
      SrvCfg::new()
        .with_head_timeout(Duration::from_millis(100))
        .with_read_timeout(Some(Duration::from_secs(2))),
    )
    .await;
    let (h3, client_flag) = connect_h3(addr).await;
    let stream = h3.conn().open_bidi().await.expect("open bidi");
    let (send, _recv) = stream.split();
    let mut request = Vec::new();
    put_frame(
      &mut request,
      HEADERS,
      &field_section(&[
        (b":method", b"GET"),
        (b":scheme", b"https"),
        (b":path", b"/echo"),
        (b":authority", SERVER_NAME.as_bytes()),
      ]),
    );
    // Every byte arrives well inside the two-second per-read timeout, so only
    // the 100 ms total budget can stop the peer from stretching the head.
    let start = Instant::now();
    for byte in &request {
      if send.send(&[*byte]).await.is_err() || h3.conn().close_reason().is_some() {
        break;
      }
      sleep(Duration::from_millis(30)).await;
    }
    let _ = wait_close(h3.conn(), "a dripped request head").await;
    assert!(
      start.elapsed() < Duration::from_secs(1),
      "the budget must fire well before the per-read timeout: {:?}",
      start.elapsed()
    );

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn head_timeout_bounds_a_qpack_blocked_head() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let (addr, flag, server_task) = start_echo(
      SrvCfg::new()
        .with_head_timeout(Duration::from_millis(100))
        .with_read_timeout(Some(Duration::from_secs(2))),
    )
    .await;
    let (h3, client_flag) = connect_h3(addr).await;
    // Required Insert Count 2 without a matching encoder-stream insert keeps
    // the decoder blocked inside the head budget.
    let stream = h3.conn().open_bidi().await.expect("open bidi");
    let (send, _recv) = stream.split();
    let mut block = Vec::new();
    put_qpack_int(&mut block, 2, 8, 0x00);
    put_qpack_int(&mut block, 0, 7, 0x00);
    let mut request = Vec::new();
    put_frame(&mut request, HEADERS, &block);
    let start = Instant::now();
    send.send(&request).await.expect("blocked head");
    let _ = wait_close(h3.conn(), "a QPACK-blocked head").await;
    assert!(
      start.elapsed() < Duration::from_secs(1),
      "the budget must fire well before the per-read timeout: {:?}",
      start.elapsed()
    );

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn head_timeout_does_not_bound_a_dripped_request_body() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let app = Router::new().post("/echo", |ctx: hio_srv::Ctx<()>| async move {
      Response::from_vec(StatusCode::OK, ctx.body().to_vec())
    });
    let (addr, flag, server_task) = start_app(
      app,
      SrvCfg::new()
        .with_head_timeout(Duration::from_millis(60))
        .with_read_timeout(Some(Duration::from_secs(2))),
    )
    .await;
    let (h3, client_flag) = connect_h3(addr).await;
    let stream = h3.conn().open_bidi().await.expect("open bidi");
    let (send, recv) = stream.split();
    let mut request = Vec::new();
    put_frame(
      &mut request,
      HEADERS,
      &field_section(&[
        (b":method", b"POST"),
        (b":scheme", b"https"),
        (b":path", b"/echo"),
        (b":authority", SERVER_NAME.as_bytes()),
        (b"content-length", b"5"),
      ]),
    );
    send.send(&request).await.expect("request head");
    let mut data = Vec::new();
    put_frame(&mut data, DATA, b"hello");
    // Seven body bytes at 20 ms each spend 140 ms, past the 60 ms head budget.
    for byte in &data {
      sleep(Duration::from_millis(20)).await;
      send.send(&[*byte]).await.expect("body byte");
    }
    send.finish().expect("finish");

    let mut resp = Vec::new();
    let mut buf = [0_u8; 256];
    timeout(Duration::from_secs(2), async {
      loop {
        let cnt = recv.recv(&mut buf).await.expect("response bytes");
        if cnt == 0 {
          break;
        }
        resp.extend_from_slice(&buf[..cnt]);
      }
    })
    .await
    .expect("the head budget must not bound a slow body");

    let mut pos = 0;
    assert_eq!(read_varint(&resp, &mut pos), HEADERS);
    pos += read_varint(&resp, &mut pos) as usize;
    assert_eq!(read_varint(&resp, &mut pos), DATA);
    let len = read_varint(&resp, &mut pos) as usize;
    assert_eq!(&resp[pos..pos + len], b"hello");
    assert!(h3.conn().close_reason().is_none());

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn h3_drain_waits_for_both_quic_windows() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let drain = Duration::from_millis(100);
    let (addr, flag, server_task) = start_echo(SrvCfg::new().with_drain_timeout(drain)).await;
    let (h3, client_flag) = connect_h3(addr).await;
    let resp = h3
      .request(h3_head("GET", "/echo"), b"")
      .await
      .expect("echo response");
    assert_eq!(resp.status, 200);

    let start = Instant::now();
    flag.set();
    let done = timeout(Duration::from_secs(5), server_task).await;
    assert!(done.is_ok(), "serve_h3 must finish its drain");
    let elapsed = start.elapsed();
    assert!(
      elapsed >= drain * 2,
      "the endpoint needs a close window after the drain window: {elapsed:?}"
    );
    assert!(
      elapsed < Duration::from_millis(700),
      "serve_h3 must not wait for the old one-window grace: {elapsed:?}"
    );
    // The client must observe the QUIC close before `serve_h3` returns.
    let _ = wait_close(h3.conn(), "the client of a drained server").await;
    client_flag.set();
  });
}

#[test]
fn body_timeout_cancels_the_request_and_preserves_the_connection() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let cfg = SrvCfg::new()
      .with_body_timeout(Duration::from_millis(100))
      .with_read_timeout(None)
      .with_drain_timeout(Duration::from_millis(100));
    let (addr, flag, task) = start_echo(cfg).await;
    let (h3, client_flag) = connect_h3(addr).await;
    let stream = h3.conn().open_bidi().await.expect("open stream");
    let (send, recv) = stream.split();
    let mut wire = Vec::new();
    put_frame(
      &mut wire,
      HEADERS,
      &field_section(&[
        (b":method", b"POST"),
        (b":scheme", b"https"),
        (b":path", b"/echo"),
        (b":authority", SERVER_NAME.as_bytes()),
      ]),
    );
    send.send(&wire).await.expect("head");
    let mut buf = [0; 64];
    let reset = timeout(Duration::from_secs(2), recv.recv(&mut buf))
      .await
      .expect("body deadline");
    assert!(matches!(
      reset,
      Err(QuicError::StreamReset(code::H3_REQUEST_CANCELLED))
    ));
    assert!(h3.request(h3_head("GET", "/echo"), b"").await.is_ok());
    client_flag.set();
    flag.set();
    task.await.expect("server");
  });
}
