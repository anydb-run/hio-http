//! End-to-end HTTP/2 server behaviour: ALPN, h2c, flow control and drain.

#![cfg(feature = "h2")]

#[cfg(feature = "tls")]
pub(crate) use core::net::IpAddr;
pub(crate) use core::{
  cell::{Cell, RefCell},
  net::Ipv4Addr,
  str::from_utf8,
  time::Duration,
};
#[cfg(feature = "tls")]
#[expect(
  clippy::disallowed_types,
  reason = "rustls requires Arc for shared TLS config"
)]
pub(crate) use std::sync::Arc;
pub(crate) use std::{future::pending, net::SocketAddr, rc::Rc};

pub(crate) use hio_buf::{LocalBuf, LocalBufMut, WriteRentExt};
#[cfg(feature = "tls")]
pub(crate) use hio_dns::{DnsCfg, Resolver};
pub(crate) use hio_exec::{Executor, sleep, spawn_local, timeout, yield_now};
pub(crate) use hio_h2::{
  frame::{CODE_CANCEL, CODE_REFUSED, PREFACE},
  hpack::{HpackDecoder, HpackEncoder},
};
pub(crate) use hio_http_base::vocab::StatusCode;
pub(crate) use hio_mock::MockDriver;
pub(crate) use hio_net::NetCore;
#[cfg(feature = "tls")]
pub(crate) use hio_req::{AlpnPolicy, Client, ClientBuilder};
pub(crate) use hio_req::{H2Conn, H2Stream, HeaderRef, ReqError};
pub(crate) use hio_signal::ShutdownFlag;
#[cfg(feature = "tls")]
pub(crate) use hio_srv::{Ctx, Version};
pub(crate) use hio_srv::{Response, Router, Server, SrvCfg, StreamBody};
pub(crate) use hio_tcp::{OwnedReadHalf, OwnedWriteHalf, TcpListener, TcpStream};
#[cfg(feature = "tls")]
pub(crate) use hio_tls::TlsAcceptor;
pub(crate) use hio_trait::{AsyncReadRent, AsyncWriteRent, DriverCfg, SignalKind};
#[cfg(feature = "tls")]
pub(crate) use ihash::{HashMap, HashMapExt};
#[cfg(feature = "tls")]
pub(crate) use rustls::{
  ClientConfig, RootCertStore, ServerConfig,
  pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};
#[cfg(feature = "tls")]
pub(crate) use rustls_graviola_quic::default_provider;

/// Payload of the flow-control test.
pub(crate) const BIG_LEN: usize = 256 * 1024;
/// Chunk size the flow-control producer emits.
pub(crate) const CHUNK_LEN: usize = 4096;
/// Slow handler turns before it answers.
pub(crate) const SLOW_TURN_CNT: usize = 64;
/// Bound of every `yield_now` wait in a test.
pub(crate) const WAIT_TURN_CNT: usize = 4096;
/// Server name carried by the self-signed certificate.
#[cfg(feature = "tls")]
pub(crate) const SERVER_NAME: &str = "localhost";

/// Split plain transport the HTTP/2 client drives.
pub(crate) type OwnedConn = (OwnedReadHalf<MockDriver>, OwnedWriteHalf<MockDriver>);

/// Returns the loopback address the mock fabric binds.
pub(crate) fn any_addr() -> SocketAddr {
  SocketAddr::from((Ipv4Addr::LOCALHOST, 0))
}

/// Binds a listener on the mock core.
pub(crate) async fn bind(core: &NetCore<MockDriver>) -> (TcpListener<MockDriver>, SocketAddr) {
  let listener = TcpListener::bind(core.clone(), any_addr()).expect("bind");
  let addr = listener.local_addr().expect("listener address");
  (listener, addr)
}

/// Opens one HTTP/2 client connection over a plain transport.
pub(crate) async fn h2_conn(core: &NetCore<MockDriver>, addr: SocketAddr) -> Rc<H2Conn<OwnedConn>> {
  let tcp = TcpStream::connect(core.clone(), addr)
    .await
    .expect("h2 connect");
  let (rx, tx) = tcp.into_split();
  Rc::new(H2Conn::new((rx, tx)).expect("h2 client"))
}

