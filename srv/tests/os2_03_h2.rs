//! HTTP/2 regression tests for `OS2_03` (`ReqBody`, `without_body_content_length`,
//! and mid-stream `ChunkTx::abort`).

#![cfg(feature = "h2")]

use core::{
  cell::{Cell, RefCell},
  net::Ipv4Addr,
  time::Duration,
};
use std::{net::SocketAddr, rc::Rc};

use hio_buf::{LocalBuf, LocalBufMut, WriteRentExt};
use hio_exec::{Either, Executor, select, spawn_local, yield_now};
use hio_h2::{
  frame::{
    CODE_CANCEL, CODE_INTERNAL, CODE_NO_ERROR, FLAG_ACK, FLAG_END_HEADER, FLAG_END_STREAM,
    FRAME_DATA, FRAME_HEADER, FRAME_RST_STREAM, FRAME_SETTING, FRAME_WINDOW_UPDATE, FrameReader,
    INITIAL_WINDOW, PREFACE, frame_buf, read_frame_bounded, read_u32,
  },
  hpack::{HpackDecoder, HpackEncoder},
};
use hio_http_base::vocab::StatusCode;
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_signal::ShutdownFlag;
#[cfg(feature = "compress")]
use hio_srv::{CompressCfg, CompressLayer};
use hio_srv::{Ctx, Response, Router, Server, SrvCfg, SrvError, StreamBody, StreamOutcome};
use hio_sync::Notify;
use hio_tcp::{TcpListener, TcpStream};
use hio_trait::{DriverCfg, SignalKind};

type MockExec = Executor<MockDriver, Rc<MockDriver>>;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;
const CHUNK_SZ: usize = 64 * 1024;
const HEAD_FIVE_GIB: u64 = 5 * 1024 * 1024 * 1024;

fn setup() -> (Rc<MockDriver>, MockExec, NetCore<MockDriver>) {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  let core = NetCore::new(Rc::clone(&driver));
  (driver, exec, core)
}

fn any_addr() -> SocketAddr {
  SocketAddr::from((Ipv4Addr::LOCALHOST, 0))
}

fn fnv_step(mut hash: u64, data: &[u8]) -> u64 {
  for &byte in data {
    hash ^= u64::from(byte);
    hash = hash.wrapping_mul(FNV_PRIME);
  }
  hash
}

fn fill_pattern(buf: &mut [u8], seq: usize) {
  let seed = ((seq as u8).wrapping_mul(37)).wrapping_add(11);
  for (idx, slot) in buf.iter_mut().enumerate() {
    *slot = seed.wrapping_add((idx as u8).wrapping_mul(13));
  }
}

async fn handle_stream_put(ctx: Ctx<()>) -> Response {
  assert!(
    ctx.body().is_empty(),
    "streaming mode must not pre-buffer body onto Ctx"
  );
  let Some(mut body) = ctx.take_stream_body() else {
    return Response::new(StatusCode::BAD_REQUEST);
  };
  let mut total = 0_u64;
  let mut hash = FNV_OFFSET;
  loop {
    match body.next_chunk().await {
      Ok(Some(chunk)) => {
        assert!(!chunk.is_empty());
        assert!(chunk.len() <= CHUNK_SZ);
        total = total.saturating_add(chunk.len() as u64);
        hash = fnv_step(hash, chunk.as_slice());
      }
      Ok(None) => break,
      Err(SrvError::BodyTooLarge) => return Response::new(StatusCode::PAYLOAD_TOO_LARGE),
      Err(_) => return Response::new(StatusCode::BAD_REQUEST),
    }
  }
  assert_eq!(body.bytes_read(), total);
  Response::new(StatusCode::OK)
    .header("x-total", total.to_string())
    .header("x-hash", format!("{hash:016x}"))
}

fn encode_h2_head(enc: &mut HpackEncoder, method: &str, path: &str, len: Option<u64>) -> LocalBuf {
  let mut out = LocalBufMut::new();
  enc.encode_header(&mut out, ":method", method);
  enc.encode_header(&mut out, ":scheme", "http");
  enc.encode_header(&mut out, ":path", path);
  enc.encode_header(&mut out, ":authority", "localhost");
  if let Some(n) = len {
    enc.encode_header(&mut out, "content-length", &n.to_string());
  }
  out.freeze()
}

