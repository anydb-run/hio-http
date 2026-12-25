//! Regression tests for HTTP/2 rapid-reset protection (`RL2_07`).

#![cfg(feature = "h2")]

use core::{net::Ipv4Addr, time::Duration};
use std::{net::SocketAddr, rc::Rc};

use hio_buf::{LocalBuf, LocalBufMut, WriteRentExt};
use hio_exec::{Executor, spawn_local, timeout, yield_now};
use hio_h2::{
  frame::{
    CODE_CALM, CODE_CANCEL, FLAG_ACK, FLAG_END_HEADER, FLAG_END_STREAM, FRAME_GOAWAY, FRAME_HEADER,
    FRAME_RST_STREAM, FRAME_SETTING, FrameReader, PREFACE, frame_buf, read_frame_bounded, read_u32,
  },
  hpack::HpackEncoder,
};
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_signal::ShutdownFlag;
use hio_srv::{Ctx, Response, Router, Server, SrvCfg};
use hio_tcp::{OwnedReadHalf, TcpListener, TcpStream};
use hio_trait::{AsyncWriteRent, DriverCfg, SignalKind};

type MockExec = Executor<MockDriver, Rc<MockDriver>>;

fn setup() -> (Rc<MockDriver>, MockExec, NetCore<MockDriver>) {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  let core = NetCore::new(Rc::clone(&driver));
  (driver, exec, core)
}

fn any_addr() -> SocketAddr {
  SocketAddr::from((Ipv4Addr::LOCALHOST, 0))
}

fn encode_req_head(enc: &mut HpackEncoder) -> LocalBuf {
  let mut out = LocalBufMut::new();
  enc.encode_header(&mut out, ":method", "GET");
  enc.encode_header(&mut out, ":scheme", "http");
  enc.encode_header(&mut out, ":path", "/rapid-reset");
  enc.encode_header(&mut out, ":authority", "localhost");
  out.freeze()
}

async fn read_until_goaway(mut rx: OwnedReadHalf<MockDriver>) -> Option<(u32, u32)> {
  let mut fr = FrameReader::new();
  while let Ok(Some(frame)) =
    read_frame_bounded(&mut rx, &mut fr, Some(Duration::from_secs(2))).await
  {
    if frame.kind == FRAME_GOAWAY && frame.payload.len() >= 8 {
      let raw = frame.payload.as_slice();
      let last = read_u32(raw);
      let code = read_u32(&raw[4..8]);
      return Some((last, code));
    }
  }
  None
}

#[test]
fn rapid_reset_storm_triggers_goaway_enhance_your_calm_and_closes() {
  let (driver, exec, core) = setup();
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), any_addr()).expect("bind");
    let addr = listener.local_addr().expect("addr");
    let flag = ShutdownFlag::new();
    let srv_flag = flag.clone();
    let router = Router::new().get("/rapid-reset", |_ctx: Ctx<()>| async { Response::ok("ok") });
    let srv_task = spawn_local(async move {
      let _ = Server::with_listener(listener)
        .cfg(SrvCfg::new().with_max_stream_limit(8))
        .with_shutdown_flag(srv_flag)
        .serve(router)
        .await;
    });

    let tcp = TcpStream::connect(core, addr).await.expect("connect");
    let (rx, mut tx) = tcp.into_split();
    let goaway_task = spawn_local(read_until_goaway(rx));

    // Send HTTP/2 preface and empty client SETTINGS.
    let mut wire = LocalBufMut::new();
    wire.put_slice(PREFACE);
    wire.put_slice(frame_buf(FRAME_SETTING, 0, 0, &[]).as_slice());
    wire.put_slice(frame_buf(FRAME_SETTING, FLAG_ACK, 0, &[]).as_slice());
    let (res, _) = tx.write_all(wire.freeze()).await;
    res.expect("write preface");

    // Flood HEADERS + immediate RST_STREAM well past `max_stream.max(100)`.
    let mut enc = HpackEncoder::new();
    let mut flood = LocalBufMut::new();
    for idx in 0..120_u32 {
      let stream_id = idx * 2 + 1;
      let head = encode_req_head(&mut enc);
      flood.put_slice(
        frame_buf(
          FRAME_HEADER,
          FLAG_END_HEADER | FLAG_END_STREAM,
          stream_id,
          head.as_slice(),
        )
        .as_slice(),
      );
      flood.put_slice(
        frame_buf(FRAME_RST_STREAM, 0, stream_id, &CODE_CANCEL.to_be_bytes()).as_slice(),
      );
    }
    let (res, _) = tx.write_all(flood.freeze()).await;
    let _ = res;

    let goaway = timeout(Duration::from_secs(2), goaway_task)
      .await
      .expect("goaway timeout");
    let (_last, code) = goaway
      .expect("join goaway_task")
      .expect("server must emit GOAWAY");
    assert_eq!(code, CODE_CALM, "rapid reset must emit ENHANCE_YOUR_CALM");

    // Clean up server loop.
    let _ = AsyncWriteRent::shutdown(&mut tx).await;
    driver.inject_signal(SignalKind::Interrupt);
    for _ in 0..64 {
      if flag.hit() {
        break;
      }
      yield_now().await;
    }
    let _ = timeout(Duration::from_millis(500), srv_task).await;
  });
}