/// Builds the four mandatory request pseudo-headers.
pub(crate) fn req_head<'a>(method: &'a str, path: &'a str) -> [HeaderRef<'a>; 4] {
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

/// Drains a response body.
pub(crate) async fn read_body(stream: &mut H2Stream) -> Vec<u8> {
  let mut out = Vec::new();
  while let Some(chunk) = stream.next_chunk().await.expect("body chunk") {
    out.extend_from_slice(&chunk);
  }
  out
}

/// Waits until `cell` turns true or the turn budget runs out.
pub(crate) async fn wait_until(cell: &Cell<bool>) -> bool {
  for _ in 0..WAIT_TURN_CNT {
    if cell.get() {
      return true;
    }
    yield_now().await;
  }
  cell.get()
}

#[test]
fn multiplexes_out_of_order() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new()
      .get("/slow", || async {
        for _ in 0..SLOW_TURN_CNT {
          yield_now().await;
        }
        Response::ok("slow")
      })
      .get("/fast", || async {
        Response::ok("fast").header("Content-Type", "text/plain")
      });
    let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

    let conn = h2_conn(&core, addr).await;
    let mut slow = conn
      .start_request(&req_head("GET", "/slow"), true)
      .await
      .expect("slow stream");
    let mut fast = conn
      .start_request(&req_head("GET", "/fast"), true)
      .await
      .expect("fast stream");
    let head = fast.recv_head().await.expect("fast head");
    assert_eq!(head.status(), 200);
    // A handler may use the canonical spelling; the wire form is lower case.
    assert_eq!(head.header_str("content-type"), Some("text/plain"));
    assert_eq!(read_body(&mut fast).await, b"fast");
    let head = slow.recv_head().await.expect("slow head");
    assert_eq!(head.status(), 200);
    assert_eq!(read_body(&mut slow).await, b"slow");
  });
}

#[test]
fn deferred_head_carries_late_cookie() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/defer", || async {
      let (tx, body) = StreamBody::channel(4);
      spawn_local(async move {
        for _ in 0..WAIT_TURN_CNT {
          yield_now().await;
        }
        tx.set_cookie("sid=abc");
        tx.set_status(StatusCode::CREATED);
        if tx.write_head().await.is_err() {
          return;
        }
        let _ = tx.send("hello").await;
      })
      .detach();
      Response::stream_deferred(body)
    });
    let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

    let conn = h2_conn(&core, addr).await;
    let mut stream = conn
      .start_request(&req_head("GET", "/defer"), true)
      .await
      .expect("defer stream");
    let head = stream.recv_head().await.expect("defer head");
    assert_eq!(head.status(), 201);
    assert_eq!(head.header_str("set-cookie"), Some("sid=abc"));
    assert_eq!(read_body(&mut stream).await, b"hello");
  });
}

#[test]
fn large_stream_respects_flow_control() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/big", || async {
      let (tx, body) = StreamBody::channel(4);
      spawn_local(async move {
        let mut off = 0usize;
        while off < BIG_LEN {
          let take = (BIG_LEN - off).min(CHUNK_LEN);
          let chunk: Vec<u8> = (0..take).map(|pos| ((off + pos) % 251) as u8).collect();
          if tx.send(chunk).await.is_err() {
            return;
          }
          off += take;
        }
      })
      .detach();
      Response::stream(body)
    });
    let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

    let conn = h2_conn(&core, addr).await;
    let mut stream = conn
      .start_request(&req_head("GET", "/big"), true)
      .await
      .expect("big stream");
    let head = stream.recv_head().await.expect("big head");
    assert_eq!(head.status(), 200);
    let body = read_body(&mut stream).await;
    assert_eq!(body.len(), BIG_LEN);
    for (idx, byte) in body.iter().enumerate() {
      assert_eq!(*byte, (idx % 251) as u8, "byte {idx}");
    }
  });
}