#[test]
fn h2_streaming_put_head_length_and_stream_abort() {
  let (driver, exec, core) = setup();
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), any_addr()).expect("bind");
    let addr = listener.local_addr().expect("addr");
    let flag = ShutdownFlag::new();
    let srv_flag = flag.clone();
    let abort_outcome = Rc::new(Cell::new(None::<StreamOutcome>));
    let abort_cb = Rc::clone(&abort_outcome);
    let abort_gate = Rc::new(Notify::new());
    let h2_abort_gate = Rc::clone(&abort_gate);
    let router = Router::new()
      .put("/put", handle_stream_put)
      .route("/head-5g", hio_srv::MethodFilter::Head, || async {
        Response::new(StatusCode::OK).without_body_content_length(HEAD_FIVE_GIB)
      })
      .get("/abort", move || {
        let cb = Rc::clone(&abort_cb);
        let gate = Rc::clone(&h2_abort_gate);
        async move {
          let (tx, body) = StreamBody::channel(2);
          spawn_local(async move {
            let _ = tx.send("h2-part-1").await;
            gate.notified().await;
            tx.abort();
          })
          .detach();
          Response::stream(body.on_done(move |done| {
            cb.set(Some(done.outcome));
          }))
        }
      });

    let srv_task = spawn_local(async move {
      let _ = Server::with_listener(listener)
        .cfg(
          SrvCfg::new()
            .with_stream_body(true)
            .with_max_body_len(96 * 1024 * 1024),
        )
        .with_shutdown_flag(srv_flag)
        .serve(router)
        .await;
    });

    let tcp = TcpStream::connect(core, addr).await.expect("connect");
    let (mut rx, mut tx) = tcp.into_split();
    let mut wire = LocalBufMut::new();
    wire.put_slice(PREFACE);
    wire.put_slice(frame_buf(FRAME_SETTING, 0, 0, &[]).as_slice());
    wire.put_slice(frame_buf(FRAME_SETTING, FLAG_ACK, 0, &[]).as_slice());
    let (res, _) = tx.write_all(wire.freeze()).await;
    res.expect("write h2 preface");

    let h2_total: usize = 70 * 1024 * 1024;
    let mut enc = HpackEncoder::new();
    let put_head = encode_h2_head(&mut enc, "PUT", "/put", Some(h2_total as u64));
    let head3 = encode_h2_head(&mut enc, "HEAD", "/head-5g", None);
    let abort_head = encode_h2_head(&mut enc, "GET", "/abort", None);
    let (res, _) = tx
      .write_all(frame_buf(
        FRAME_HEADER,
        FLAG_END_HEADER,
        1,
        put_head.as_slice(),
      ))
      .await;
    res.expect("write PUT head");

    // Track peer connection & stream-1 TX windows updated via server WINDOW_UPDATEs.
    let conn_win = Rc::new(Cell::new(INITIAL_WINDOW));
    let stream1_win = Rc::new(Cell::new(INITIAL_WINDOW));
    let got_setting = Rc::new(Cell::new(false));
    let head1_fields = Rc::new(RefCell::new(Vec::<(String, String)>::new()));
    let head3_fields = Rc::new(RefCell::new(Vec::<(String, String)>::new()));
    let head3_end = Rc::new(Cell::new(false));
    let abort_end_stream = Rc::new(Cell::new(false));
    let abort_rst = Rc::new(Cell::new(None::<u32>));

    let reader_conn_win = Rc::clone(&conn_win);
    let reader_stream1_win = Rc::clone(&stream1_win);
    let reader_got_setting = Rc::clone(&got_setting);
    let r_h1 = Rc::clone(&head1_fields);
    let r_h3 = Rc::clone(&head3_fields);
    let r_h3_end = Rc::clone(&head3_end);
    let r_abort_end = Rc::clone(&abort_end_stream);
    let r_abort_rst = Rc::clone(&abort_rst);
    let done1 = Rc::new(Cell::new(false));
    let r_done1 = Rc::clone(&done1);
    let r_abort_gate = Rc::clone(&abort_gate);

    let reader_task = spawn_local(async move {
      let mut fr = FrameReader::new();
      let mut dec = HpackDecoder::new();
      while let Ok(Some(frame)) =
        read_frame_bounded(&mut rx, &mut fr, Some(Duration::from_secs(10))).await
      {
        match frame.kind {
          FRAME_SETTING if frame.flag & FLAG_ACK == 0 => {
            reader_got_setting.set(true);
          }
          FRAME_WINDOW_UPDATE if frame.payload.len() >= 4 => {
            let inc = i64::from(read_u32(frame.payload.as_slice()) & 0x7fff_ffff);
            if frame.id == 0 {
              reader_conn_win.set(reader_conn_win.get() + inc);
            } else if frame.id == 1 {
              reader_stream1_win.set(reader_stream1_win.get() + inc);
            }
          }
          FRAME_HEADER => {
            let decoded = dec
              .decode_buf(&frame.payload, 16 * 1024, 64)
              .expect("decode h2 response headers");
            let pairs: Vec<(String, String)> = decoded
              .field_li
              .iter()
              .map(|f| {
                (
                  String::from_utf8_lossy(f.name.as_slice()).into_owned(),
                  String::from_utf8_lossy(f.val.as_slice()).into_owned(),
                )
              })
              .collect();
            if frame.id == 1 {
              *r_h1.borrow_mut() = pairs;
              if frame.flag & FLAG_END_STREAM != 0 {
                r_done1.set(true);
              }
            } else if frame.id == 3 {
              *r_h3.borrow_mut() = pairs;
              if frame.flag & FLAG_END_STREAM != 0 {
                r_h3_end.set(true);
              }
            } else if frame.id == 5 && frame.flag & FLAG_END_STREAM != 0 {
              r_abort_end.set(true);
            }
          }
          FRAME_DATA => {
            if frame.id == 1 && frame.flag & FLAG_END_STREAM != 0 {
              r_done1.set(true);
            } else if frame.id == 5 {
              if frame.flag & FLAG_END_STREAM != 0 {
                r_abort_end.set(true);
              } else if !frame.payload.is_empty() {
                r_abort_gate.notify_one();
              }
            }
          }
          FRAME_RST_STREAM if frame.id == 5 && frame.payload.len() >= 4 => {
            r_abort_rst.set(Some(read_u32(frame.payload.as_slice())));
          }
          _ => {}
        }
      }
    });

    // Stream 70 MiB of DATA respecting flow-control windows from the server's ReqBody consumer.
    let mut sent = 0_usize;
    let mut hash = FNV_OFFSET;
    let mut seq = 0_usize;
    let mut pattern = vec![0_u8; 16 * 1024];
    while sent < h2_total {
      let avail = conn_win.get().min(stream1_win.get());
      if avail <= 0 {
        yield_now().await;
        continue;
      }
      let take = (h2_total - sent).min(16 * 1024).min(avail as usize);
      fill_pattern(&mut pattern[..take], seq);
      hash = fnv_step(hash, &pattern[..take]);
      conn_win.set(conn_win.get() - take as i64);
      stream1_win.set(stream1_win.get() - take as i64);
      sent += take;
      let flag = if sent == h2_total { FLAG_END_STREAM } else { 0 };
      let (res, _) = tx
        .write_all(frame_buf(FRAME_DATA, flag, 1, &pattern[..take]))
        .await;
      res.expect("write h2 DATA");
      seq += 1;
      if seq.is_multiple_of(32) {
        yield_now().await;
      }
    }
    while !done1.get() {
      yield_now().await;
    }
    assert!(got_setting.get());
    {
      let h1_list = head1_fields.borrow();
      assert!(
        h1_list
          .iter()
          .any(|(k, v)| k == "x-total" && v == &h2_total.to_string())
      );
      assert!(
        h1_list
          .iter()
          .any(|(k, v)| k == "x-hash" && v == &format!("{hash:016x}"))
      );
    }

    // Stream 3: HEAD /head-5g -> exact Content-Length: 5368709120 + END_STREAM.
    let (res, _) = tx
      .write_all(frame_buf(
        FRAME_HEADER,
        FLAG_END_HEADER | FLAG_END_STREAM,
        3,
        head3.as_slice(),
      ))
      .await;
    res.expect("write HEAD frame");
    while !head3_end.get() {
      yield_now().await;
    }
    assert!(
      head3_fields
        .borrow()
        .iter()
        .any(|(k, v)| k == "content-length" && v == &HEAD_FIVE_GIB.to_string())
    );

    // Stream 5: aborted stream must emit RST_STREAM(CODE_INTERNAL) and never END_STREAM.
    let (res, _) = tx
      .write_all(frame_buf(
        FRAME_HEADER,
        FLAG_END_HEADER | FLAG_END_STREAM,
        5,
        abort_head.as_slice(),
      ))
      .await;
    res.expect("write abort GET");
    while abort_rst.get().is_none() {
      yield_now().await;
    }
    assert_eq!(abort_rst.get(), Some(CODE_INTERNAL));
    assert!(!abort_end_stream.get());
    assert_eq!(abort_outcome.get(), Some(StreamOutcome::Aborted));

    drop(tx);
    driver.inject_signal(SignalKind::Interrupt);
    for _ in 0..64 {
      if flag.hit() {
        break;
      }
      yield_now().await;
    }
    let _ = srv_task.await;
    match select(reader_task, yield_now()).await {
      Either::Left(_) | Either::Right(_) => {}
    }
  });
}

