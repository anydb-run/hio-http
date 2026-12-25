//! Regression tests for `OS2_03` (`hio_srv` streaming requests, HEAD length,
//! and mid-stream producer aborts).

use core::{cell::Cell, net::Ipv4Addr};
use std::{net::SocketAddr, rc::Rc};

use hio_buf::{LocalBuf, LocalBufMut};
use hio_exec::{Executor, spawn_local, yield_now};
use hio_http_base::vocab::StatusCode;
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_signal::ShutdownFlag;
#[cfg(feature = "compress")]
use hio_srv::{CompressCfg, CompressLayer};
use hio_srv::{Ctx, Response, Router, Server, SrvCfg, SrvError, StreamBody, StreamOutcome};
use hio_sync::Notify;
use hio_tcp::{TcpListener, TcpStream};
use hio_trait::{AsyncReadRent, AsyncWriteRent, DriverCfg, SignalKind};

type MockExec = Executor<MockDriver, Rc<MockDriver>>;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;
const CHUNK_SZ: usize = 64 * 1024;
const BIG_STREAM_BYTES: usize = 128 * 1024 * 1024;
const CHUNKED_STREAM_BYTES: usize = 72 * 1024 * 1024;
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

async fn write_all_buf<W: AsyncWriteRent>(tx: &mut W, buf: LocalBuf) {
  let mut off = 0;
  let len = buf.len();
  while off < len {
    let slice = buf.slice(off..len);
    let (res, _) = tx.write(slice).await;
    let wrote = res.expect("write chunk");
    assert!(wrote > 0, "unexpected zero-byte write");
    off += wrote;
  }
}

async fn read_h1_response<R: AsyncReadRent>(rx: &mut R, raw_out: &mut Vec<u8>) -> (u16, String) {
  loop {
    let (res, buf) = rx.read(LocalBufMut::with_cap(4096)).await;
    let n = res.expect("read h1 response");
    assert!(n > 0, "unexpected EOF waiting for HTTP/1.1 head");
    raw_out.extend_from_slice(&buf.as_slice()[..n]);
    if let Some(pos) = raw_out.windows(4).position(|win| win == b"\r\n\r\n") {
      let head_bytes = &raw_out[..pos + 4];
      let head_text = String::from_utf8_lossy(head_bytes).into_owned();
      let status = head_text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .expect("HTTP/1.1 status code");
      raw_out.drain(..pos + 4);
      return (status, head_text);
    }
  }
}

fn find_header<'a>(head_text: &'a str, name: &str) -> Option<&'a str> {
  for line in head_text.lines().skip(1) {
    if let Some((k, v)) = line.split_once(':')
      && k.trim().eq_ignore_ascii_case(name)
    {
      return Some(v.trim());
    }
  }
  None
}

