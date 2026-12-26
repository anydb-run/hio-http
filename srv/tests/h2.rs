//! End-to-end HTTP/2 server behaviour: ALPN, h2c, flow control and drain.

#![cfg(feature = "h2")]

#[cfg(feature = "tls")]
use core::net::IpAddr;
use core::{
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
use std::sync::Arc;
use std::{future::pending, net::SocketAddr, rc::Rc};

use hio_buf::{LocalBuf, LocalBufMut, WriteRentExt};
#[cfg(feature = "tls")]
use hio_dns::{DnsCfg, Resolver};
use hio_exec::{Executor, sleep, spawn_local, timeout, yield_now};
use hio_h2::{
  frame::{CODE_CANCEL, CODE_REFUSED, PREFACE},
  hpack::{HpackDecoder, HpackEncoder},
};
use hio_http_base::vocab::StatusCode;
use hio_mock::MockDriver;
use hio_net::NetCore;
#[cfg(feature = "tls")]
use hio_req::{AlpnPolicy, Client, ClientBuilder};
use hio_req::{H2Conn, H2Stream, HeaderRef, ReqError};
use hio_signal::ShutdownFlag;
#[cfg(feature = "tls")]
use hio_srv::{Ctx, Version};
use hio_srv::{Response, Router, Server, SrvCfg, StreamBody};
use hio_tcp::{OwnedReadHalf, OwnedWriteHalf, TcpListener, TcpStream};
#[cfg(feature = "tls")]
use hio_tls::TlsAcceptor;
use hio_trait::{AsyncReadRent, AsyncWriteRent, DriverCfg, SignalKind};
#[cfg(feature = "tls")]
use ihash::{HashMap, HashMapExt};
#[cfg(feature = "tls")]
use rustls::{
  ClientConfig, RootCertStore, ServerConfig,
  pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};
#[cfg(feature = "tls")]
use rustls_graviola_quic::default_provider;

/// Payload of the flow-control test.
const BIG_LEN: usize = 256 * 1024;
/// Chunk size the flow-control producer emits.
const CHUNK_LEN: usize = 4096;
/// Slow handler turns before it answers.
const SLOW_TURN_CNT: usize = 64;
/// Bound of every `yield_now` wait in a test.
const WAIT_TURN_CNT: usize = 4096;
/// Server name carried by the self-signed certificate.
#[cfg(feature = "tls")]
const SERVER_NAME: &str = "localhost";

/// Split plain transport the HTTP/2 client drives.
type OwnedConn = (OwnedReadHalf<MockDriver>, OwnedWriteHalf<MockDriver>);

/// Returns the loopback address the mock fabric binds.
fn any_addr() -> SocketAddr {
  SocketAddr::from((Ipv4Addr::LOCALHOST, 0))
}

/// Binds a listener on the mock core.
async fn bind(core: &NetCore<MockDriver>) -> (TcpListener<MockDriver>, SocketAddr) {
  let listener = TcpListener::bind(core.clone(), any_addr()).expect("bind");
  let addr = listener.local_addr().expect("listener address");
  (listener, addr)
}

/// Opens one HTTP/2 client connection over a plain transport.
async fn h2_conn(core: &NetCore<MockDriver>, addr: SocketAddr) -> Rc<H2Conn<OwnedConn>> {
  let tcp = TcpStream::connect(core.clone(), addr)
    .await
    .expect("h2 connect");
  let (rx, tx) = tcp.into_split();
  Rc::new(H2Conn::new((rx, tx)).expect("h2 client"))
}

/// Builds the four mandatory request pseudo-headers.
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

/// Drains a response body.
async fn read_body(stream: &mut H2Stream) -> Vec<u8> {
  let mut out = Vec::new();
  while let Some(chunk) = stream.next_chunk().await.expect("body chunk") {
    out.extend_from_slice(&chunk);
  }
  out
}

/// Waits until `cell` turns true or the turn budget runs out.
async fn wait_until(cell: &Cell<bool>) -> bool {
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
async fn producer_sees_close(tx_slot: &Rc<RefCell<Option<hio_srv::ChunkTx>>>) -> bool {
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

#[test]
fn slow_handler_survives_read_timeout() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/slow", || async {
      sleep(Duration::from_millis(500)).await;
      Response::ok("slow")
    });
    let cfg = SrvCfg::new().with_read_timeout(Some(Duration::from_millis(50)));
    let _server =
      spawn_local(async move { Server::with_listener(listener).cfg(cfg).serve(app).await });

    let conn = h2_conn(&core, addr).await;
    let mut stream = conn
      .start_request(&req_head("GET", "/slow"), true)
      .await
      .expect("slow stream");
    // The request already ended, so the idle read timeout must not tear the
    // connection down while the handler is still working.
    assert_eq!(stream.recv_head().await.expect("slow head").status(), 200);
    assert_eq!(read_body(&mut stream).await, b"slow");
  });
}