#[test]
fn reset_cancels_one_stream_only() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let stopped = Rc::new(Cell::new(false));
    let stopped_inner = Rc::clone(&stopped);
    let app = Router::new()
      .get("/cancel", move || {
        let stopped = Rc::clone(&stopped_inner);
        async move {
          let (tx, body) = StreamBody::channel(2);
          spawn_local(async move {
            let chunk = LocalBuf::from_vec(vec![b'x'; CHUNK_LEN]);
            for _ in 0..WAIT_TURN_CNT {
              if tx.send(chunk.clone()).await.is_err() {
                stopped.set(true);
                return;
              }
            }
          })
          .detach();
          Response::stream(body)
        }
      })
      .get("/fast", || async { Response::ok("fast") });
    let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

    let conn = h2_conn(&core, addr).await;
    let mut cancel = conn
      .start_request(&req_head("GET", "/cancel"), true)
      .await
      .expect("cancel stream");
    let mut fast = conn
      .start_request(&req_head("GET", "/fast"), true)
      .await
      .expect("fast stream");
    let head = cancel.recv_head().await.expect("cancel head");
    assert_eq!(head.status(), 200);
    assert!(cancel.next_chunk().await.expect("first chunk").is_some());
    drop(cancel);
    assert_eq!(read_body(&mut fast).await, b"fast");
    assert!(
      wait_until(&stopped).await,
      "producer must observe StreamClosed"
    );
  });
}

#[test]
fn rst_wakes_an_idle_stream_writer() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let tx_slot = Rc::new(RefCell::new(None));
    let tx_inner = Rc::clone(&tx_slot);
    let app = Router::new().get("/idle", move || {
      let (tx, body) = StreamBody::channel(2);
      *tx_inner.borrow_mut() = Some(tx);
      async move { Response::stream(body) }
    });
    let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

    let conn = h2_conn(&core, addr).await;
    let mut stream = conn
      .start_request(&req_head("GET", "/idle"), true)
      .await
      .expect("idle stream");
    assert_eq!(stream.recv_head().await.expect("head").status(), 200);
    drop(stream);

    assert!(
      producer_sees_close(&tx_slot).await,
      "an idle producer must observe the reset"
    );
  });
}

#[test]
fn rst_wakes_a_deferred_head_writer() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let tx_slot = Rc::new(RefCell::new(None));
    let tx_inner = Rc::clone(&tx_slot);
    let app = Router::new().get("/defer", move || {
      let (tx, body) = StreamBody::channel(2);
      *tx_inner.borrow_mut() = Some(tx);
      async move { Response::stream(body.deferred()) }
    });
    let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

    let conn = h2_conn(&core, addr).await;
    let stream = conn
      .start_request(&req_head("GET", "/defer"), true)
      .await
      .expect("deferred stream");
    for _ in 0..WAIT_TURN_CNT {
      yield_now().await;
    }
    drop(stream);

    assert!(
      producer_sees_close(&tx_slot).await,
      "a producer holding a deferred head must observe the reset"
    );
  });
}

/// Sends until the server drops the response receiver.
pub(crate) async fn producer_sees_close(tx_slot: &Rc<RefCell<Option<hio_srv::ChunkTx>>>) -> bool {
  let tx = tx_slot.borrow_mut().take().expect("producer handle");
  let chunk = LocalBuf::from_vec(vec![b'x'; 16]);
  for _ in 0..WAIT_TURN_CNT {
    match timeout(Duration::from_millis(100), tx.send(chunk.clone())).await {
      Ok(Ok(())) => yield_now().await,
      Ok(Err(_)) => return true,
      Err(_) => return false,
    }
  }
  false
}

#[cfg(feature = "tls")]
#[test]
fn tls_alpn_dispatches_h2_and_falls_back_to_h1() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (server_cfg, h2_cfg, h1_cfg) = tls_material();
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/via", |ctx: Ctx<()>| async move {
      let name = match ctx.version() {
        Version::Http2 => "h2",
        Version::Http3 => "h3",
        Version::Http10 | Version::Http11 => "h1",
      };
      Response::ok(name)
    });
    let acceptor = TlsAcceptor::new(server_cfg, core.shared_pool());
    let _server = spawn_local(async move {
      Server::with_listener(listener)
        .with_tls(acceptor)
        .serve(app)
        .await
    });

    let h2_client = tls_client(&driver, &core, h2_cfg, AlpnPolicy::Auto);
    let body = h2_client
      .get(format!("https://{SERVER_NAME}:{}/via", addr.port()))
      .send()
      .await
      .expect("h2 tls request")
      .into_buf()
      .await
      .expect("h2 tls body");
    assert_eq!(body.as_slice(), b"h2");

    let h1_client = tls_client(&driver, &core, h1_cfg, AlpnPolicy::Http1Only);
    let body = h1_client
      .get(format!("https://{SERVER_NAME}:{}/via", addr.port()))
      .send()
      .await
      .expect("h1 tls request")
      .into_buf()
      .await
      .expect("h1 tls body");
    assert_eq!(body.as_slice(), b"h1");
  });
}

