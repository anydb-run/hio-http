//! Route-level compression policy and custom codec stacks.
//!
//! The builtin overrides ride on the shared writer pipeline. A custom codec
//! stack is encoded by the layer itself; every assertion also proves the body is
//! coded exactly once, because a second (builtin) pass would make the custom
//! decoder fail or produce the wrong plaintext.

#![cfg(feature = "compress")]

use core::{cell::Cell, iter::repeat_n, time::Duration};
use std::{net::SocketAddr, rc::Rc};

use hio_compress::{
  Codec, CodecChain, CompressError, DecodeLimit, DecodeStep, Encoding, NoCodec, OneShotEncoder,
  StreamDecoder, StreamEncoder,
};
use hio_exec::{Executor, spawn_local, yield_now};
use hio_http_base::vocab::StatusCode;
use hio_mock::MockDriver;
use hio_signal::ShutdownFlag;
use hio_srv::{
  CompressCfg, CompressLayer, Ctx, Response, Router, Server, SrvCfg, StreamBody, StreamOutcome,
};
use hio_test_http::{connect, listen};
use hio_trait::{DriverCfg, SignalKind};

/// Coding token the test codec advertises.
const RLE: Encoding = Encoding::Custom("x-rle");

/// Preference list that offers only the test coding.
const RLE_PREF: &[Encoding] = &[RLE];

/// Long repeated payload that the test codec shrinks.
fn repeated(byte: u8, len: usize) -> String {
  String::from_utf8(vec![byte; len]).expect("ascii payload")
}

/// Run-length encoder used as both the one-shot and the streaming encoder.
#[derive(Clone, Copy, Debug, Default)]
struct RleEnc;

impl RleEnc {
  /// Appends one `[byte, hi, lo]` run per repeated byte span.
  fn encode(src: &[u8], dst: &mut Vec<u8>) {
    let mut idx = 0;
    while idx < src.len() {
      let byte = src[idx];
      let mut run = 1;
      while idx + run < src.len() && src[idx + run] == byte && run < u16::MAX as usize {
        run += 1;
      }
      dst.push(byte);
      dst.push((run >> 8) as u8);
      dst.push(run as u8);
      idx += run;
    }
  }
}

impl OneShotEncoder for RleEnc {
  fn compress_into(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<(), CompressError> {
    Self::encode(src, dst);
    Ok(())
  }
}

impl StreamEncoder for RleEnc {
  fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<(), CompressError> {
    Self::encode(src, dst);
    Ok(())
  }

  fn flush(&mut self, _dst: &mut Vec<u8>) -> Result<(), CompressError> {
    Ok(())
  }

  fn finish(&mut self, _dst: &mut Vec<u8>) -> Result<(), CompressError> {
    Ok(())
  }

  fn reset(&mut self) {}
}

/// Streaming decoder for [`RleEnc`], with the same output cap as a real codec.
struct RleDec {
  /// Bytes produced so far.
  out_cnt: usize,
  /// Output cap.
  limit: DecodeLimit,
}

impl StreamDecoder for RleDec {
  fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<DecodeStep, CompressError> {
    if src.len() % 3 != 0 {
      return Err(CompressError::CorruptData);
    }
    for run in src.as_chunks::<3>().0 {
      let len = usize::from(u16::from_be_bytes([run[1], run[2]]));
      let out_cnt = self.out_cnt.saturating_add(len);
      if out_cnt > self.limit.max_output_byte {
        return Err(CompressError::OutputLimitExceeded);
      }
      self.out_cnt = out_cnt;
      dst.extend(repeat_n(run[0], len));
    }
    Ok(DecodeStep::NeedInput)
  }

  fn finish(&mut self, _dst: &mut Vec<u8>) -> Result<(), CompressError> {
    Ok(())
  }

  fn reset(&mut self, limit: DecodeLimit) {
    self.out_cnt = 0;
    self.limit = limit;
  }
}

/// Test codec family.
#[derive(Clone, Copy, Debug)]
struct RleCodec;

impl Codec for RleCodec {
  type OneShot = RleEnc;
  type Stream = RleEnc;
  type Decoder = RleDec;