#[test]
fn plain_h2c_fragmented_preface_multiplexes() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new()
      .get("/frag", || async { Response::ok("frag") })
      .get("/frag2", || async { Response::ok("frag2") });
    let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

    let mut tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("h2c connect");
    for part in [&PREFACE[..4], &PREFACE[4..14], &PREFACE[14..]] {
      let (res, _) = tcp.write_all(part.to_vec()).await;
      res.expect("preface fragment");
      yield_now().await;
    }
    // RFC 9113 section 3.5: the client SETTINGS frame opens every connection.
    write_frame(&mut tcp, 0x4, 0x0, 0, &[]).await;

    let mut encoder = HpackEncoder::new();
    let first = encode_request(&mut encoder, "/frag");
    write_frame(&mut tcp, 0x1, 0x5, 1, &first).await;
    let second = encode_request(&mut encoder, "/frag2");
    write_frame(&mut tcp, 0x1, 0x5, 3, &second).await;

    let mut raw = Vec::new();
    let mut decoder = HpackDecoder::new();
    let mut body_one = Vec::new();
    let mut body_two = Vec::new();
    while body_one.is_empty() || body_two.is_empty() {
      let (kind, flag, id, payload) = recv_frame(&mut tcp, &mut raw).await;
      if kind == 0x1 {
        let decoded = decoder
          .decode(&payload, 64 * 1024, usize::MAX)
          .expect("response head");
        let field_li = decoded.field_li;
        assert!(
          field_li
            .iter()
            .any(|field| { field.name.as_slice() == b":status" && field.val.as_slice() == b"200" })
        );
      } else if kind == 0x0 && flag & 0x1 != 0 {
        match id {
          1 => body_one = payload,
          3 => body_two = payload,
          _ => {}
        }
      }
    }
    assert_eq!(body_one, b"frag");
    assert_eq!(body_two, b"frag2");
  });
}

#[test]
fn goaway_drains_existing_stream() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let started = Rc::new(Cell::new(false));
    let started_inner = Rc::clone(&started);
    let app = Router::new().get("/slow", move || {
      let started = Rc::clone(&started_inner);
      async move {
        started.set(true);
        for _ in 0..SLOW_TURN_CNT {
          yield_now().await;
        }
        Response::ok("drained")
      }
    });
    let flag = ShutdownFlag::new();
    let watch = flag.clone();
    let task = spawn_local(async move {
      Server::with_listener(listener)
        .with_shutdown_flag(flag)
        .serve(app)
        .await
    });

    let conn = h2_conn(&core, addr).await;
    let mut stream = conn
      .start_request(&req_head("GET", "/slow"), true)
      .await
      .expect("slow stream");
    assert!(wait_until(&started).await, "handler must start");
    driver.inject_signal(SignalKind::Terminate);
    for _ in 0..WAIT_TURN_CNT {
      if watch.hit() && conn.goaway_received() {
        break;
      }
      yield_now().await;
    }
    assert!(watch.hit(), "flag must be set");
    assert!(conn.goaway_received(), "server must announce GOAWAY");
    let head = stream.recv_head().await.expect("slow head");
    assert_eq!(head.status(), 200);
    assert_eq!(read_body(&mut stream).await, b"drained");
    drop(conn);
    task.await.expect("server task").expect("serve");
  });
}