#[test]
fn h2_streaming_body_timeout_delivers_srv_error_timeout() {
  let (driver, exec, core) = setup();
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), any_addr()).expect("bind");
    let addr = listener.local_addr().expect("addr");
    let flag = ShutdownFlag::new();
    let srv_flag = flag.clone();
    let seen_timeout = Rc::new(Cell::new(false));
    let seen_err = Rc::new(RefCell::new(None::<String>));
    let handler_done = Rc::new(Cell::new(false));
    let h_timeout = Rc::clone(&seen_timeout);
    let h_err = Rc::clone(&seen_err);
    let h_done = Rc::clone(&handler_done);
    let router = Router::new().post("/timeout", move |ctx: Ctx<()>| {
      let ok = Rc::clone(&h_timeout);
      let err_slot = Rc::clone(&h_err);
      let done = Rc::clone(&h_done);
      async move {
        let Some(mut body) = ctx.take_stream_body() else {
          done.set(true);
          return Response::new(StatusCode::BAD_REQUEST);
        };
        let resp = match body.next_chunk().await {
          Err(SrvError::Timeout) => {
            ok.set(true);
            Response::new(StatusCode::REQUEST_TIMEOUT)
          }
          other => {
            *err_slot.borrow_mut() = Some(format!("{other:?}"));
            Response::new(StatusCode::INTERNAL_SERVER_ERROR)
          }
        };
        done.set(true);
        resp
      }
    });

    let srv_task = spawn_local(async move {
      let _ = Server::with_listener(listener)
        .cfg(
          SrvCfg::new()
            .with_stream_body(true)
            .with_body_timeout(Duration::from_millis(50)),
        )
        .with_shutdown_flag(srv_flag)
        .serve(router)
        .await;
    });

    let tcp = TcpStream::connect(core, addr).await.expect("connect");
    let (mut rx, mut tx) = tcp.into_split();
    let mut enc = HpackEncoder::new();
    let head = encode_h2_head(&mut enc, "POST", "/timeout", Some(128));
    let mut wire = LocalBufMut::new();
    wire.put_slice(PREFACE);
    wire.put_slice(frame_buf(FRAME_SETTING, 0, 0, &[]).as_slice());
    wire.put_slice(frame_buf(FRAME_SETTING, FLAG_ACK, 0, &[]).as_slice());
    wire.put_slice(frame_buf(FRAME_HEADER, FLAG_END_HEADER, 1, head.as_slice()).as_slice());
    let (res, _) = tx.write_all(wire.freeze()).await;
    res.expect("write stalling POST headers");

    let mut fr = FrameReader::new();
    let mut dec = HpackDecoder::new();
    let mut status_408 = false;
    let mut end_408 = false;
    let mut rst_code = None;
    while let Ok(Some(frame)) =
      read_frame_bounded(&mut rx, &mut fr, Some(Duration::from_secs(5))).await
    {
      if frame.kind == FRAME_HEADER && frame.id == 1 {
        let decoded = dec
          .decode_buf(&frame.payload, 16 * 1024, 64)
          .expect("decode timeout response");
        status_408 = decoded
          .field_li
          .iter()
          .any(|f| f.name.as_slice() == b":status" && f.val.as_slice() == b"408");
        if frame.flag & FLAG_END_STREAM != 0 {
          end_408 = true;
        }
      } else if frame.kind == FRAME_DATA && frame.id == 1 && frame.flag & FLAG_END_STREAM != 0 {
        end_408 = true;
      } else if frame.kind == FRAME_RST_STREAM && frame.id == 1 && frame.payload.len() >= 4 {
        assert!(
          end_408,
          "RST_STREAM(NO_ERROR) must arrive after the 408 response END_STREAM"
        );
        rst_code = Some(read_u32(frame.payload.as_slice()));
        break;
      }
    }
    assert!(handler_done.get(), "handler never completed on timeout");
    assert!(
      seen_timeout.get(),
      "expected SrvError::Timeout, got {:?}",
      *seen_err.borrow()
    );
    assert!(status_408, "expected 408 Request Timeout response");
    assert!(end_408, "expected END_STREAM on 408 response");
    assert_eq!(
      rst_code,
      Some(CODE_NO_ERROR),
      "expected RFC 9113 8.1 RST_STREAM(NO_ERROR) when peer never ended request stream"
    );

    drop(tx);
    driver.inject_signal(SignalKind::Interrupt);
    for _ in 0..64 {
      if flag.hit() {
        break;
      }
      yield_now().await;
    }
    let _ = srv_task.await;
  });
}

