//! HTTP/1.1 response compression: negotiation, fallback, deferred collapse and
//! streaming flush.
//!
//! The body decoders come from `hio_compress`, the same crate the server writes
//! with, so every assertion checks the wire form a client would decode.

#![cfg(feature = "compress")]

use core::time::Duration;
use std::{net::SocketAddr, rc::Rc, str::from_utf8};

use hio_buf::{LocalBufMut, WriteRentExt};
use hio_compress::{BuiltinCodec, DecodeLimit, Encoding, StreamDecoder};
use hio_exec::{Executor, spawn_local, timeout};
use hio_http_base::vocab::StatusCode;
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_signal::ShutdownFlag;
use hio_srv::{CompressCfg, CompressLayer, Response, Router, Server, SrvCfg, StreamBody};
use hio_sync::Notify;
use hio_tcp::TcpStream;
use hio_test_http::{connect, listen};
use hio_trait::{AsyncReadRent, DriverCfg, SignalKind};

#[path = "support/negotiation.rs"]
mod negotiation;

/// Body that is long enough to pass the default threshold and compress well.
const BIG: &str = "abcdefghijklmnopqrstuvwxyz0123456789abcdefghijklmnopqrstuvwxyz0123456789";

/// Repeats [`BIG`] to a multi-kilobyte payload.
fn big_body() -> String {
  BIG.repeat(1024)
}

/// Decodes one body with the coding named on the wire.
fn decode(encoding: &str, body: &[u8]) -> Vec<u8> {
  let encoding = Encoding::from_token(encoding.as_bytes()).expect("known coding");
  let mut decoder = BuiltinCodec::for_encoding(encoding)
    .expect("built-in codec")
    .decoder(DecodeLimit::new())
    .expect("decoder");
  let mut out = Vec::new();
  decoder.push(body, &mut out).expect("decode");
  decoder.finish(&mut out).expect("decode end");
  out
}

/// Runs `app` with `cfg` until one request finished.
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
fn h1_and_route_layer_negotiate_all_field_lines() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let handler = || async { Response::text(StatusCode::OK, negotiation::plain()) };
    let layered = Router::new()
      .get("/big", handler)
      .layer(CompressLayer::new());
    let app = Router::new().get("/big", handler).nest("/api", layered);
    serve_one(&driver, SrvCfg::new(), app, async |addr| {
      let mut client = connect(&driver, addr).await;
      for path in ["/big", "/api/big"] {
        for &(value_li, expected) in negotiation::CASE_LI {
          let field = value_li.join("\r\nAccept-Encoding: ");
          let req = format!("GET {path} HTTP/1.1\r\nHost: x\r\nAccept-Encoding: {field}\r\n\r\n");
          client.send(req.as_bytes()).await;
          let resp = client.recv_response().await;
          assert_eq!(resp.status, 200);
          assert_eq!(resp.header("content-encoding"), expected);
          negotiation::check_body(expected, &resp.body);
        }
      }
    })
    .await;
  });
}

#[test]
fn h1_compresses_by_preference_and_weakens_etag() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let app = Router::new().get("/big", || async {
      Response::text(StatusCode::OK, BIG.repeat(1024))
        .header("content-type", "text/plain")
        .header("etag", "\"v1\"")
    });
    serve_one(&driver, SrvCfg::new(), app, async |addr| {
      let mut client = connect(&driver, addr).await;
      client
        .send(b"GET /big HTTP/1.1\r\nHost: x\r\nAccept-Encoding: gzip, deflate, br, zstd\r\n\r\n")
        .await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200);
      assert_eq!(resp.header("content-encoding"), Some("zstd"));
      assert!(
        resp
          .header("vary")
          .is_some_and(|vary| vary.to_ascii_lowercase().contains("accept-encoding"))
      );
      assert_eq!(resp.header("etag"), Some("W/\"v1\""));
      assert_eq!(
        resp.header("content-length").map(str::parse::<usize>),
        Some(Ok(resp.body.len()))
      );
      assert_eq!(decode("zstd", &resp.body), big_body().into_bytes());
    })
    .await;
  });
}

