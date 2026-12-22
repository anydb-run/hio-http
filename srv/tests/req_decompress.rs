//! Request-body `Content-Encoding` decoding on the HTTP/1.1 path.
//!
//! The request bodies are encoded with the same `hio_compress` codecs the
//! server decodes with, so every assertion checks the plaintext a handler sees
//! on `Ctx::body()`.

#![cfg(feature = "compress")]

use core::time::Duration;
use std::{net::SocketAddr, rc::Rc};

use hio_compress::{BuiltinCodec, Encoding, OneShotEncoder};
use hio_exec::{Executor, spawn_local};
use hio_http_base::vocab::StatusCode;
use hio_mock::MockDriver;
use hio_signal::ShutdownFlag;
use hio_srv::{CompressCfg, Ctx, Response, Router, Server, Service, SrvCfg};
use hio_test_http::{connect, listen};
use hio_trait::{DriverCfg, SignalKind};

/// Plaintext every encoded body carries.
const PLAIN: &[u8] = b"hio request body decompression payload";

/// Encodes `src` with one built-in coding.
fn encode(encoding: Encoding, src: &[u8]) -> Vec<u8> {
  let mut encoder = BuiltinCodec::for_encoding(encoding)
    .expect("built-in codec")
    .one_shot()
    .expect("one-shot encoder");
  let mut out = Vec::new();
  encoder.compress_into(src, &mut out).expect("encode");
  out
}

/// Answers with the body it received.
async fn echo(ctx: Ctx<()>) -> Response {
  Response::from_vec(StatusCode::OK, ctx.body().to_vec())
}

/// An echo app.
fn app() -> Router<(), impl Service<()>> {
  Router::new().post("/echo", echo)
}

/// Runs `app` with `cfg` until the request finished.
async fn serve_one<C: Service<()> + 'static>(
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

/// Builds a fixed-length POST carrying `body` under `coding`.
fn post(coding: &str, body: &[u8]) -> Vec<u8> {
  let mut req = format!(
    "POST /echo HTTP/1.1\r\nHost: x\r\nContent-Encoding: {coding}\r\nContent-Length: {}\r\n\r\n",
    body.len()
  )
  .into_bytes();
  req.extend_from_slice(body);
  req
}

#[test]
fn h1_decodes_every_supported_coding() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    serve_one(&driver, SrvCfg::new(), app(), async |addr| {
      let mut client = connect(&driver, addr).await;
      for coding in ["gzip", "zstd", "br", "gzip, zstd", "identity"] {
        let body = match coding {
          "identity" => PLAIN.to_vec(),
          "gzip" => encode(Encoding::Gzip, PLAIN),
          "zstd" => encode(Encoding::Zstd, PLAIN),
          "br" => encode(Encoding::Br, PLAIN),
          // `gzip, zstd` is applied left to right, so encode gzip then zstd.
          _ => encode(Encoding::Zstd, &encode(Encoding::Gzip, PLAIN)),
        };
        client.send(&post(coding, &body)).await;
        let resp = client.recv_response().await;
        assert_eq!(resp.status, 200, "coding {coding}");
        assert_eq!(resp.body, PLAIN, "coding {coding}");
      }
    })
    .await;
  });
}

#[test]
fn h1_decodes_a_chunked_encoded_body() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    serve_one(&driver, SrvCfg::new(), app(), async |addr| {
      let mut client = connect(&driver, addr).await;
      let body = encode(Encoding::Gzip, PLAIN);
      let mut req =
        b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Encoding: gzip\r\nTransfer-Encoding: chunked\r\n\r\n"
          .to_vec();
      req.extend_from_slice(format!("{:x}\r\n", body.len()).as_bytes());
      req.extend_from_slice(&body);
      req.extend_from_slice(b"\r\n0\r\n\r\n");
      client.send(&req).await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200);
      assert_eq!(resp.body, PLAIN);
    })
    .await;
  });
}

#[test]
fn h1_rejects_unknown_and_over_nested_codings() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let cases: [(&str, &[u8]); 2] = [("x-evil", PLAIN), ("gzip, zstd, gzip", PLAIN)];
    serve_one(&driver, SrvCfg::new(), app(), async |addr| {
      for (coding, body) in cases {
        let mut client = connect(&driver, addr).await;
        client.send(&post(coding, body)).await;
        let resp = client.recv_response().await;
        assert_eq!(resp.status, 415, "coding {coding}");
        // The body was already consumed, so the connection cannot resynchronise.
        assert_eq!(resp.header("connection"), Some("close"));
      }
    })
    .await;
  });
}