#[test]
fn h2_streaming_body_timeout_late_data_resets_with_cancel() {
  let (driver, exec, core) = setup();
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), any_addr()).expect("bind");
    let addr = listener.local_addr().expect("addr");
    let flag = ShutdownFlag::new();
    let srv_flag = flag.clone();
    let timeout_hit = Rc::new(Notify::new());
    let allow_408 = Rc::new(Notify::new());
    let h_hit = Rc::clone(&timeout_hit);
    let h_allow = Rc::clone(&allow_408);
    let router = Router::new().post("/timeout", move |ctx: Ctx<()>| {
      let hit = Rc::clone(&h_hit);
      let allow = Rc::clone(&h_allow);
      async move {
        let Some(mut body) = ctx.take_stream_body() else {
          return Response::new(StatusCode::BAD_REQUEST);
        };
        let res = body.next_chunk().await;
        assert!(matches!(res, Err(SrvError::Timeout)));
        hit.notify_one();
        allow.notified().await;
        Response::new(StatusCode::REQUEST_TIMEOUT)
      }
    });

    let srv_task = spawn_local(async move {
      let _ = Server::with_listener(listener)
        .cfg(
          SrvCfg::new()
            .with_stream_body(true)
            .with_body_timeout(Duration::from_millis(50)),
        )
        .with_shutdown_flag(srv_flag)
        .serve(router)
        .await;
    });

    let tcp = TcpStream::connect(core, addr).await.expect("connect");
    let (mut rx, mut tx) = tcp.into_split();
    let mut enc = HpackEncoder::new();
    let head = encode_h2_head(&mut enc, "POST", "/timeout", Some(128));
    let mut wire = LocalBufMut::new();
    wire.put_slice(PREFACE);
    wire.put_slice(frame_buf(FRAME_SETTING, 0, 0, &[]).as_slice());
    wire.put_slice(frame_buf(FRAME_SETTING, FLAG_ACK, 0, &[]).as_slice());
    wire.put_slice(frame_buf(FRAME_HEADER, FLAG_END_HEADER, 1, head.as_slice()).as_slice());
    let (res, _) = tx.write_all(wire.freeze()).await;
    res.expect("write stalling POST headers");

    timeout_hit.notified().await;
    let (res, _) = tx
      .write_all(frame_buf(FRAME_DATA, 0, 1, b"late-payload"))
      .await;
    res.expect("write late DATA frame");

    let mut fr = FrameReader::new();
    let mut rst_code = None;
    while let Ok(Some(frame)) =
      read_frame_bounded(&mut rx, &mut fr, Some(Duration::from_secs(5))).await
    {
      if frame.kind == FRAME_RST_STREAM && frame.id == 1 && frame.payload.len() >= 4 {
        rst_code = Some(read_u32(frame.payload.as_slice()));
        break;
      }
    }
    assert_eq!(
      rst_code,
      Some(CODE_CANCEL),
      "late DATA after body_timeout must reset with CODE_CANCEL, not CODE_STREAM_CLOSED"
    );

    allow_408.notify_one();
    drop(tx);
    driver.inject_signal(SignalKind::Interrupt);
    for _ in 0..64 {
      if flag.hit() {
        break;
      }
      yield_now().await;
    }
    let _ = srv_task.await;
  });
}