  fn one_shot(&self) -> Result<Self::OneShot, CompressError> {
    Ok(RleEnc)
  }

  fn stream(&self) -> Result<Self::Stream, CompressError> {
    Ok(RleEnc)
  }

  fn decoder(&self, limit: DecodeLimit) -> Result<Self::Decoder, CompressError> {
    Ok(RleDec { out_cnt: 0, limit })
  }
}

/// Stack with the single test coding.
fn rle_stack() -> CodecChain<RleCodec, NoCodec> {
  CodecChain::new(RleCodec, NoCodec)
}

/// Codec whose streaming encoder cannot be built, so the layer must fall back.
#[derive(Clone, Copy, Debug)]
struct BrokenStreamCodec;

impl Codec for BrokenStreamCodec {
  type OneShot = RleEnc;
  type Stream = RleEnc;
  type Decoder = RleDec;

  fn one_shot(&self) -> Result<Self::OneShot, CompressError> {
    Ok(RleEnc)
  }

  fn stream(&self) -> Result<Self::Stream, CompressError> {
    Err(CompressError::Backend)
  }

  fn decoder(&self, limit: DecodeLimit) -> Result<Self::Decoder, CompressError> {
    Ok(RleDec { out_cnt: 0, limit })
  }
}

/// Stack whose streaming encoder construction always fails.
fn broken_stream_stack() -> CodecChain<BrokenStreamCodec, NoCodec> {
  CodecChain::new(BrokenStreamCodec, NoCodec)
}

/// Payload the test codec expands threefold: no run is longer than one byte.
fn incompressible(len: usize) -> String {
  String::from_utf8((0..len).map(|idx| b'a' + (idx % 26) as u8).collect()).expect("ascii payload")
}

/// Decodes one body with the test codec.
fn decode_rle(body: &[u8]) -> Vec<u8> {
  let mut decoder = RleDec {
    out_cnt: 0,
    limit: DecodeLimit::new(),
  };
  let mut out = Vec::new();
  decoder.push(body, &mut out).expect("rle push");
  decoder.finish(&mut out).expect("rle finish");
  out
}

/// Runs `app` with `cfg` until the client check finished.
async fn serve_one<C: hio_srv::Service<()> + 'static>(
  driver: &Rc<MockDriver>,
  cfg: SrvCfg,
  app: Router<(), C>,
  check: impl AsyncFnOnce(SocketAddr),
) {
  let (listener, addr) = listen(driver);
  let flag = ShutdownFlag::new();
  let task = spawn_local({
    let flag = flag.clone();
    async move {
      Server::with_listener(listener)
        .cfg(cfg.with_drain_timeout(Duration::from_millis(100)))
        .with_shutdown_flag(flag)
        .serve(app)
        .await
    }
  });
  check(addr).await;
  driver.inject_signal(SignalKind::Terminate);
  task.await.expect("server task").expect("serve");
}

#[test]
fn disabled_route_skips_compression() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let body = repeated(b'a', 4096);
    let app = Router::new()
      .get("/big", move || {
        let body = body.clone();
        async move { Response::text(StatusCode::OK, body) }
      })
      .layer(CompressLayer::with_cfg(CompressCfg::disabled()));
    serve_one(&driver, SrvCfg::new(), app, async |addr| {
      let mut client = connect(&driver, addr).await;
      client
        .send(b"GET /big HTTP/1.1\r\nHost: x\r\nAccept-Encoding: zstd, gzip\r\n\r\n")
        .await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200);
      assert_eq!(resp.header("content-encoding"), None);
      // A subtree that never negotiates also never varies on the field.
      assert_eq!(resp.header("vary"), None);
      assert_eq!(resp.body, repeated(b'a', 4096).into_bytes());
    })
    .await;
  });
}