/// A `GOAWAY` already sent keeps its `last_stream_id` when the link fails.
#[test]
fn goaway_last_stream_id_never_increases() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let started = Rc::new(Cell::new(false));
    let release = Rc::new(Cell::new(false));
    let started_inner = Rc::clone(&started);
    let release_inner = Rc::clone(&release);
    let app = Router::new().get("/slow", move || {
      let started = Rc::clone(&started_inner);
      let release = Rc::clone(&release_inner);
      async move {
        started.set(true);
        // Hold the stream open so the drain keeps the connection alive while
        // the test sends the frames after the graceful `GOAWAY`.
        while !release.get() {
          yield_now().await;
        }
        Response::ok("slow")
      }
    });
    let flag = ShutdownFlag::new();
    let _server = spawn_local(async move {
      Server::with_listener(listener)
        .cfg(SrvCfg::new().with_drain_timeout(Duration::from_secs(30)))
        .with_shutdown_flag(flag)
        .serve(app)
        .await
    });

    let mut tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("h2c connect");
    let (res, _) = tcp.write_all(PREFACE.to_vec()).await;
    res.expect("preface");
    write_frame(&mut tcp, 0x4, 0x0, 0, &[]).await;

    let mut encoder = HpackEncoder::new();
    let mut raw = Vec::new();
    let block = encode_request(&mut encoder, "/slow");
    write_frame(&mut tcp, 0x1, 0x5, 1, block.as_slice()).await;
    assert!(wait_until(&started).await, "handler must start");

    // The graceful shutdown queues `GOAWAY` for the high-water mark of 1.
    driver.inject_signal(SignalKind::Terminate);
    loop {
      let (kind, _flag, _id, payload) = recv_frame(&mut tcp, &mut raw).await;
      if kind == 0x7 {
        assert_eq!(
          u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]),
          1,
          "the first GOAWAY reports the existing stream"
        );
        break;
      }
    }

    // Stream 3 arrives after the `GOAWAY`: it is accepted into the id space and
    // refused, which used to raise `last_stream_id` to 3.
    let block = encode_request(&mut encoder, "/ok");
    write_frame(&mut tcp, 0x1, 0x5, 3, block.as_slice()).await;
    loop {
      let (kind, _flag, id, payload) = recv_frame(&mut tcp, &mut raw).await;
      if kind == 0x3 && id == 3 {
        assert_eq!(
          u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]),
          CODE_REFUSED,
          "a stream after the GOAWAY is refused"
        );
        break;
      }
    }

    // A header block on an even stream is a connection error, so the server
    // fails the link. Its `GOAWAY` must repeat the latched id, not 3.
    let block = encode_request(&mut encoder, "/ok");
    write_frame(&mut tcp, 0x1, 0x5, 2, block.as_slice()).await;
    loop {
      let (kind, _flag, _id, payload) = recv_frame(&mut tcp, &mut raw).await;
      if kind == 0x7 {
        assert_eq!(
          u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]),
          1,
          "RFC 9113 section 6.8 forbids raising last_stream_id"
        );
        break;
      }
    }
    release.set(true);
  });
}