#[test]
fn h1_vary_tracks_negotiation_not_the_request() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let app = Router::new()
      .get("/big", || async {
        Response::text(StatusCode::OK, BIG.repeat(1024)).header("content-type", "text/plain")
      })
      .get("/small", || async {
        Response::text(StatusCode::OK, "small body")
      });
    serve_one(&driver, SrvCfg::new(), app, async |addr| {
      let mut client = connect(&driver, addr).await;

      // The client offered no coding, so the big body stays plain, but the
      // response is codable and a shared cache must still key on the field.
      client.send(b"GET /big HTTP/1.1\r\nHost: x\r\n\r\n").await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200);
      assert_eq!(resp.header("content-encoding"), None);
      assert!(
        resp
          .header("vary")
          .is_some_and(|vary| vary.to_ascii_lowercase().contains("accept-encoding")),
        "a codable response varies on accept-encoding"
      );

      // A body below the threshold is never negotiated, so it emits no `Vary`.
      client
        .send(b"GET /small HTTP/1.1\r\nHost: x\r\nAccept-Encoding: zstd\r\n\r\n")
        .await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200);
      assert_eq!(resp.header("content-encoding"), None);
      assert_eq!(resp.header("vary"), None);
      assert_eq!(resp.body.as_slice(), b"small body");
    })
    .await;
  });
}

#[test]
fn h1_respects_min_len_and_no_compress() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let app = Router::new()
      .get("/small", || async {
        Response::text(StatusCode::OK, "small body")
      })
      .get("/skip", || async {
        Response::text(StatusCode::OK, BIG.repeat(1024))
          .header("content-type", "text/plain")
          .no_compress()
      })
      .get("/png", || async {
        Response::text(StatusCode::OK, BIG.repeat(1024)).header("content-type", "image/png")
      });
    let cfg = SrvCfg::new().with_compress(CompressCfg::new().with_min_len(64 * 1024));
    serve_one(&driver, cfg, app, async |addr| {
      let mut client = connect(&driver, addr).await;
      for path in ["/small", "/skip", "/png"] {
        let req = format!("GET {path} HTTP/1.1\r\nHost: x\r\nAccept-Encoding: zstd\r\n\r\n");
        client.send(req.as_bytes()).await;
        let resp = client.recv_response().await;
        assert_eq!(resp.status, 200, "{path}");
        assert_eq!(resp.header("content-encoding"), None, "{path}");
      }
    })
    .await;
  });
}

#[test]
fn h1_deferred_short_stream_collapses_to_content_length() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let app = Router::new().get("/deferred", || async {
      let (tx, body) = StreamBody::channel(8);
      spawn_local(async move {
        let _ = tx.send(BIG.repeat(512).into_bytes()).await;
        let _ = tx.send(BIG.repeat(512).into_bytes()).await;
      })
      .detach();
      Response::stream_deferred(body)
    });
    serve_one(&driver, SrvCfg::new(), app, async |addr| {
      let mut client = connect(&driver, addr).await;
      client
        .send(b"GET /deferred HTTP/1.1\r\nHost: x\r\nAccept-Encoding: zstd\r\n\r\n")
        .await;
      let resp = client.recv_response().await;
      assert_eq!(resp.status, 200);
      assert_eq!(resp.header("transfer-encoding"), None);
      assert_eq!(resp.header("content-encoding"), Some("zstd"));
      assert_eq!(
        resp.header("content-length").map(str::parse::<usize>),
        Some(Ok(resp.body.len()))
      );
      assert_eq!(decode("zstd", &resp.body), big_body().into_bytes());
    })
    .await;
  });
}