#[test]
fn custom_stack_falls_back_without_dropping_the_body() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let cfg = CompressCfg::new().with_pref_li(RLE_PREF);
    let grow = incompressible(4096);
    let app = Router::new()
      // Below `min_len`, so the layer must hand the body back untouched.
      .get("/short", || async {
        Response::text(StatusCode::OK, repeated(b's', 100))
      })
      // Long enough to negotiate, but the coded form is three times larger.
      .get("/grow", move || {
        let grow = grow.clone();
        async move { Response::text(StatusCode::OK, grow) }
      })
      .layer(CompressLayer::with_stack(cfg, RLE, rle_stack()));
    serve_one(&driver, SrvCfg::new(), app, async |addr| {
      let mut client = connect(&driver, addr).await;

      client
        .send(b"GET /short HTTP/1.1\r\nHost: x\r\nAccept-Encoding: x-rle\r\n\r\n")
        .await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200);
      assert_eq!(resp.header("content-encoding"), None);
      assert_eq!(resp.header("content-length"), Some("100"));
      assert_eq!(resp.body, repeated(b's', 100).into_bytes());

      client
        .send(b"GET /grow HTTP/1.1\r\nHost: x\r\nAccept-Encoding: x-rle\r\n\r\n")
        .await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200);
      assert_eq!(resp.header("content-encoding"), None);
      assert_eq!(resp.header("content-length"), Some("4096"));
      assert_eq!(resp.body, incompressible(4096).into_bytes());
      // The route still negotiated, so the cache key keeps the field.
      assert!(
        resp
          .header("vary")
          .is_some_and(|vary| vary.to_ascii_lowercase().contains("accept-encoding"))
      );
    })
    .await;
  });
}

#[test]
fn custom_stack_stream_failure_keeps_the_stream() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let cfg = CompressCfg::new().with_pref_li(RLE_PREF);
    let outcome = Rc::new(Cell::new(None));
    let hook = Rc::clone(&outcome);
    let app = Router::new()
      .get("/stream", move || {
        let hook = Rc::clone(&hook);
        async move {
          let (tx, body) = StreamBody::channel(4);
          spawn_local(async move {
            let _ = tx.send(repeated(b'z', 2048).into_bytes()).await;
          })
          .detach();
          Response::stream(body).on_stream_done(move |done| hook.set(Some(done.outcome)))
        }
      })
      .layer(CompressLayer::with_stack(cfg, RLE, broken_stream_stack()));
    serve_one(&driver, SrvCfg::new(), app, async |addr| {
      let mut client = connect(&driver, addr).await;
      client
        .send(b"GET /stream HTTP/1.1\r\nHost: x\r\nAccept-Encoding: x-rle\r\n\r\n")
        .await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200);
      // The stack could not encode, so the body reaches the wire as identity
      // instead of being dropped with an `Aborted` completion.
      assert_eq!(resp.header("content-encoding"), None);
      assert_eq!(resp.body, repeated(b'z', 2048).into_bytes());
      for _ in 0..64 {
        if outcome.get().is_some() {
          break;
        }
        yield_now().await;
      }
      assert_eq!(outcome.get(), Some(StreamOutcome::Completed));
    })
    .await;
  });
}

#[test]
fn custom_stack_varies_when_the_client_declines_the_coding() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let cfg = CompressCfg::new().with_pref_li(RLE_PREF);
    let app = Router::new()
      .get("/big", || async {
        Response::text(StatusCode::OK, repeated(b'a', 4096))
      })
      .layer(CompressLayer::with_stack(cfg, RLE, rle_stack()));
    serve_one(&driver, SrvCfg::new(), app, async |addr| {
      let mut client = connect(&driver, addr).await;
      client
        .send(b"GET /big HTTP/1.1\r\nHost: x\r\nAccept-Encoding: gzip\r\n\r\n")
        .await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200);
      // The route only speaks `x-rle`, so this client receives identity ...
      assert_eq!(resp.header("content-encoding"), None);
      assert_eq!(resp.body, repeated(b'a', 4096).into_bytes());
      // ... but the selected representation still depends on the request field,
      // so a shared cache must key on `Accept-Encoding`.
      let vary = resp.header("vary").expect("negotiated response varies");
      assert!(vary.to_ascii_lowercase().contains("accept-encoding"));
    })
    .await;
  });
}