#[cfg(feature = "compress")]
#[test]
fn h2_compressed_streaming_abort_resets_with_internal_not_no_error() {
  let (driver, exec, core) = setup();
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), any_addr()).expect("bind");
    let addr = listener.local_addr().expect("addr");
    let flag = ShutdownFlag::new();
    let srv_flag = flag.clone();
    let outcome = Rc::new(Cell::new(None::<StreamOutcome>));
    let outcome_cb = Rc::clone(&outcome);
    let abort_gate = Rc::new(Notify::new());
    let srv_gate = Rc::clone(&abort_gate);
    let router = Router::new()
      .post("/compress-abort", move || {
        let cb = Rc::clone(&outcome_cb);
        let gate = Rc::clone(&srv_gate);
        async move {
          let (tx, body) = StreamBody::channel(2);
          spawn_local(async move {
            let _ = tx.send("compressible h2 stream payload chunk one\n").await;
            gate.notified().await;
            tx.abort();
          })
          .detach();
          Response::stream(body.on_done(move |done| {
            cb.set(Some(done.outcome));
          }))
        }
      })
      .layer(CompressLayer::new());

    let srv_task = spawn_local(async move {
      let _ = Server::with_listener(listener)
        .cfg(
          SrvCfg::new()
            .with_stream_body(true)
            .with_compress(CompressCfg::default().with_min_len(0)),
        )
        .with_shutdown_flag(srv_flag)
        .serve(router)
        .await;
    });

    let tcp = TcpStream::connect(core, addr).await.expect("connect");
    let (mut rx, mut tx) = tcp.into_split();
    let mut enc = HpackEncoder::new();
    let mut head_mut = LocalBufMut::new();
    enc.encode_header(&mut head_mut, ":method", "POST");
    enc.encode_header(&mut head_mut, ":scheme", "http");
    enc.encode_header(&mut head_mut, ":path", "/compress-abort");
    enc.encode_header(&mut head_mut, ":authority", "localhost");
    enc.encode_header(&mut head_mut, "accept-encoding", "gzip");
    let head = head_mut.freeze();

    // Intentionally leave the request stream open (no FLAG_END_STREAM) so any
    // fallthrough into `finish_stream` without `aborted` would emit `CODE_NO_ERROR`.
    let mut wire = LocalBufMut::new();
    wire.put_slice(PREFACE);
    wire.put_slice(frame_buf(FRAME_SETTING, 0, 0, &[]).as_slice());
    wire.put_slice(frame_buf(FRAME_SETTING, FLAG_ACK, 0, &[]).as_slice());
    wire.put_slice(frame_buf(FRAME_HEADER, FLAG_END_HEADER, 1, head.as_slice()).as_slice());
    let (res, _) = tx.write_all(wire.freeze()).await;
    res.expect("write compressed stream request");

    let mut fr = FrameReader::new();
    let mut dec = HpackDecoder::new();
    let mut saw_gzip = false;
    let mut saw_data = false;
    let mut saw_end = false;
    let mut rst_code = None;
    while let Ok(Some(frame)) =
      read_frame_bounded(&mut rx, &mut fr, Some(Duration::from_secs(5))).await
    {
      match frame.kind {
        FRAME_HEADER if frame.id == 1 => {
          let decoded = dec
            .decode_buf(&frame.payload, 16 * 1024, 64)
            .expect("decode response headers");
          saw_gzip = decoded
            .field_li
            .iter()
            .any(|f| f.name.as_slice() == b"content-encoding" && f.val.as_slice() == b"gzip");
          if frame.flag & FLAG_END_STREAM != 0 {
            saw_end = true;
          }
        }
        FRAME_DATA if frame.id == 1 => {
          if frame.flag & FLAG_END_STREAM != 0 {
            saw_end = true;
          }
          if !frame.payload.is_empty() && !saw_data {
            saw_data = true;
            abort_gate.notify_one();
          }
        }
        FRAME_RST_STREAM if frame.id == 1 && frame.payload.len() >= 4 => {
          rst_code = Some(read_u32(frame.payload.as_slice()));
          break;
        }
        _ => {}
      }
    }

    assert!(saw_gzip, "expected content-encoding: gzip on response head");
    assert!(saw_data, "expected compressed DATA before abort");
    assert!(
      !saw_end,
      "aborted compressed stream must never send END_STREAM"
    );
    assert_eq!(rst_code, Some(CODE_INTERNAL));
    assert_eq!(outcome.get(), Some(StreamOutcome::Aborted));

    drop(tx);
    driver.inject_signal(SignalKind::Interrupt);
    for _ in 0..64 {
      if flag.hit() {
        break;
      }
      yield_now().await;
    }
    let _ = srv_task.await;
  });
}