async fn handle_stream_put(ctx: Ctx<()>) -> Response {
  assert!(
    ctx.body().is_empty(),
    "streaming mode must not pre-buffer body onto Ctx"
  );
  let Some(mut body) = ctx.take_stream_body() else {
    return Response::new(StatusCode::BAD_REQUEST);
  };
  assert!(
    ctx.take_stream_body().is_none(),
    "take_stream_body must yield None on second call"
  );
  let mut total = 0_u64;
  let mut hash = FNV_OFFSET;
  loop {
    match body.next_chunk().await {
      Ok(Some(chunk)) => {
        assert!(!chunk.is_empty());
        assert!(
          chunk.len() <= CHUNK_SZ,
          "chunk {} exceeded bounded ceiling {}",
          chunk.len(),
          CHUNK_SZ
        );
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

#[test]
fn h1_streams_over_64mib_content_length_and_chunked_keepalive() {
  let (driver, exec, core) = setup();
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), any_addr()).expect("bind");
    let addr = listener.local_addr().expect("addr");
    let flag = ShutdownFlag::new();
    let srv_flag = flag.clone();
    let router = Router::new().put("/put", handle_stream_put);
    let srv_task = spawn_local(async move {
      let _ = Server::with_listener(listener)
        .cfg(
          SrvCfg::new()
            .with_stream_body(true)
            .with_max_body_len(160 * 1024 * 1024),
        )
        .with_shutdown_flag(srv_flag)
        .serve(router)
        .await;
    });

    let tcp = TcpStream::connect(core, addr).await.expect("connect");
    let (mut rx, mut tx) = tcp.into_split();

    // Request 1: 128 MiB Content-Length streamed in 64 KiB chunks.
    let head1 = format!(
      "PUT /put HTTP/1.1\r\nHost: localhost\r\nContent-Length: {BIG_STREAM_BYTES}\r\n\r\n"
    );
    write_all_buf(&mut tx, LocalBuf::from_vec(head1.into_bytes())).await;
    let mut pattern = vec![0_u8; CHUNK_SZ];
    let mut sent = 0_usize;
    let mut hash1 = FNV_OFFSET;
    let mut seq = 0_usize;
    while sent < BIG_STREAM_BYTES {
      let take = (BIG_STREAM_BYTES - sent).min(CHUNK_SZ);
      fill_pattern(&mut pattern[..take], seq);
      hash1 = fnv_step(hash1, &pattern[..take]);
      write_all_buf(&mut tx, LocalBuf::copy_from_slice(&pattern[..take])).await;
      sent += take;
      seq += 1;
      if seq.is_multiple_of(16) {
        yield_now().await;
      }
    }
    let mut raw = Vec::new();
    let (status, resp_head) = read_h1_response(&mut rx, &mut raw).await;
    assert_eq!(status, 200);
    assert_eq!(
      find_header(&resp_head, "x-total"),
      Some(BIG_STREAM_BYTES.to_string().as_str())
    );
    assert_eq!(
      find_header(&resp_head, "x-hash"),
      Some(format!("{hash1:016x}").as_str())
    );

    // Request 2 on the same keep-alive connection: 72 MiB Transfer-Encoding: chunked.
    let head2 = b"PUT /put HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n";
    write_all_buf(&mut tx, LocalBuf::from_static(head2)).await;
    let mut sent2 = 0_usize;
    let mut hash2 = FNV_OFFSET;
    while sent2 < CHUNKED_STREAM_BYTES {
      let take = (CHUNKED_STREAM_BYTES - sent2).min(CHUNK_SZ);
      fill_pattern(&mut pattern[..take], seq + 100);
      hash2 = fnv_step(hash2, &pattern[..take]);
      let mut frame = LocalBufMut::with_cap(take + 16);
      frame.put_slice(format!("{take:x}\r\n").as_bytes());
      frame.put_slice(&pattern[..take]);
      frame.put_slice(b"\r\n");
      write_all_buf(&mut tx, frame.freeze()).await;
      sent2 += take;
      seq += 1;
      if seq.is_multiple_of(16) {
        yield_now().await;
      }
    }
    write_all_buf(&mut tx, LocalBuf::from_static(b"0\r\n\r\n")).await;
    let (status2, resp_head2) = read_h1_response(&mut rx, &mut raw).await;
    assert_eq!(status2, 200);
    assert_eq!(
      find_header(&resp_head2, "x-total"),
      Some(CHUNKED_STREAM_BYTES.to_string().as_str())
    );
    assert_eq!(
      find_header(&resp_head2, "x-hash"),
      Some(format!("{hash2:016x}").as_str())
    );

    drop(tx);
    drop(rx);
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
fn h1_stream_early_reject_and_body_too_large_do_not_hang() {
  let (driver, exec, core) = setup();
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), any_addr()).expect("bind");
    let addr = listener.local_addr().expect("addr");
    let flag = ShutdownFlag::new();
    let srv_flag = flag.clone();
    let router = Router::new()
      .put("/reject", |_ctx: Ctx<()>| async {
        Response::new(StatusCode::FORBIDDEN)
      })
      .put("/put", handle_stream_put);
    let srv_task = spawn_local(async move {
      let _ = Server::with_listener(listener)
        .cfg(
          SrvCfg::new()
            .with_stream_body(true)
            .with_max_body_len(256 * 1024),
        )
        .with_shutdown_flag(srv_flag)
        .serve(router)
        .await;
    });

    // Case 1: handler immediately returns 403 on a 128 KiB streaming upload without consuming body.
    let tcp1 = TcpStream::connect(core.clone(), addr)
      .await
      .expect("connect");
    let (mut rx1, mut tx1) = tcp1.into_split();
    write_all_buf(
      &mut tx1,
      LocalBuf::from_static(
        b"PUT /reject HTTP/1.1\r\nHost: localhost\r\nContent-Length: 131072\r\n\r\nhello",
      ),
    )
    .await;
    let mut raw1 = Vec::new();
    let (status1, head1) = read_h1_response(&mut rx1, &mut raw1).await;
    assert_eq!(status1, 403);
    assert_eq!(find_header(&head1, "connection"), Some("close"));
    drop((rx1, tx1));

    // Case 2: Transfer-Encoding: chunked body exceeding max_body_len returns 413 cleanly.
    let tcp2 = TcpStream::connect(core, addr).await.expect("connect");
    let (mut rx2, mut tx2) = tcp2.into_split();
    write_all_buf(
      &mut tx2,
      LocalBuf::from_static(
        b"PUT /put HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n",
      ),
    )
    .await;
    let big_chunk = vec![b'a'; 300 * 1024];
    let mut frame = LocalBufMut::with_cap(big_chunk.len() + 32);
    frame.put_slice(format!("{:x}\r\n", big_chunk.len()).as_bytes());
    frame.put_slice(&big_chunk);
    frame.put_slice(b"\r\n0\r\n\r\n");
    write_all_buf(&mut tx2, frame.freeze()).await;
    let mut raw2 = Vec::new();
    let (status2, head2) = read_h1_response(&mut rx2, &mut raw2).await;
    assert_eq!(status2, 413);
    assert_eq!(find_header(&head2, "connection"), Some("close"));
    drop((rx2, tx2));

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
fn h1_head_without_body_content_length_emits_exact_header_and_zero_body() {
  let (driver, exec, core) = setup();
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), any_addr()).expect("bind");
    let addr = listener.local_addr().expect("addr");
    let flag = ShutdownFlag::new();
    let srv_flag = flag.clone();
    let router = Router::new()
      .route("/head-5g", hio_srv::MethodFilter::Head, || async {
        Response::new(StatusCode::OK).without_body_content_length(HEAD_FIVE_GIB)
      })
      .get("/get-empty", || async {
        Response::new(StatusCode::OK).without_body_content_length(12_345)
      });
    let srv_task = spawn_local(async move {
      let _ = Server::with_listener(listener)
        .with_shutdown_flag(srv_flag)
        .serve(router)
        .await;
    });

    let tcp = TcpStream::connect(core, addr).await.expect("connect");
    let (mut rx, mut tx) = tcp.into_split();
    write_all_buf(
      &mut tx,
      LocalBuf::from_static(b"HEAD /head-5g HTTP/1.1\r\nHost: localhost\r\n\r\n"),
    )
    .await;
    let mut raw = Vec::new();
    let (status, head) = read_h1_response(&mut rx, &mut raw).await;
    assert_eq!(status, 200);
    assert_eq!(
      find_header(&head, "content-length"),
      Some(HEAD_FIVE_GIB.to_string().as_str())
    );
    assert!(
      raw.is_empty(),
      "HEAD response unexpectedly carried {} trailing bytes",
      raw.len()
    );

    // Same connection stays reusable and GET with Body::Empty clamps Content-Length to 0.
    write_all_buf(
      &mut tx,
      LocalBuf::from_static(
        b"GET /get-empty HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
      ),
    )
    .await;
    let (status2, head2) = read_h1_response(&mut rx, &mut raw).await;
    assert_eq!(status2, 200);
    assert_eq!(find_header(&head2, "content-length"), Some("0"));
    let (eof_res, _) = rx.read(LocalBufMut::with_cap(64)).await;
    assert_eq!(eof_res.expect("eof read"), 0);

    drop((tx, rx));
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
fn h1_stream_abort_closes_connection_without_terminating_chunk() {
  let (driver, exec, core) = setup();
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), any_addr()).expect("bind");
    let addr = listener.local_addr().expect("addr");
    let flag = ShutdownFlag::new();
    let srv_flag = flag.clone();
    let outcome = Rc::new(Cell::new(None::<StreamOutcome>));
    let outcome_cb = Rc::clone(&outcome);
    let deferred_outcome = Rc::clone(&outcome);
    let abort_gate = Rc::new(Notify::new());
    let gate1 = Rc::clone(&abort_gate);
    let gate2 = Rc::clone(&abort_gate);
    let router = Router::new()
      .get("/abort", move || {
        let cb = Rc::clone(&outcome_cb);
        let gate = Rc::clone(&gate1);
        async move {
          let (tx, body) = StreamBody::channel(2);
          spawn_local(async move {
            let _ = tx.send("hello-part-1").await;
            gate.notified().await;
            tx.abort();
          })
          .detach();
          Response::stream(body.on_done(move |done| {
            cb.set(Some(done.outcome));
          }))
        }
      })
      .get("/abort-deferred", move || {
        let cb = Rc::clone(&deferred_outcome);
        let gate = Rc::clone(&gate2);
        async move {
          let (tx, body) = StreamBody::channel(2);
          spawn_local(async move {
            let _ = tx.send("deferred-partial").await;
            let _ = tx.write_head().await;
            gate.notified().await;
            tx.abort();
          })
          .detach();
          Response::stream_deferred(body.on_done(move |done| {
            cb.set(Some(done.outcome));
          }))
        }
      });

    let srv_task = spawn_local(async move {
      let _ = Server::with_listener(listener)
        .with_shutdown_flag(srv_flag)
        .serve(router)
        .await;
    });

    for (path, marker) in [
      ("/abort", "hello-part-1"),
      ("/abort-deferred", "deferred-partial"),
    ] {
      outcome.set(None);
      let tcp = TcpStream::connect(core.clone(), addr)
        .await
        .expect("connect");
      let (mut rx, mut tx) = tcp.into_split();
      let req = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n");
      write_all_buf(&mut tx, LocalBuf::from_vec(req.into_bytes())).await;
      let mut all = Vec::new();
      let mut signaled = false;
      loop {
        let (res, buf) = rx.read(LocalBufMut::with_cap(4096)).await;
        match res {
          Ok(0) | Err(_) => break,
          Ok(n) => {
            all.extend_from_slice(&buf.as_slice()[..n]);
            if !signaled && String::from_utf8_lossy(&all).contains(marker) {
              signaled = true;
              abort_gate.notify_one();
            }
          }
        }
      }
      assert!(
        signaled,
        "client never observed partial chunk {marker} on {path}"
      );
      assert!(
        !all.ends_with(b"0\r\n\r\n"),
        "aborted HTTP/1.1 stream {path} emitted clean terminating chunk: {:?}",
        String::from_utf8_lossy(&all)
      );
      let text = String::from_utf8_lossy(&all);
      assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
      assert!(
        text.contains("Transfer-Encoding: chunked") || text.contains("transfer-encoding: chunked")
      );
      assert_eq!(outcome.get(), Some(StreamOutcome::Aborted));
      drop((tx, rx));
    }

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
fn h1_compressed_stream_abort_omits_terminating_chunk() {
  let (driver, exec, core) = setup();
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), any_addr()).expect("bind");
    let addr = listener.local_addr().expect("addr");
    let flag = ShutdownFlag::new();
    let srv_flag = flag.clone();
    let outcome = Rc::new(Cell::new(None::<StreamOutcome>));
    let outcome_cb = Rc::clone(&outcome);
    let abort_gate = Rc::new(Notify::new());
    let gate_srv = Rc::clone(&abort_gate);
    let router = Router::new()
      .get("/abort-gzip", move || {
        let cb = Rc::clone(&outcome_cb);
        let gate = Rc::clone(&gate_srv);
        async move {
          let (tx, body) = StreamBody::channel(2);
          spawn_local(async move {
            let _ = tx.send("compressible payload chunk one\n").await;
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
        .cfg(SrvCfg::new().with_compress(CompressCfg::default().with_min_len(0)))
        .with_shutdown_flag(srv_flag)
        .serve(router)
        .await;
    });

    let tcp = TcpStream::connect(core, addr).await.expect("connect");
    let (mut rx, mut tx) = tcp.into_split();
    write_all_buf(
      &mut tx,
      LocalBuf::from_static(
        b"GET /abort-gzip HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: gzip\r\n\r\n",
      ),
    )
    .await;
    let mut all = Vec::new();
    let mut signaled = false;
    loop {
      let (res, buf) = rx.read(LocalBufMut::with_cap(4096)).await;
      match res {
        Ok(0) | Err(_) => break,
        Ok(n) => {
          all.extend_from_slice(&buf.as_slice()[..n]);
          if !signaled
            && let Some(pos) = all.windows(4).position(|win| win == b"\r\n\r\n")
            && all.len() > pos + 4
          {
            signaled = true;
            abort_gate.notify_one();
          }
        }
      }
    }
    assert!(signaled, "client never received partial compressed chunk");
    assert!(
      !all.ends_with(b"0\r\n\r\n"),
      "aborted compressed stream must never write 0\\r\\n\\r\\n"
    );
    assert_eq!(outcome.get(), Some(StreamOutcome::Aborted));
    drop((tx, rx));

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