#[test]
fn plain_preface_probe_never_blocks_h1() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/health", || async { Response::ok("ok") });
    let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

    // A 24-byte HTTP/1.1 request that lacks `Host`: the probe must reject the
    // preface at the first byte and hand the bytes to the HTTP/1.1 parser,
    // which answers with the usual status instead of waiting for more input.
    let mut tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("short h1 connect");
    let short = b"GET /health HTTP/1.1\r\n\r\n";
    assert_eq!(short.len(), 24);
    let (res, _) = tcp.write_all(short.to_vec()).await;
    res.expect("short h1 write");
    let mut raw = Vec::new();
    while !raw.windows(4).any(|window| window == b"\r\n\r\n") {
      let chunk = LocalBufMut::with_cap(1024);
      let (res, back) = tcp.read(chunk).await;
      let cnt = res.expect("short h1 read");
      assert!(cnt > 0, "server closed before answering");
      raw.extend_from_slice(&back.as_slice()[..cnt]);
    }
    let text = from_utf8(&raw).expect("response head is UTF-8");
    assert!(text.starts_with("HTTP/1.1 400"), "{text}");
  });
}

#[test]
fn wire_http2_version_is_rejected() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/health", || async { Response::ok("ok") });
    let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

    // `HTTP/2.0` is a version only the synthetic HTTP/2 head may carry; on the
    // wire it must not bypass the mandatory `Host` check.
    let mut tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("h2 version connect");
    let req = b"GET /health HTTP/2.0\r\nHost: localhost\r\n\r\n";
    let (res, _) = tcp.write_all(req.to_vec()).await;
    res.expect("h2 version write");
    let mut raw = Vec::new();
    while !raw.windows(4).any(|window| window == b"\r\n\r\n") {
      let chunk = LocalBufMut::with_cap(1024);
      let (res, back) = tcp.read(chunk).await;
      let cnt = res.expect("h2 version read");
      assert!(cnt > 0, "server closed before answering");
      raw.extend_from_slice(&back.as_slice()[..cnt]);
    }
    let text = from_utf8(&raw).expect("response head is UTF-8");
    assert!(text.starts_with("HTTP/1.1 400"), "{text}");
  });
}

#[test]
fn first_frame_must_be_settings() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/health", || async { Response::ok("ok") });
    let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

    let mut tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("h2c connect");
    let (res, _) = tcp.write_all(PREFACE.to_vec()).await;
    res.expect("preface");
    // RFC 9113 section 3.5: a PING before the client SETTINGS is a connection
    // error, and the queued GOAWAY must still reach the peer.
    write_frame(&mut tcp, 0x6, 0, 0, &[0u8; 8]).await;
    let mut raw = Vec::new();
    loop {
      let (kind, _flag, _id, payload) = recv_frame(&mut tcp, &mut raw).await;
      if kind == 0x7 {
        assert_eq!(
          &payload[4..8],
          &1u32.to_be_bytes(),
          "GOAWAY must carry PROTOCOL_ERROR"
        );
        return;
      }
    }
  });
}

#[test]
fn non_ascii_path_resets_its_stream() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/", || async { Response::ok("root") });
    let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

    let mut tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("h2c connect");
    let (res, _) = tcp.write_all(PREFACE.to_vec()).await;
    res.expect("preface");
    write_frame(&mut tcp, 0x4, 0x0, 0, &[]).await;

    let mut encoder = HpackEncoder::new();
    let mut block = LocalBufMut::new();
    encoder.encode_header(&mut block, ":method", "GET");
    encoder.encode_header(&mut block, ":scheme", "http");
    encoder.encode_header(&mut block, ":authority", "localhost");
    // Literal field without indexing, indexed name 4 (:path), value "/\xff".
    block.put_u8(0x04);
    block.put_u8(2);
    block.put_slice(b"/\xff");
    write_frame(&mut tcp, 0x1, 0x5, 1, block.as_slice()).await;

    let mut raw = Vec::new();
    loop {
      let (kind, _flag, id, payload) = recv_frame(&mut tcp, &mut raw).await;
      match kind {
        0x3 if id == 1 => {
          assert_eq!(&payload, &1u32.to_be_bytes(), "PROTOCOL_ERROR expected");
          return;
        }
        0x1 if id == 1 => panic!("a non-ASCII :path must never reach the router"),
        _ => {}
      }
    }
  });
}