/// The advertised and enforced header list size use the same RFC 9113 unit.
#[test]
fn header_list_size_matches_advertised_limit() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/small", || async { Response::ok("small") });
    // The base head is 42 + 43 + 43 + 51 = 179 bytes plus 37 for `x-pad`, so a
    // 41-byte value sits one byte over this ceiling and a 40-byte value fits.
    let cfg = SrvCfg::new().with_max_head_len(256);
    let _server =
      spawn_local(async move { Server::with_listener(listener).cfg(cfg).serve(app).await });

    let mut tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("h2c connect");
    let (res, _) = tcp.write_all(PREFACE.to_vec()).await;
    res.expect("preface");
    write_frame(&mut tcp, 0x4, 0x0, 0, &[]).await;

    let mut encoder = HpackEncoder::new();
    let over = encode_request_pad(&mut encoder, "/small", &"x".repeat(41));
    write_frame(&mut tcp, 0x1, 0x5, 1, &over).await;
    let mut raw = Vec::new();
    loop {
      let (kind, _flag, id, payload) = recv_frame(&mut tcp, &mut raw).await;
      if kind == 0x3 && id == 1 {
        assert_eq!(
          &payload,
          &0xbu32.to_be_bytes(),
          "ENHANCE_YOUR_CALM expected"
        );
        break;
      }
      assert_ne!(kind, 0x1, "the oversize head must never reach the wire");
    }

    let ok = encode_request_pad(&mut encoder, "/small", &"x".repeat(40));
    write_frame(&mut tcp, 0x1, 0x5, 3, &ok).await;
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
        } else {
          assert_ne!(kind, 0x3, "the in-limit head must not be reset");
        }
      };
    assert_eq!(body, b"small");
  });
}

/// Encodes one GET request header block with the shared encoder.
fn encode_request(encoder: &mut HpackEncoder, path: &str) -> LocalBuf {
  let mut block = LocalBufMut::new();
  encoder.encode_header(&mut block, ":method", "GET");
  encoder.encode_header(&mut block, ":scheme", "http");
  encoder.encode_header(&mut block, ":path", path);
  encoder.encode_header(&mut block, ":authority", "localhost");
  block.freeze()
}

/// Encodes one request head with an extra `x-pad` field.
fn encode_request_pad(encoder: &mut HpackEncoder, path: &str, pad: &str) -> LocalBuf {
  let mut block = LocalBufMut::new();
  encoder.encode_header(&mut block, ":method", "GET");
  encoder.encode_header(&mut block, ":scheme", "http");
  encoder.encode_header(&mut block, ":path", path);
  encoder.encode_header(&mut block, ":authority", "localhost");
  encoder.encode_header(&mut block, "x-pad", pad);
  block.freeze()
}

/// Writes one frame over a plain transport.
async fn write_frame<S: AsyncWriteRent>(io: &mut S, kind: u8, flag: u8, id: u32, payload: &[u8]) {
  let mut out = Vec::with_capacity(9 + payload.len());
  out.push((payload.len() >> 16) as u8);
  out.push((payload.len() >> 8) as u8);
  out.push(payload.len() as u8);
  out.push(kind);
  out.push(flag);
  out.extend_from_slice(&id.to_be_bytes());
  out.extend_from_slice(payload);
  let (res, _) = io.write_all(out).await;
  res.expect("frame write");
}

/// Reads one frame from a plain transport.
async fn recv_frame<S: AsyncReadRent>(io: &mut S, buf: &mut Vec<u8>) -> (u8, u8, u32, Vec<u8>) {
  loop {
    if buf.len() >= 9 {
      let len = (usize::from(buf[0]) << 16) | (usize::from(buf[1]) << 8) | usize::from(buf[2]);
      if buf.len() >= 9 + len {
        let kind = buf[3];
        let flag = buf[4];
        let id = u32::from_be_bytes([buf[5], buf[6], buf[7], buf[8]]) & 0x7fff_ffff;
        let payload = buf[9..9 + len].to_vec();
        buf.drain(..9 + len);
        return (kind, flag, id, payload);
      }
    }
    let chunk = LocalBufMut::with_cap(8192);
    let (res, back) = io.read(chunk).await;
    let cnt = res.expect("frame read");
    assert!(cnt > 0, "connection closed inside a frame");
    buf.extend_from_slice(&back.as_slice()[..cnt]);
  }
}