#[test]
fn h1_streaming_flushes_before_the_sender_closes() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let release = Rc::new(Notify::new());
    let app = Router::new().get("/live", {
      let release = Rc::clone(&release);
      move || {
        let release = Rc::clone(&release);
        async move {
          let (tx, body) = StreamBody::channel(8);
          spawn_local(async move {
            let _ = tx.send(BIG.repeat(16).into_bytes()).await;
            release.notified().await;
            let _ = tx.send(BIG.repeat(16).into_bytes()).await;
          })
          .detach();
          Response::stream(body)
        }
      }
    });
    serve_one(&driver, SrvCfg::new(), app, async |addr| {
      let mut io = TcpStream::connect(NetCore::new(Rc::clone(&driver)), addr)
        .await
        .expect("connect");
      let (res, _) = io
        .write_all(
          b"GET /live HTTP/1.1\r\nHost: x\r\nAccept-Encoding: zstd\r\nConnection: close\r\n\r\n"
            .to_vec(),
        )
        .await;
      res.expect("request write");

      let mut seen = Vec::new();
      let head_end = loop {
        if let Some(end) = seen.windows(4).position(|window| window == b"\r\n\r\n") {
          break end + 4;
        }
        read_more(&mut io, &mut seen).await;
      };
      while seen.len() == head_end {
        assert!(
          read_more(&mut io, &mut seen).await,
          "a compressed chunk must reach the client while the sender is open"
        );
      }
      assert!(
        String::from_utf8_lossy(&seen[..head_end])
          .to_ascii_lowercase()
          .contains("content-encoding: zstd"),
        "head announces zstd"
      );

      release.notify_one();
      while !seen.windows(5).any(|window| window == b"0\r\n\r\n") {
        if !read_more(&mut io, &mut seen).await {
          break;
        }
      }

      let (_, body) = seen.split_at(head_end);
      let compressed = parse_chunked(body);
      assert_eq!(decode("zstd", &compressed), BIG.repeat(32).into_bytes());
    })
    .await;
  });
}

/// Reads once into `seen`, returning `false` on end of input.
async fn read_more<I: AsyncReadRent>(io: &mut I, seen: &mut Vec<u8>) -> bool {
  let buf = LocalBufMut::with_cap(8192);
  let (res, buf) = timeout(Duration::from_secs(2), io.read(buf))
    .await
    .expect("read deadline");
  let cnt = res.expect("read");
  seen.extend_from_slice(&buf.as_slice()[..cnt]);
  cnt != 0
}

/// Decodes a complete chunked body.
fn parse_chunked(mut src: &[u8]) -> Vec<u8> {
  let mut out = Vec::new();
  loop {
    let line_end = src
      .windows(2)
      .position(|window| window == b"\r\n")
      .expect("chunk size line");
    let size = usize::from_str_radix(from_utf8(&src[..line_end]).unwrap().trim(), 16)
      .expect("hex chunk size");
    src = &src[line_end + 2..];
    if size == 0 {
      return out;
    }
    out.extend_from_slice(&src[..size]);
    src = &src[size + 2..];
  }
}

#[cfg(feature = "h2")]
mod h2 {
  use core::{net::Ipv4Addr, time::Duration};
  use std::{net::SocketAddr, rc::Rc};

  use hio_compress::{
    CodecChain, Encoding, NoCodec,
    zstd::{ZstdCfg, ZstdCodec},
  };
  use hio_exec::{Executor, spawn_local, timeout};
  use hio_http_base::vocab::StatusCode;
  use hio_mock::MockDriver;
  use hio_net::NetCore;
  use hio_req::{H2Conn, H2Stream, HeaderRef};
  use hio_srv::{CompressCfg, CompressLayer, Response, Router, Server, SrvCfg, StreamBody};
  use hio_sync::Notify;
  use hio_tcp::{OwnedReadHalf, OwnedWriteHalf, TcpListener, TcpStream};
  use hio_trait::DriverCfg;

  use super::{BIG, big_body, decode, negotiation};

  /// Preference list that offers only zstd to the custom stack.
  const ZSTD_PREF: &[Encoding] = &[Encoding::Zstd];