#[test]
fn custom_stack_encodes_buffered_and_streaming_bodies_once() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let cfg = CompressCfg::new().with_pref_li(RLE_PREF);
    let app = Router::new()
      .get("/buf", || async {
        Response::text(StatusCode::OK, repeated(b'a', 4096))
          .header("etag", "\"v1\"")
          .header("vary", "origin")
      })
      .get("/stream", || async {
        let (tx, body) = StreamBody::channel(4);
        spawn_local(async move {
          for byte in *b"bcd" {
            if tx.send(repeated(byte, 1024).into_bytes()).await.is_err() {
              return;
            }
          }
        })
        .detach();
        Response::stream(body)
      })
      .get("/defer", || async {
        let (tx, body) = StreamBody::channel(4);
        spawn_local(async move {
          tx.set_status(StatusCode::CREATED);
          tx.set_cookie("sid=abc");
          if tx.write_head().await.is_err() {
            return;
          }
          let _ = tx.send(repeated(b'e', 2048).into_bytes()).await;
        })
        .detach();
        Response::stream_deferred(body)
      })
      .layer(CompressLayer::with_stack(cfg, RLE, rle_stack()));
    serve_one(&driver, SrvCfg::new(), app, async |addr| {
      let mut client = connect(&driver, addr).await;

      client
        .send(b"GET /buf HTTP/1.1\r\nHost: x\r\nAccept-Encoding: x-rle\r\n\r\n")
        .await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200);
      assert_eq!(resp.header("content-encoding"), Some("x-rle"));
      assert_eq!(resp.header("etag"), Some("W/\"v1\""));
      let vary = resp.header("vary").expect("vary");
      assert!(vary.to_ascii_lowercase().contains("origin"));
      assert!(vary.to_ascii_lowercase().contains("accept-encoding"));
      assert_eq!(decode_rle(&resp.body), repeated(b'a', 4096).into_bytes());

      client
        .send(b"GET /stream HTTP/1.1\r\nHost: x\r\nAccept-Encoding: x-rle\r\n\r\n")
        .await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200);
      assert_eq!(resp.header("content-encoding"), Some("x-rle"));
      let mut expected = Vec::new();
      for byte in *b"bcd" {
        expected.extend(repeated(byte, 1024).into_bytes());
      }
      assert_eq!(decode_rle(&resp.body), expected);

      client
        .send(b"GET /defer HTTP/1.1\r\nHost: x\r\nAccept-Encoding: x-rle\r\n\r\n")
        .await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 201);
      assert_eq!(resp.header("set-cookie"), Some("sid=abc"));
      // A deferred head stays mutable, so the custom coding never applies and
      // the body reaches the wire as plain identity.
      assert_eq!(resp.header("content-encoding"), None);
      assert_eq!(resp.header("vary"), None);
      assert_eq!(resp.body, repeated(b'e', 2048).into_bytes());
    })
    .await;
  });
}

#[test]
fn deferred_stream_keeps_every_chunk_as_identity() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let cfg = CompressCfg::new().with_pref_li(RLE_PREF);
    let app = Router::new()
      // Dropping the last sender releases the head without an explicit call.
      .get("/drop", || async {
        let (tx, body) = StreamBody::channel(4);
        spawn_local(async move {
          let _ = tx.send(repeated(b'p', 1024).into_bytes()).await;
        })
        .detach();
        Response::stream_deferred(body)
      })
      // The producer releases the head and drops at once.
      .get("/release", || async {
        let (tx, body) = StreamBody::channel(4);
        spawn_local(async move {
          let _ = tx.send(repeated(b'q', 1024).into_bytes()).await;
          let _ = tx.write_head().await;
        })
        .detach();
        Response::stream_deferred(body)
      })
      .layer(CompressLayer::with_stack(cfg, RLE, rle_stack()));
    serve_one(&driver, SrvCfg::new(), app, async |addr| {
      let mut client = connect(&driver, addr).await;
      for (path, byte) in [("/drop", b'p'), ("/release", b'q')] {
        let req = format!("GET {path} HTTP/1.1\r\nHost: x\r\nAccept-Encoding: x-rle\r\n\r\n");
        client.send(req.as_bytes()).await;
        let resp = client.recv_response().await;
        assert_eq!(resp.status, 200);
        assert_eq!(resp.header("content-encoding"), None);
        // The collapsed short stream carries an exact length and no chunk is
        // lost between the producer and the wire.
        assert_eq!(resp.header("content-length"), Some("1024"));
        assert_eq!(resp.body, repeated(byte, 1024).into_bytes());
      }
    })
    .await;
  });
}