/// Builds one trusting client and the server configuration.
#[cfg(feature = "tls")]
#[expect(
  clippy::disallowed_types,
  reason = "rustls requires Arc for shared TLS config"
)]
fn tls_material() -> (Arc<ServerConfig>, ClientConfig, ClientConfig) {
  let cert_der = CertificateDer::from(hio_fixture::LOCALHOST_CERT_DER);
  let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(hio_fixture::KEY_DER));
  let mut server = ServerConfig::builder_with_provider(Arc::new(default_provider()))
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_no_client_auth()
    .with_single_cert(vec![cert_der.clone()], key)
    .expect("server configuration");
  server.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
  let client = |alpn: &[u8]| {
    let mut root = RootCertStore::empty();
    root.add(cert_der.clone()).expect("trust anchor");
    let mut cfg = ClientConfig::builder_with_provider(Arc::new(default_provider()))
      .with_safe_default_protocol_versions()
      .expect("safe protocol versions")
      .with_root_certificates(root)
      .with_no_client_auth();
    cfg.alpn_protocols = vec![alpn.to_vec(), b"http/1.1".to_vec()];
    cfg
  };
  (Arc::new(server), client(b"h2"), client(b"http/1.1"))
}

/// Builds a client that resolves `localhost` and trusts the test anchor.
#[cfg(feature = "tls")]
fn tls_client(
  driver: &Rc<MockDriver>,
  core: &NetCore<MockDriver>,
  cfg: ClientConfig,
  alpn: AlpnPolicy,
) -> Rc<Client<MockDriver, MockDriver>> {
  let mut map = HashMap::new();
  map.insert(
    SERVER_NAME.to_owned(),
    vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
  );
  let resolver = Resolver::new(core.clone(), DnsCfg::new().with_host_map(map));
  Rc::new(
    ClientBuilder::new(Rc::clone(driver))
      .with_clock(Rc::clone(driver))
      .with_resolver(resolver)
      .with_tls_cfg(cfg)
      .with_alpn(alpn)
      .build()
      .expect("TLS client"),
  )
}

#[test]
fn informational_status_becomes_internal_error() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new()
      .get("/early", || async {
        Response::new(StatusCode::from_u16(103))
      })
      .get("/ok", || async { Response::ok("ok") });
    let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

    let conn = h2_conn(&core, addr).await;
    let mut early = conn
      .start_request(&req_head("GET", "/early"), true)
      .await
      .expect("early stream");
    assert_eq!(early.recv_head().await.expect("early head").status(), 500);
    assert_eq!(read_body(&mut early).await, b"");

    let mut ok = conn
      .start_request(&req_head("GET", "/ok"), true)
      .await
      .expect("ok stream");
    assert_eq!(ok.recv_head().await.expect("ok head").status(), 200);
    assert_eq!(read_body(&mut ok).await, b"ok");
  });
}

/// A HEADERS frame dripped past the total budget closes the connection.
#[test]
fn head_timeout_bounds_a_dripped_headers_frame() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/ok", || async { Response::ok("ok") });
    let cfg = SrvCfg::new().with_head_timeout(Duration::from_millis(100));
    let _server =
      spawn_local(async move { Server::with_listener(listener).cfg(cfg).serve(app).await });

    let mut tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("h2c connect");
    let (res, _) = tcp.write_all(PREFACE.to_vec()).await;
    res.expect("preface");
    write_frame(&mut tcp, 0x4, 0x0, 0, &[]).await;

    let mut encoder = HpackEncoder::new();
    let block = encode_request(&mut encoder, "/ok");
    let mut frame = Vec::with_capacity(9 + block.len());
    frame.push((block.len() >> 16) as u8);
    frame.push((block.len() >> 8) as u8);
    frame.push(block.len() as u8);
    frame.push(0x1);
    frame.push(0x5);
    frame.extend_from_slice(&1u32.to_be_bytes());
    frame.extend_from_slice(block.as_slice());
    // Drip four header bytes over 90 ms, then stop; the 100 ms budget must fire
    // before the frame header is even complete.
    for byte in &frame[..4] {
      let (res, _) = tcp.write_all(vec![*byte]).await;
      res.expect("drip");
      sleep(Duration::from_millis(30)).await;
    }

    let mut closed = false;
    for _ in 0..16 {
      let buf = LocalBufMut::with_cap(256);
      let Ok((res, _)) = timeout(Duration::from_millis(300), tcp.read(buf)).await else {
        break;
      };
      match res {
        Ok(0) | Err(_) => {
          closed = true;
          break;
        }
        Ok(_) => {}
      }
    }
    assert!(closed, "the server must close a head past its budget");
  });
}