#[test]
fn h1_rejects_a_decompression_bomb() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    // One MiB of zeros compresses to a few dozen bytes; the decoder must stop
    // at the configured output cap without materialising the expansion.
    let bomb = encode(Encoding::Zstd, &vec![0_u8; 1 << 20]);
    let cfg = SrvCfg::new().with_max_body_len(4096);
    serve_one(&driver, cfg, app(), async |addr| {
      let mut client = connect(&driver, addr).await;
      client.send(&post("zstd", &bomb)).await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 413);
      assert_eq!(resp.header("connection"), Some("close"));
    })
    .await;
  });
}

#[test]
fn h1_rejects_a_corrupt_frame() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let full = encode(Encoding::Gzip, PLAIN);
    serve_one(&driver, SrvCfg::new(), app(), async |addr| {
      let mut client = connect(&driver, addr).await;
      client.send(&post("gzip", &full[..full.len() / 2])).await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 400);
      assert_eq!(resp.header("connection"), Some("close"));
    })
    .await;
  });
}

#[test]
fn h1_keeps_the_raw_body_when_decoding_is_disabled() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let body = encode(Encoding::Gzip, PLAIN);
    let cfg = SrvCfg::new().with_compress(CompressCfg::new().with_req_decompress(false));
    serve_one(&driver, cfg, app(), async |addr| {
      let mut client = connect(&driver, addr).await;
      client.send(&post("gzip", &body)).await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200);
      assert_eq!(resp.body, body);
    })
    .await;
  });
}

#[cfg(feature = "h2")]
mod h2 {
  use core::net::Ipv4Addr;
  use std::{net::SocketAddr, rc::Rc};

  use hio_buf::LocalBuf;
  use hio_compress::{BuiltinCodec, Encoding, OneShotEncoder};
  use hio_exec::{Executor, spawn_local};
  use hio_http_base::vocab;
  use hio_mock::MockDriver;
  use hio_net::NetCore;
  use hio_req::{H2Conn, H2Stream, HeaderRef};
  use hio_srv::{CompressCfg, Ctx, Response, Router, Server, SrvCfg};
  use hio_tcp::{OwnedReadHalf, OwnedWriteHalf, TcpListener, TcpStream};
  use hio_trait::DriverCfg;

  use super::PLAIN;

  /// Split plain transport the HTTP/2 client drives.
  type OwnedConn = (OwnedReadHalf<MockDriver>, OwnedWriteHalf<MockDriver>);

  /// Encodes `src` with one built-in coding.
  fn encode(encoding: Encoding, src: &[u8]) -> Vec<u8> {
    let mut encoder = BuiltinCodec::for_encoding(encoding)
      .expect("built-in codec")
      .one_shot()
      .expect("one-shot encoder");
    let mut out = Vec::new();
    encoder.compress_into(src, &mut out).expect("encode");
    out
  }

  /// Answers with the body it received.
  async fn echo(ctx: Ctx<()>) -> Response {
    Response::from_vec(vocab::StatusCode::OK, ctx.body().to_vec())
  }

  /// Binds a loopback listener on the mock core.
  async fn bind(core: &NetCore<MockDriver>) -> (TcpListener<MockDriver>, SocketAddr) {
    let listener =
      TcpListener::bind(core.clone(), SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).expect("bind");
    let addr = listener.local_addr().expect("listener address");
    (listener, addr)
  }

  /// Opens one HTTP/2 client connection.
  async fn h2_conn(core: &NetCore<MockDriver>, addr: SocketAddr) -> Rc<H2Conn<OwnedConn>> {
    let tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("h2 connect");
    let (rx, tx) = tcp.into_split();
    Rc::new(H2Conn::new((rx, tx)).expect("h2 client"))
  }