#[test]
fn deferred_stream_skips_compression_for_late_headers() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let cfg = CompressCfg::new().with_pref_li(RLE_PREF);
    let app = Router::new()
      .get("/no-content", || async {
        let (tx, body) = StreamBody::channel(4);
        spawn_local(async move {
          tx.set_status(StatusCode::NO_CONTENT);
          if tx.write_head().await.is_err() {
            return;
          }
          let _ = tx.send(repeated(b'x', 512).into_bytes()).await;
        })
        .detach();
        Response::stream_deferred(body)
      })
      .get("/image", || async {
        let (tx, body) = StreamBody::channel(4);
        spawn_local(async move {
          tx.header("content-type", "image/png");
          if tx.write_head().await.is_err() {
            return;
          }
          let _ = tx.send(vec![1_u8, 2, 3, 4]).await;
        })
        .detach();
        Response::stream_deferred(body)
      })
      .layer(CompressLayer::with_stack(cfg, RLE, rle_stack()));
    serve_one(&driver, SrvCfg::new(), app, async |addr| {
      let mut client = connect(&driver, addr).await;

      client
        .send(b"GET /no-content HTTP/1.1\r\nHost: x\r\nAccept-Encoding: x-rle\r\n\r\n")
        .await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 204);
      assert_eq!(resp.header("content-encoding"), None);

      client
        .send(b"GET /image HTTP/1.1\r\nHost: x\r\nAccept-Encoding: x-rle\r\n\r\n")
        .await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200);
      assert_eq!(resp.header("content-type"), Some("image/png"));
      assert_eq!(resp.header("content-encoding"), None);
      assert_eq!(resp.body, vec![1, 2, 3, 4]);
    })
    .await;
  });
}

#[test]
fn custom_stream_releases_inner_rx_on_client_abort() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let closed = Rc::new(Cell::new(false));
    let closed_for_app = Rc::clone(&closed);
    let cfg = CompressCfg::new().with_pref_li(RLE_PREF);
    let app = Router::new()
      .get("/stream", move || {
        let closed = Rc::clone(&closed_for_app);
        async move {
          let (tx, body) = StreamBody::channel(4);
          spawn_local(async move {
            while tx.send(vec![b'z'; 4096]).await.is_ok() {}
            // The forwarder dropped the inner receiver, so `closed` resolves
            // without waiting for another send.
            tx.closed().await;
            closed.set(true);
          })
          .detach();
          Response::stream(body)
        }
      })
      .layer(CompressLayer::with_stack(cfg, RLE, rle_stack()));
    let task = spawn_local({
      let flag = flag.clone();
      async move {
        Server::with_listener(listener)
          .with_shutdown_flag(flag)
          .serve(app)
          .await
      }
    });

    let mut client = connect(&driver, addr).await;
    client
      .send(b"GET /stream HTTP/1.1\r\nHost: x\r\nAccept-Encoding: x-rle\r\n\r\n")
      .await;
    let _ = client.recv_head().await;
    drop(client);

    for _ in 0..20_000 {
      if closed.get() {
        break;
      }
      yield_now().await;
    }
    assert!(closed.get(), "producer saw the closed stream");

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[test]
fn nested_layer_keeps_the_inner_min_len() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let inner = Router::new()
      .get("/small", || async {
        Response::text(StatusCode::OK, repeated(b'a', 256))
      })
      .layer(CompressLayer::with_cfg(CompressCfg::new().with_min_len(64)));
    // The outer threshold is far above the body size; the nested layer wins.
    let app = Router::new()
      .nest("/api", inner)
      .layer(CompressLayer::with_cfg(
        CompressCfg::new().with_min_len(8192),
      ));
    serve_one(&driver, SrvCfg::new(), app, async |addr| {
      let mut client = connect(&driver, addr).await;
      client
        .send(b"GET /api/small HTTP/1.1\r\nHost: x\r\nAccept-Encoding: zstd\r\n\r\n")
        .await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200);
      assert_eq!(resp.header("content-encoding"), Some("zstd"));
    })
    .await;
  });
}