  /// Split plain transport the HTTP/2 client drives.
  type OwnedConn = (OwnedReadHalf<MockDriver>, OwnedWriteHalf<MockDriver>);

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
  fn h2_negotiates_all_field_lines() {
    let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
    let exec = Executor::with_driver_clock(Rc::clone(&driver));
    exec.block_on(async move {
      let core = NetCore::new(Rc::clone(&driver));
      let (listener, addr) = bind(&core).await;
      let app = Router::new().get("/big", || async {
        Response::text(StatusCode::OK, negotiation::plain())
      });
      let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });
      let conn = h2_conn(&core, addr).await;
      for &(value_li, expected) in negotiation::CASE_LI {
        let mut field_li = Vec::from(req_head("GET", "/big"));
        field_li.extend(value_li.iter().map(|&val| HeaderRef {
          name: "accept-encoding",
          val,
        }));
        let mut stream = conn.start_request(&field_li, true).await.expect("stream");
        let head = stream.recv_head().await.expect("head");
        assert_eq!(head.status(), 200);
        assert_eq!(head.header_str("content-encoding"), expected);
        negotiation::check_body(expected, &read_body(&mut stream).await);
      }
    });
  }

  #[test]
  fn h2_negotiates_compression_and_weakens_etag() {
    let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
    let exec = Executor::with_driver_clock(Rc::clone(&driver));
    exec.block_on(async move {
      let core = NetCore::new(Rc::clone(&driver));
      let (listener, addr) = bind(&core).await;
      let app = Router::new().get("/big", || async {
        Response::text(StatusCode::OK, BIG.repeat(1024))
          .header("content-type", "text/plain")
          .header("etag", "\"v1\"")
      });
      let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

      let conn = h2_conn(&core, addr).await;
      let headers = [
        req_head("GET", "/big")[0],
        req_head("GET", "/big")[1],
        req_head("GET", "/big")[2],
        req_head("GET", "/big")[3],
        HeaderRef {
          name: "accept-encoding",
          val: "gzip, deflate, br, zstd",
        },
      ];
      let mut stream = conn
        .start_request(&headers, true)
        .await
        .expect("big stream");
      let head = stream.recv_head().await.expect("big head");
      assert_eq!(head.status(), 200);
      assert_eq!(head.header_str("content-encoding"), Some("zstd"));
      assert!(
        head
          .header_str("vary")
          .is_some_and(|vary| vary.to_ascii_lowercase().contains("accept-encoding"))
      );
      assert_eq!(head.header_str("etag"), Some("W/\"v1\""));
      let body = read_body(&mut stream).await;
      assert_eq!(
        head.header_str("content-length").map(str::parse::<usize>),
        Some(Ok(body.len()))
      );
      assert_eq!(decode("zstd", &body), big_body().into_bytes());
    });
  }

  #[test]
  fn h2_vary_tracks_negotiation_not_the_request() {
    let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
    let exec = Executor::with_driver_clock(Rc::clone(&driver));
    exec.block_on(async move {
      let core = NetCore::new(Rc::clone(&driver));
      let (listener, addr) = bind(&core).await;
      let app = Router::new()
        .get("/big", || async {
          Response::text(StatusCode::OK, BIG.repeat(1024)).header("content-type", "text/plain")
        })
        .get("/small", || async {
          Response::text(StatusCode::OK, "small body")
        });
      let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

      let conn = h2_conn(&core, addr).await;

      // No coding was offered: the body stays plain but the response already
      // entered negotiation, so a shared cache still keys on the field.
      let mut stream = conn
        .start_request(&req_head("GET", "/big"), true)
        .await
        .expect("big stream");
      let head = stream.recv_head().await.expect("big head");
      assert_eq!(head.status(), 200);
      assert_eq!(head.header_str("content-encoding"), None);
      assert!(
        head
          .header_str("vary")
          .is_some_and(|vary| vary.to_ascii_lowercase().contains("accept-encoding")),
        "a codable response varies on accept-encoding"
      );
      assert_eq!(read_body(&mut stream).await, BIG.repeat(1024).into_bytes());

      // A body below the threshold never negotiates, so it emits no `Vary`.
      let mut headers = req_head("GET", "/small").to_vec();
      headers.push(HeaderRef {
        name: "accept-encoding",
        val: "zstd",
      });
      let mut stream = conn
        .start_request(&headers, true)
        .await
        .expect("small stream");
      let head = stream.recv_head().await.expect("small head");
      assert_eq!(head.status(), 200);
      assert_eq!(head.header_str("content-encoding"), None);
      assert_eq!(head.header_str("vary"), None);
      assert_eq!(read_body(&mut stream).await, b"small body");
    });
  }

  #[test]
  fn h2_ineligible_responses_carry_no_vary() {
    let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
    let exec = Executor::with_driver_clock(Rc::clone(&driver));
    exec.block_on(async move {
      let core = NetCore::new(Rc::clone(&driver));
      let (listener, addr) = bind(&core).await;
      let app = Router::new()
        .get("/small", || async {
          Response::text(StatusCode::OK, "small body")
        })
        .get("/skip", || async {
          Response::text(StatusCode::OK, BIG.repeat(1024))
            .header("content-type", "text/plain")
            .no_compress()
        })
        .get("/png", || async {
          Response::text(StatusCode::OK, BIG.repeat(1024)).header("content-type", "image/png")
        });
      let cfg = SrvCfg::new().with_compress(CompressCfg::new().with_min_len(64 * 1024));
      let _server =
        spawn_local(async move { Server::with_listener(listener).cfg(cfg).serve(app).await });

      let conn = h2_conn(&core, addr).await;
      for path in ["/small", "/skip", "/png"] {
        let mut headers = req_head("GET", path).to_vec();
        headers.push(HeaderRef {
          name: "accept-encoding",
          val: "zstd",
        });
        let mut stream = conn
          .start_request(&headers, true)
          .await
          .expect("path stream");
        let head = stream.recv_head().await.expect("path head");
        assert_eq!(head.status(), 200, "{path}");
        assert_eq!(head.header_str("content-encoding"), None, "{path}");
        assert_eq!(head.header_str("vary"), None, "{path}");
        let _ = read_body(&mut stream).await;
      }
    });
  }

  #[test]
  fn h2_disabled_compression_leaves_headers_untouched() {
    let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
    let exec = Executor::with_driver_clock(Rc::clone(&driver));
    exec.block_on(async move {
      let core = NetCore::new(Rc::clone(&driver));
      let (listener, addr) = bind(&core).await;
      let app = Router::new().get("/big", || async {
        Response::text(StatusCode::OK, BIG.repeat(1024)).header("content-type", "text/plain")
      });
      let cfg = SrvCfg::new().with_compress(CompressCfg::disabled());
      let _server =
        spawn_local(async move { Server::with_listener(listener).cfg(cfg).serve(app).await });

      let conn = h2_conn(&core, addr).await;
      let mut headers = req_head("GET", "/big").to_vec();
      headers.push(HeaderRef {
        name: "accept-encoding",
        val: "zstd",
      });
      let mut stream = conn
        .start_request(&headers, true)
        .await
        .expect("big stream");
      let head = stream.recv_head().await.expect("big head");
      assert_eq!(head.status(), 200);
      assert_eq!(head.header_str("content-encoding"), None);
      assert_eq!(head.header_str("vary"), None);
      assert_eq!(read_body(&mut stream).await, big_body().into_bytes());
    });
  }

  #[test]
  fn h2_deferred_short_stream_collapses_to_content_length() {
    let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
    let exec = Executor::with_driver_clock(Rc::clone(&driver));
    exec.block_on(async move {
      let core = NetCore::new(Rc::clone(&driver));
      let (listener, addr) = bind(&core).await;
      let app = Router::new().get("/deferred", || async {
        let (tx, body) = StreamBody::channel(8);
        spawn_local(async move {
          let _ = tx.send(BIG.repeat(512).into_bytes()).await;
          let _ = tx.send(BIG.repeat(512).into_bytes()).await;
        })
        .detach();
        Response::stream_deferred(body)
      });
      let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

      let conn = h2_conn(&core, addr).await;
      let mut headers = req_head("GET", "/deferred").to_vec();
      headers.push(HeaderRef {
        name: "accept-encoding",
        val: "zstd",
      });
      let mut stream = conn
        .start_request(&headers, true)
        .await
        .expect("deferred stream");
      let head = stream.recv_head().await.expect("deferred head");
      assert_eq!(head.status(), 200);
      assert_eq!(head.header_str("content-encoding"), Some("zstd"));
      let body = read_body(&mut stream).await;
      assert_eq!(
        head.header_str("content-length").map(str::parse::<usize>),
        Some(Ok(body.len()))
      );
      assert_eq!(decode("zstd", &body), big_body().into_bytes());
    });
  }

  #[test]
  fn h2_streaming_flushes_before_the_sender_closes() {
    let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
    let exec = Executor::with_driver_clock(Rc::clone(&driver));
    exec.block_on(async move {
      let release = Rc::new(Notify::new());
      let core = NetCore::new(Rc::clone(&driver));
      let (listener, addr) = bind(&core).await;
      let app = Router::new().get("/live", {
        let release = Rc::clone(&release);
        move || {
          let release = Rc::clone(&release);
          async move {
            let (tx, body) = StreamBody::channel(8);
            spawn_local(async move {
              let _ = tx.send(BIG.repeat(16).into_bytes()).await;
              release.notified().await;
              let _ = tx.send(BIG.repeat(16).into_bytes()).await;
            })
            .detach();
            Response::stream(body)
          }
        }
      });
      let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

      let conn = h2_conn(&core, addr).await;
      let mut headers = req_head("GET", "/live").to_vec();
      headers.push(HeaderRef {
        name: "accept-encoding",
        val: "zstd",
      });
      let mut stream = conn
        .start_request(&headers, true)
        .await
        .expect("live stream");
      let head = stream.recv_head().await.expect("live head");
      assert_eq!(head.status(), 200);
      assert_eq!(head.header_str("content-encoding"), Some("zstd"));

      // The sender is still open, so only a per-chunk flush can produce these
      // bytes before the release below.
      let first = timeout(Duration::from_secs(2), stream.next_chunk())
        .await
        .expect("a chunk must reach the client while the sender is open")
        .expect("chunk result")
        .expect("a chunk is present");
      let mut wire = Vec::from(first.as_ref());

      release.notify_one();
      while let Some(chunk) = stream.next_chunk().await.expect("body chunk") {
        wire.extend_from_slice(&chunk);
      }
      assert_eq!(decode("zstd", &wire), BIG.repeat(32).into_bytes());
    });
  }

  #[test]
  fn h2_custom_stack_skips_a_deferred_head() {
    let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
    let exec = Executor::with_driver_clock(Rc::clone(&driver));
    exec.block_on(async move {
      let core = NetCore::new(Rc::clone(&driver));
      let (listener, addr) = bind(&core).await;
      let cfg = CompressCfg::new().with_pref_li(ZSTD_PREF);
      let stack = CodecChain::new(ZstdCodec::new(ZstdCfg::new()), NoCodec);
      let app = Router::new()
        .get("/deferred", || async {
          let (tx, body) = StreamBody::channel(4);
          spawn_local(async move {
            let _ = tx.send(BIG.repeat(16).into_bytes()).await;
            let _ = tx.send(BIG.repeat(16).into_bytes()).await;
          })
          .detach();
          Response::stream_deferred(body)
        })
        .layer(CompressLayer::with_stack(cfg, Encoding::Zstd, stack));
      let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

      let conn = h2_conn(&core, addr).await;
      let mut headers = req_head("GET", "/deferred").to_vec();
      headers.push(HeaderRef {
        name: "accept-encoding",
        val: "zstd",
      });
      let mut stream = conn
        .start_request(&headers, true)
        .await
        .expect("deferred stream");
      let head = stream.recv_head().await.expect("deferred head");
      assert_eq!(head.status(), 200);
      // A custom stack cannot fix a representation before the head is released,
      // so the deferred body passes through as identity without `Vary`.
      assert_eq!(head.header_str("content-encoding"), None);
      assert_eq!(head.header_str("vary"), None);
      let body = read_body(&mut stream).await;
      assert_eq!(body, BIG.repeat(32).into_bytes());
    });
  }
}