/// A DATA frame dripped past the head budget stays bounded by the read timeout.
#[test]
fn head_timeout_does_not_bound_a_dripped_data_frame() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().post("/echo", |ctx: hio_srv::Ctx<()>| async move {
      Response::from_vec(StatusCode::OK, ctx.body().to_vec())
    });
    let cfg = SrvCfg::new()
      .with_head_timeout(Duration::from_millis(100))
      .with_read_timeout(Some(Duration::from_millis(200)));
    let _server =
      spawn_local(async move { Server::with_listener(listener).cfg(cfg).serve(app).await });

    let mut tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("h2c connect");
    let (res, _) = tcp.write_all(PREFACE.to_vec()).await;
    res.expect("preface");
    write_frame(&mut tcp, 0x4, 0x0, 0, &[]).await;

    let mut encoder = HpackEncoder::new();
    let mut block = LocalBufMut::new();
    encoder.encode_header(&mut block, ":method", "POST");
    encoder.encode_header(&mut block, ":scheme", "http");
    encoder.encode_header(&mut block, ":path", "/echo");
    encoder.encode_header(&mut block, ":authority", "localhost");
    write_frame(&mut tcp, 0x1, 0x4, 1, block.as_slice()).await;

    let payload = b"abcde";
    let mut data_head = vec![0, 0, payload.len() as u8, 0x0, 0x1];
    data_head.extend_from_slice(&1u32.to_be_bytes());
    let (res, _) = tcp.write_all(data_head).await;
    res.expect("data head");
    for byte in payload {
      let (res, _) = tcp.write_all(vec![*byte]).await;
      res.expect("data drip");
      sleep(Duration::from_millis(30)).await;
    }

    let mut raw = Vec::new();
    let mut decoder = HpackDecoder::new();
    let body =
      loop {
        let (kind, flag, id, payload) = recv_frame(&mut tcp, &mut raw).await;
        if kind == 0x1 && id == 1 {
          let decoded = decoder
            .decode(&payload, 64 * 1024, usize::MAX)
            .expect("response head");
          assert!(decoded.field_li.iter().any(|field| {
            field.name.as_slice() == b":status" && field.val.as_slice() == b"200"
          }));
        } else if kind == 0x0 && flag & 0x1 != 0 && id == 1 {
          break payload;
        }
      };
    assert_eq!(body, payload);
  });
}

/// A `Duration::MAX` head budget saturates instead of overflowing the deadline.
#[test]
fn max_head_timeout_serves_a_request() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/ok", || async { Response::ok("ok") });
    let cfg = SrvCfg::new().with_head_timeout(Duration::MAX);
    let _server =
      spawn_local(async move { Server::with_listener(listener).cfg(cfg).serve(app).await });

    let conn = h2_conn(&core, addr).await;
    let mut stream = conn
      .start_request(&req_head("GET", "/ok"), true)
      .await
      .expect("stream");
    // The outer bound turns a regression panic in the server task into a test
    // failure instead of a hang.
    let head = timeout(Duration::from_secs(5), stream.recv_head())
      .await
      .expect("head before the outer bound")
      .expect("head");
    assert_eq!(head.status(), 200);
    assert_eq!(read_body(&mut stream).await, b"ok");
  });
}