#[test]
fn custom_stack_requires_the_client_to_accept_it() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let cfg = CompressCfg::new().with_pref_li(RLE_PREF);
    let app = Router::new()
      .get("/buf", || async {
        Response::text(StatusCode::OK, repeated(b'a', 4096))
      })
      .layer(CompressLayer::with_stack(cfg, RLE, rle_stack()));
    serve_one(&driver, SrvCfg::new(), app, async |addr| {
      let mut client = connect(&driver, addr).await;
      client
        .send(b"GET /buf HTTP/1.1\r\nHost: x\r\nAccept-Encoding: gzip\r\n\r\n")
        .await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200);
      assert_eq!(resp.header("content-encoding"), None);
      assert_eq!(resp.body, repeated(b'a', 4096).into_bytes());
    })
    .await;
  });
}

#[test]
fn custom_stream_counts_the_wire_bytes() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let cfg = CompressCfg::new().with_pref_li(RLE_PREF);
    let byte_cnt = Rc::new(Cell::new(0_u64));
    let hook_cnt = Rc::clone(&byte_cnt);
    let app = Router::new()
      .get("/stream", move || {
        let hook_cnt = Rc::clone(&hook_cnt);
        async move {
          let (tx, body) = StreamBody::channel(4);
          spawn_local(async move {
            let _ = tx.send(repeated(b'a', 4096).into_bytes()).await;
          })
          .detach();
          Response::stream(body).on_stream_done(move |done| hook_cnt.set(done.byte_cnt))
        }
      })
      .layer(CompressLayer::with_stack(cfg, RLE, rle_stack()));
    serve_one(&driver, SrvCfg::new(), app, async |addr| {
      let mut client = connect(&driver, addr).await;
      client
        .send(b"GET /stream HTTP/1.1\r\nHost: x\r\nAccept-Encoding: x-rle\r\n\r\n")
        .await;
      let resp = client.recv_response().await;
      assert_eq!(resp.header("content-encoding"), Some("x-rle"));
      assert_eq!(decode_rle(&resp.body), repeated(b'a', 4096).into_bytes());
      for _ in 0..64 {
        if byte_cnt.get() != 0 {
          break;
        }
        yield_now().await;
      }
      assert_eq!(byte_cnt.get(), resp.body.len() as u64);
    })
    .await;
  });
}

#[test]
fn custom_layer_reaches_a_nested_router() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let cfg = CompressCfg::new().with_pref_li(RLE_PREF);
    let app = Router::new()
      .nest(
        "/api",
        Router::new().get("/buf", |_ctx: Ctx<()>| async {
          Response::text(StatusCode::OK, repeated(b'z', 1024))
        }),
      )
      .layer(CompressLayer::with_stack(cfg, RLE, rle_stack()));
    serve_one(&driver, SrvCfg::new(), app, async |addr| {
      let mut client = connect(&driver, addr).await;
      client
        .send(b"GET /api/buf HTTP/1.1\r\nHost: x\r\nAccept-Encoding: x-rle\r\n\r\n")
        .await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200);
      assert_eq!(resp.header("content-encoding"), Some("x-rle"));
      assert_eq!(decode_rle(&resp.body), repeated(b'z', 1024).into_bytes());
    })
    .await;
  });
}