  /// The four mandatory request pseudo-headers.
  fn req_head<'a>(method: &'a str, path: &'a str) -> [HeaderRef<'a>; 4] {
    [
      HeaderRef {
        name: ":method",
        val: method,
      },
      HeaderRef {
        name: ":scheme",
        val: "http",
      },
      HeaderRef {
        name: ":path",
        val: path,
      },
      HeaderRef {
        name: ":authority",
        val: "localhost",
      },
    ]
  }

  /// Drains one response body.
  async fn read_body(stream: &mut H2Stream) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(chunk) = stream.next_chunk().await.expect("body chunk") {
      out.extend_from_slice(&chunk);
    }
    out
  }

  #[test]
  fn h2_decodes_a_compressed_body_and_keeps_the_connection() {
    let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
    let exec = Executor::with_driver_clock(Rc::clone(&driver));
    exec.block_on(async move {
      let core = NetCore::new(Rc::clone(&driver));
      let (listener, addr) = bind(&core).await;
      let app: Router<(), _> = Router::new().post("/echo", echo);
      let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

      let conn = h2_conn(&core, addr).await;
      let body = encode(Encoding::Zstd, PLAIN);
      let len_text = body.len().to_string();
      let headers = [
        req_head("POST", "/echo")[0],
        req_head("POST", "/echo")[1],
        req_head("POST", "/echo")[2],
        req_head("POST", "/echo")[3],
        HeaderRef {
          name: "content-encoding",
          val: "zstd",
        },
        HeaderRef {
          name: "content-length",
          val: &len_text,
        },
      ];
      let mut stream = conn.start_request(&headers, false).await.expect("stream");
      stream
        .send_data(LocalBuf::from_vec(body), true)
        .await
        .expect("body");
      let head = stream.recv_head().await.expect("head");
      assert_eq!(head.status(), 200);
      assert_eq!(read_body(&mut stream).await, PLAIN);

      // A rejected coding answers on its own stream and leaves the connection
      // usable for the next one.
      let bad = [
        req_head("POST", "/echo")[0],
        req_head("POST", "/echo")[1],
        req_head("POST", "/echo")[2],
        req_head("POST", "/echo")[3],
        HeaderRef {
          name: "content-encoding",
          val: "x-evil",
        },
        HeaderRef {
          name: "content-length",
          val: "1",
        },
      ];
      let mut stream = conn.start_request(&bad, false).await.expect("bad stream");
      stream
        .send_data(LocalBuf::from_vec(vec![0_u8]), true)
        .await
        .expect("bad body");
      let head = stream.recv_head().await.expect("bad head");
      assert_eq!(head.status(), 415);
      assert!(conn.is_usable());

      let mut stream = conn
        .start_request(&req_head("POST", "/echo"), true)
        .await
        .expect("after bad");
      let head = stream.recv_head().await.expect("after bad head");
      assert_eq!(head.status(), 200);
    });
  }
  /// Sends one POST with the repeated `Content-Encoding` fields and returns the
  /// status and the body the handler echoed.
  async fn post_encoded(
    conn: &Rc<H2Conn<OwnedConn>>,
    coding_li: &[&str],
    body: Vec<u8>,
  ) -> (u16, Vec<u8>) {
    let len_text = body.len().to_string();
    let mut headers = req_head("POST", "/echo").to_vec();
    for &coding in coding_li {
      headers.push(HeaderRef {
        name: "content-encoding",
        val: coding,
      });
    }
    headers.push(HeaderRef {
      name: "content-length",
      val: &len_text,
    });
    let mut stream = conn.start_request(&headers, false).await.expect("stream");
    stream
      .send_data(LocalBuf::from_vec(body), true)
      .await
      .expect("body");
    let head = stream.recv_head().await.expect("head");
    let status = head.status();
    (status, read_body(&mut stream).await)
  }

  /// Sends one POST without a body and returns its status.
  async fn post_empty(conn: &Rc<H2Conn<OwnedConn>>) -> u16 {
    let mut stream = conn
      .start_request(&req_head("POST", "/echo"), true)
      .await
      .expect("empty stream");
    stream.recv_head().await.expect("empty head").status()
  }

  #[test]
  fn h2_decodes_every_coding_and_repeated_fields() {
    let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
    let exec = Executor::with_driver_clock(Rc::clone(&driver));
    exec.block_on(async move {
      let core = NetCore::new(Rc::clone(&driver));
      let (listener, addr) = bind(&core).await;
      let app: Router<(), _> = Router::new().post("/echo", echo);
      let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

      let conn = h2_conn(&core, addr).await;
      // One layer per supported coding.
      for (coding, body) in [
        ("gzip", encode(Encoding::Gzip, PLAIN)),
        ("br", encode(Encoding::Br, PLAIN)),
        ("zstd", encode(Encoding::Zstd, PLAIN)),
      ] {
        let (status, echoed) = post_encoded(&conn, &[coding], body).await;
        assert_eq!(status, 200, "coding {coding}");
        assert_eq!(echoed, PLAIN, "coding {coding}");
      }

      // `gzip, zstd` is applied left to right, so it is encoded gzip then zstd
      // and must be decoded in reverse.
      let layered = encode(Encoding::Zstd, &encode(Encoding::Gzip, PLAIN));
      let (status, echoed) = post_encoded(&conn, &["gzip, zstd"], layered.clone()).await;
      assert_eq!(status, 200);
      assert_eq!(echoed, PLAIN);

      // Repeated fields form the same two-layer chain in wire order.
      let (status, echoed) = post_encoded(&conn, &["gzip", "zstd"], layered).await;
      assert_eq!(status, 200);
      assert_eq!(echoed, PLAIN);

      // `identity` costs nothing.
      let (status, echoed) = post_encoded(&conn, &["identity"], PLAIN.to_vec()).await;
      assert_eq!(status, 200);
      assert_eq!(echoed, PLAIN);
    });
  }

  #[test]
  fn h2_rejects_unknown_and_over_nested_codings_and_keeps_serving() {
    let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
    let exec = Executor::with_driver_clock(Rc::clone(&driver));
    exec.block_on(async move {
      let core = NetCore::new(Rc::clone(&driver));
      let (listener, addr) = bind(&core).await;
      let app: Router<(), _> = Router::new().post("/echo", echo);
      let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

      let conn = h2_conn(&core, addr).await;
      for coding_li in [vec!["x-evil"], vec!["gzip", "zstd", "gzip"]] {
        let (status, _) = post_encoded(&conn, &coding_li, PLAIN.to_vec()).await;
        assert_eq!(status, 415, "codings {coding_li:?}");
        assert!(conn.is_usable(), "codings {coding_li:?}");
      }
      assert_eq!(post_empty(&conn).await, 200);
    });
  }

  #[test]
  fn h2_rejects_a_decompression_bomb_and_keeps_serving() {
    let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
    let exec = Executor::with_driver_clock(Rc::clone(&driver));
    exec.block_on(async move {
      let core = NetCore::new(Rc::clone(&driver));
      let (listener, addr) = bind(&core).await;
      let app: Router<(), _> = Router::new().post("/echo", echo);
      let cfg = SrvCfg::new().with_max_body_len(4096);
      let _server =
        spawn_local(async move { Server::with_listener(listener).cfg(cfg).serve(app).await });

      let conn = h2_conn(&core, addr).await;
      // One MiB of zeros compresses to a few dozen bytes, so only the decoded
      // size can trip the cap.
      let bomb = encode(Encoding::Zstd, &vec![0_u8; 1 << 20]);
      let (status, _) = post_encoded(&conn, &["zstd"], bomb).await;
      assert_eq!(status, 413);
      assert!(conn.is_usable());
      assert_eq!(post_empty(&conn).await, 200);
    });
  }

  #[test]
  fn h2_rejects_a_corrupt_frame_and_keeps_serving() {
    let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
    let exec = Executor::with_driver_clock(Rc::clone(&driver));
    exec.block_on(async move {
      let core = NetCore::new(Rc::clone(&driver));
      let (listener, addr) = bind(&core).await;
      let app: Router<(), _> = Router::new().post("/echo", echo);
      let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

      let conn = h2_conn(&core, addr).await;
      let full = encode(Encoding::Gzip, PLAIN);
      let (status, _) = post_encoded(&conn, &["gzip"], full[..full.len() / 2].to_vec()).await;
      assert_eq!(status, 400);
      assert!(conn.is_usable());
      assert_eq!(post_empty(&conn).await, 200);
    });
  }

  #[test]
  fn h2_keeps_the_raw_body_when_decoding_is_disabled() {
    let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
    let exec = Executor::with_driver_clock(Rc::clone(&driver));
    exec.block_on(async move {
      let core = NetCore::new(Rc::clone(&driver));
      let (listener, addr) = bind(&core).await;
      let app: Router<(), _> = Router::new().post("/echo", echo);
      let cfg = SrvCfg::new().with_compress(CompressCfg::new().with_req_decompress(false));
      let _server =
        spawn_local(async move { Server::with_listener(listener).cfg(cfg).serve(app).await });

      let conn = h2_conn(&core, addr).await;
      let body = encode(Encoding::Gzip, PLAIN);
      let (status, echoed) = post_encoded(&conn, &["gzip"], body.clone()).await;
      assert_eq!(status, 200);
      assert_eq!(echoed, body);
    });
  }
}