/// The HTTP/2 head budget runs on the executor clock.
#[test]
fn head_timeout_expires_on_the_virtual_clock() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/ok", || async { Response::ok("ok") });
    let cfg = SrvCfg::new().with_head_timeout(Duration::from_millis(60));
    let _server =
      spawn_local(async move { Server::with_listener(listener).cfg(cfg).serve(app).await });

    let mut tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("h2c connect");
    let (res, _) = tcp.write_all(PREFACE.to_vec()).await;
    res.expect("preface");
    write_frame(&mut tcp, 0x4, 0x0, 0, &[]).await;

    // Three frame-header bytes, 30 virtual milliseconds apart, outlast the
    // 60 ms budget before the frame header is even complete.
    let mut closed = false;
    for byte in &[0u8, 0, 4] {
      let (res, _) = tcp.write_all(vec![*byte]).await;
      if res.is_err() {
        closed = true;
        break;
      }
      sleep(Duration::from_millis(30)).await;
    }
    if !closed {
      for _ in 0..16 {
        let buf = LocalBufMut::with_cap(256);
        let Ok((res, _)) = timeout(Duration::from_millis(300), tcp.read(buf)).await else {
          break;
        };
        match res {
          Ok(0) | Err(_) => {
            closed = true;
            break;
          }
          Ok(_) => {}
        }
      }
    }
    assert!(
      closed,
      "the server must close a head past its virtual budget"
    );
  });
}

#[test]
fn body_timeout_resets_only_the_expired_stream() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(driver);
    let (listener, addr) = bind(&core).await;
    let app = Router::new().post("/", || async { Response::ok("ok") });
    let cfg = SrvCfg::new()
      .with_body_timeout(Duration::from_millis(100))
      .with_read_timeout(None);
    let _server = spawn_local(Server::with_listener(listener).cfg(cfg).serve(app));
    let conn = h2_conn(&core, addr).await;
    let head = req_head("POST", "/");
    let mut slow = conn.start_request(&head, false).await.expect("slow stream");
    sleep(Duration::from_millis(60)).await;
    slow
      .send_data(LocalBuf::from_static(b"x"), false)
      .await
      .expect("partial body");
    let mut other = conn
      .start_request(&head, false)
      .await
      .expect("second stream");
    let result = timeout(Duration::from_millis(70), slow.recv_head())
      .await
      .expect("body deadline");
    assert!(matches!(
      result,
      Err(ReqError::H2 {
        code: CODE_CANCEL,
        ..
      })
    ));
    other
      .send_data(LocalBuf::from_static(b"y"), true)
      .await
      .expect("complete body");
    assert_eq!(other.recv_head().await.expect("response").status(), 200);
  });
}

#[test]
fn reset_drops_the_route_future_and_releases_its_permit() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(driver);
    let (listener, addr) = bind(&core).await;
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
    let cfg = SrvCfg::new().with_max_stream_limit(1);
    let _server = spawn_local(Server::with_listener(listener).cfg(cfg).serve(app));
    let conn = h2_conn(&core, addr).await;
    let stream = conn
      .start_request(&req_head("GET", "/hold"), true)
      .await
      .expect("stream");
    assert!(wait_until(&started).await);
    drop(stream);
    for _ in 0..WAIT_TURN_CNT {
      if Rc::strong_count(&started) == 2 {
        break;
      }
      yield_now().await;
    }
    assert_eq!(Rc::strong_count(&started), 2);
    let mut next = conn
      .start_request(&req_head("GET", "/"), true)
      .await
      .expect("next");
    assert_eq!(next.recv_head().await.expect("response").status(), 200);
  });
}

#[test]
fn expiring_last_body_disarms_idle_timeout_during_another_route() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(driver);
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/slow", || async {
      sleep(Duration::from_millis(300)).await;
      Response::ok("done")
    });
    let cfg = SrvCfg::new()
      .with_body_timeout(Duration::from_millis(50))
      .with_read_timeout(Some(Duration::from_millis(100)));
    let _server = spawn_local(Server::with_listener(listener).cfg(cfg).serve(app));
    let conn = h2_conn(&core, addr).await;
    let mut route = conn
      .start_request(&req_head("GET", "/slow"), true)
      .await
      .expect("route");
    let mut partial = conn
      .start_request(&req_head("POST", "/"), false)
      .await
      .expect("partial");
    assert!(matches!(
      partial.recv_head().await,
      Err(ReqError::H2 {
        code: CODE_CANCEL,
        ..
      })
    ));
    assert_eq!(
      route.recv_head().await.expect("slow response").status(),
      200
    );
    assert_eq!(read_body(&mut route).await, b"done");
  });
}