#[test]
fn oversized_head_resets_only_its_stream() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/small", || async { Response::ok("small") });
    // A ceiling far below one header field: the block stays decodable, so only
    // its own stream is reset and the connection keeps serving.
    let cfg = SrvCfg::new().with_max_head_len(256);
    let _server =
      spawn_local(async move { Server::with_listener(listener).cfg(cfg).serve(app).await });

    let conn = h2_conn(&core, addr).await;
    // `start_request` runs before the client reader polls the server SETTINGS,
    // so the client does not reject the head against the advertised list limit
    // and the server-side oversize path is exercised.
    let big = "x".repeat(1024);
    let over_head = [
      HeaderRef {
        name: ":method",
        val: "GET",
      },
      HeaderRef {
        name: ":scheme",
        val: "http",
      },
      HeaderRef {
        name: ":path",
        val: "/small",
      },
      HeaderRef {
        name: ":authority",
        val: "localhost",
      },
      HeaderRef {
        name: "x-pad",
        val: big.as_str(),
      },
    ];
    let mut over = conn
      .start_request(&over_head, true)
      .await
      .expect("oversize stream");
    match over.recv_head().await {
      Err(ReqError::H2 { code, .. }) => assert_eq!(code, 0xb, "ENHANCE_YOUR_CALM"),
      Err(err) => panic!("unexpected error: {err:?}"),
      Ok(head) => panic!("oversize head must reset its stream: {}", head.status()),
    }

    let mut ok = conn
      .start_request(&req_head("GET", "/small"), true)
      .await
      .expect("small stream");
    assert_eq!(ok.recv_head().await.expect("small head").status(), 200);
    assert_eq!(read_body(&mut ok).await, b"small");
  });
}

#[test]
fn peer_head_limit_resets_oversized_response() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new()
      .get("/big", || async {
        Response::ok("x").header("x-big", "a".repeat(1024))
      })
      .get("/small", || async { Response::ok("ok") });
    let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

    let mut tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("h2c connect");
    let (res, _) = tcp.write_all(PREFACE.to_vec()).await;
    res.expect("preface");
    // SETTINGS_MAX_HEADER_LIST_SIZE (0x6) = 256: only the small head fits.
    // The compressible response carries `Vary: Accept-Encoding`, so the budget
    // must leave room for that field while still rejecting the 1 KiB one.
    let mut settings = [0u8; 6];
    settings[..2].copy_from_slice(&0x6u16.to_be_bytes());
    settings[2..].copy_from_slice(&256u32.to_be_bytes());
    write_frame(&mut tcp, 0x4, 0x0, 0, &settings).await;

    let mut raw = Vec::new();
    let mut encoder = HpackEncoder::new();
    let big = encode_request(&mut encoder, "/big");
    write_frame(&mut tcp, 0x1, 0x5, 1, &big).await;
    loop {
      let (kind, _flag, id, payload) = recv_frame(&mut tcp, &mut raw).await;
      if kind == 0x3 && id == 1 {
        assert_eq!(&payload, &2u32.to_be_bytes(), "INTERNAL_ERROR expected");
        break;
      }
      assert_ne!(kind, 0x1, "the oversized head must never reach the wire");
    }

    // The connection stays usable and the next head encodes against a dynamic
    // table the peer can still track, because the rejected block never touched
    // the encoder.
    let small = encode_request(&mut encoder, "/small");
    write_frame(&mut tcp, 0x1, 0x5, 3, &small).await;
    let mut decoder = HpackDecoder::new();
    let body =
      loop {
        let (kind, flag, id, payload) = recv_frame(&mut tcp, &mut raw).await;
        if kind == 0x1 && id == 3 {
          let decoded = decoder
            .decode(&payload, 64 * 1024, usize::MAX)
            .expect("response head");
          assert!(decoded.field_li.iter().any(|field| {
            field.name.as_slice() == b":status" && field.val.as_slice() == b"200"
          }));
        } else if kind == 0x0 && flag & 0x1 != 0 && id == 3 {
          break payload;
        }
      };
    assert_eq!(body, b"ok");
  });
}

pub(crate) use part3::{encode_request, encode_request_pad, recv_frame, write_frame};
#[cfg(feature = "tls")]
pub(crate) use part3::{tls_client, tls_material};

mod part2;
mod part3;