#[test]
fn low_rate_stream_resets_keep_connection_alive() {
  let (driver, exec, core) = setup();
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), any_addr()).expect("bind");
    let addr = listener.local_addr().expect("addr");
    let flag = ShutdownFlag::new();
    let srv_flag = flag.clone();
    let router = Router::new().get("/rapid-reset", |_ctx: Ctx<()>| async { Response::ok("ok") });
    let srv_task = spawn_local(async move {
      let _ = Server::with_listener(listener)
        .cfg(SrvCfg::new().with_max_stream_limit(8))
        .with_shutdown_flag(srv_flag)
        .serve(router)
        .await;
    });

    let tcp = TcpStream::connect(core, addr).await.expect("connect");
    let (mut rx, mut tx) = tcp.into_split();

    let mut wire = LocalBufMut::new();
    wire.put_slice(PREFACE);
    wire.put_slice(frame_buf(FRAME_SETTING, 0, 0, &[]).as_slice());
    let mut enc = HpackEncoder::new();
    for idx in 0..5_u32 {
      let stream_id = idx * 2 + 1;
      let head = encode_req_head(&mut enc);
      wire
        .put_slice(frame_buf(FRAME_HEADER, FLAG_END_HEADER, stream_id, head.as_slice()).as_slice());
      wire.put_slice(
        frame_buf(FRAME_RST_STREAM, 0, stream_id, &CODE_CANCEL.to_be_bytes()).as_slice(),
      );
    }
    // Follow with a normal complete request on stream 11.
    let ok_head = encode_req_head(&mut enc);
    wire.put_slice(
      frame_buf(
        FRAME_HEADER,
        FLAG_END_HEADER | FLAG_END_STREAM,
        11,
        ok_head.as_slice(),
      )
      .as_slice(),
    );
    let (res, _) = tx.write_all(wire.freeze()).await;
    res.expect("write normal + 5 resets");

    let mut fr = FrameReader::new();
    let mut saw_stream_11_head = false;
    while let Ok(Some(frame)) = timeout(
      Duration::from_secs(2),
      read_frame_bounded(&mut rx, &mut fr, Some(Duration::from_secs(2))),
    )
    .await
    .expect("read timeout")
    {
      assert_ne!(
        frame.kind, FRAME_GOAWAY,
        "5 resets must not trip rapid-reset GOAWAY"
      );
      if frame.kind == FRAME_HEADER && frame.id == 11 {
        saw_stream_11_head = true;
        break;
      }
    }
    assert!(
      saw_stream_11_head,
      "stream 11 response must arrive normally"
    );

    let _ = AsyncWriteRent::shutdown(&mut tx).await;
    driver.inject_signal(SignalKind::Interrupt);
    for _ in 0..64 {
      if flag.hit() {
        break;
      }
      yield_now().await;
    }
    let _ = timeout(Duration::from_millis(500), srv_task).await;
  });
}
