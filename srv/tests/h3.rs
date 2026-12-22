#![cfg(feature = "h3")]
//! Dual-stack HTTP/1.1, HTTP/2 and HTTP/3 server behaviour, RPC over HTTP/3,
//! `Alt-Svc` injection and the hot-restart generation switch.

use std::{
  cell::{Cell, RefCell},
  future::{Future, pending},
  net::SocketAddr,
  rc::Rc,
  sync::Arc,
  time::{Duration, Instant},
};

use hio_buf::LocalBuf;
#[cfg(feature = "compress")]
use hio_compress::{
  BuiltinCodec, CodecChain, DecodeLimit, Encoding, NoCodec, OneShotEncoder, StreamDecoder,
  zstd::{ZstdCfg, ZstdCodec},
};
use hio_exec::{Executor, sleep, spawn_local, timeout};
#[cfg(feature = "compress")]
use hio_h3::HeaderField;
use hio_h3::{DATA, H3ClientConn, H3ConnCfg, HEADERS, RequestHead, code};
use hio_http_base::vocab::StatusCode;
#[cfg(target_os = "linux")]
use hio_linux::{LinuxDriver as PlatDriver, LinuxWake as PlatWake};
#[cfg(target_os = "macos")]
use hio_mac::{MacDriver as PlatDriver, MacWake as PlatWake};
use hio_net::NetCore;
use hio_quic::{ClientCfg, Endpoint, EndpointCfg, Error as QuicError, ServerCfg, crypto::provider};
use hio_quic_dcid::{CORE_SLOT_CNT, DcidRoute, GEN_CNT};
use hio_req::{AlpnPolicy, Client};
use hio_restart::{BpfProg, SimCtx};
use hio_signal::ShutdownFlag;
#[cfg(feature = "compress")]
use hio_srv::{CompressCfg, CompressLayer};
use hio_srv::{H3Cfg, Response, Router, Server, Service, SrvCfg, StreamBody};
#[cfg(feature = "compress")]
use hio_sync::Notify;
use hio_trait::{DriverCfg, IoResult};
use hio_udp::UdpSock;

thread_local! {
  static CURRENT_NET: RefCell<Option<NetCore<PlatDriver>>> = const { RefCell::new(None) };
}

struct NetGuard(Option<NetCore<PlatDriver>>);

impl Drop for NetGuard {
  fn drop(&mut self) {
    let prev = self.0.take();
    CURRENT_NET.with(|slot| {
      *slot.borrow_mut() = prev;
    });
  }
}

struct Runtime {
  driver: Rc<PlatDriver>,
  _wake: PlatWake,
}

impl Runtime {
  fn new() -> IoResult<Self> {
    let (driver, wake) = PlatDriver::new(&DriverCfg::new())?;
    Ok(Self {
      driver,
      _wake: wake,
    })
  }

  fn block_on<F: Future>(&self, fut: F) -> F::Output {
    let core = NetCore::new(Rc::clone(&self.driver));
    let prev = CURRENT_NET.with(|slot| slot.borrow_mut().replace(core));
    let _guard = NetGuard(prev);
    Executor::new(Rc::clone(&self.driver)).block_on(fut)
  }
}

fn current_net_core() -> NetCore<PlatDriver> {
  CURRENT_NET.with(|slot| {
    slot
      .borrow()
      .as_ref()
      .expect("current_net_core called outside Runtime::block_on")
      .clone()
  })
}
use rustls::{
  ClientConfig, RootCertStore, ServerConfig,
  pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};

/// Server name carried by the generated certificate.
const SERVER_NAME: &str = "localhost";

/// ALPN protocol of HTTP/3.
const ALPN: &[u8] = hio_h3::ALPN_H3;

/// Builds a self-signed client/server pair with the HTTP/3 ALPN.
#[expect(
  clippy::disallowed_types,
  reason = "rustls QUIC configuration is shared through Arc"
)]
fn tls_pair() -> (Arc<ClientConfig>, Arc<ServerConfig>) {
  let cert_der = CertificateDer::from(hio_fixture::LOCALHOST_CERT_DER);
  let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(hio_fixture::KEY_DER));
  let mut root = RootCertStore::empty();
  root.add(cert_der.clone()).expect("trust anchor");
  let mut client = ClientConfig::builder_with_provider(Arc::new(provider()))
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_root_certificates(root)
    .with_no_client_auth();
  client.alpn_protocols = vec![ALPN.to_vec()];
  let mut server = ServerConfig::builder_with_provider(Arc::new(provider()))
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_no_client_auth()
    .with_single_cert(vec![cert_der], key)
    .expect("server configuration");
  server.alpn_protocols = vec![ALPN.to_vec()];
  (Arc::new(client), Arc::new(server))
}

/// Request head helper for the HTTP/3 client.
fn h3_head(method: &str, path: &str) -> RequestHead {
  RequestHead {
    method: LocalBuf::copy_from_slice(method.as_bytes()),
    scheme: Some(LocalBuf::from_static(b"https")),
    authority: Some(LocalBuf::from_static(SERVER_NAME.as_bytes())),
    path: Some(LocalBuf::copy_from_slice(path.as_bytes())),
    field_li: Vec::new(),
    content_length: None,
  }
}

/// Appends one QUIC variable-length integer.
fn put_varint(out: &mut Vec<u8>, val: u64) {
  if val < 1 << 6 {
    out.push(val as u8);
  } else if val < 1 << 14 {
    out.extend_from_slice(&((val as u16) | 0x4000).to_be_bytes());
  } else if val < 1 << 30 {
    out.extend_from_slice(&((val as u32) | 0x8000_0000).to_be_bytes());
  } else {
    out.extend_from_slice(&(val | 0xc000_0000_0000_0000).to_be_bytes());
  }
}

/// Appends one QPACK prefixed integer.
fn put_qpack_int(out: &mut Vec<u8>, val: u64, prefix: u8, first: u8) {
  let mask = (1_u16 << prefix) - 1;
  if val < u64::from(mask) {
    out.push(first | val as u8);
    return;
  }
  out.push(first | mask as u8);
  let mut rest = val - u64::from(mask);
  while rest >= 128 {
    out.push((rest as u8 & 0x7f) | 0x80);
    rest >>= 7;
  }
  out.push(rest as u8);
}

/// Appends one frame.
fn put_frame(out: &mut Vec<u8>, ty: u64, payload: &[u8]) {
  put_varint(out, ty);
  put_varint(out, payload.len() as u64);
  out.extend_from_slice(payload);
}

/// Reads one QUIC variable-length integer, advancing `pos`.
fn read_varint(buf: &[u8], pos: &mut usize) -> u64 {
  let first = buf[*pos];
  let len = 1_usize << (first >> 6);
  let mut val = u64::from(first & 0x3f);
  for i in 1..len {
    val = (val << 8) | u64::from(buf[*pos + i]);
  }
  *pos += len;
  val
}

/// One literal name and value pair.
type FieldPair<'a> = (&'a [u8], &'a [u8]);

/// Builds a QPACK field section with literal names and no dynamic reference.
fn field_section(field_li: &[FieldPair<'_>]) -> Vec<u8> {
  let mut out = vec![0, 0];
  for (name, value) in field_li {
    put_qpack_int(&mut out, name.len() as u64, 3, 0x20);
    out.extend_from_slice(name);
    put_qpack_int(&mut out, value.len() as u64, 7, 0x00);
    out.extend_from_slice(value);
  }
  out
}

/// Waits until `cond` holds or the loop budget expires.
async fn wait_until(cond: impl Fn() -> bool) {
  for _ in 0..200 {
    if cond() {
      return;
    }
    sleep(Duration::from_millis(5)).await;
  }
}

#[test]
fn dual_stack_serves_h1_h2_h3_with_alt_svc() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let flag = ShutdownFlag::new();
    let server = Server::on(current_net_core(), "127.0.0.1:0")
      .expect("bind")
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_secs(5)))
      .with_shutdown_flag(flag.clone());
    let addr = server.local_addr().expect("local address");
    let port = addr.port();
    let server = server.with_alt_svc(port);
    let (client_tls, server_tls) = tls_pair();
    let h3 = H3Cfg::new(
      addr,
      ServerCfg {
        cfg: EndpointCfg::default().with_identity(DcidRoute::new(0, 0)),
        tls: server_tls,
      },
    );
    let server_task = spawn_local(async move {
      server
        .serve_h3(
          Router::new()
            .get("/echo", || async { Response::ok("hello") })
            .get("/upper", || async {
              Response::ok("upper")
                .header("X-Upper", "Yes")
                .header("alt-svc", "custom")
            })
            .get("/deferred", || async {
              let (tx, body) = StreamBody::channel(2);
              spawn_local(async move {
                tx.set_cookie("sid=token");
                if tx.write_head().await.is_err() {
                  return;
                }
                let _ = tx.send("chunk").await;
              })
              .detach();
              Response::stream_deferred(body)
            })
            .get("/long", || async {
              let (tx, body) = StreamBody::channel(2);
              spawn_local(async move {
                for _ in 0..4 {
                  if tx.send("chunk").await.is_err() {
                    return;
                  }
                  sleep(Duration::from_millis(10)).await;
                }
              })
              .detach();
              Response::stream(body)
            }),
          h3,
        )
        .await
        .expect("dual-stack server");
    });

    // HTTP/1.1 and HTTP/2 over TCP.
    let core = current_net_core();
    let h1 = Client::builder(Rc::clone(core.driver_rc()))
      .with_alpn(AlpnPolicy::Http1Only)
      .build()
      .expect("h1 client");
    let h1_resp = h1
      .get(format!("http://{addr}/echo"))
      .send()
      .await
      .expect("h1 response");
    assert_eq!(h1_resp.status().as_u16(), 200);
    assert_eq!(
      h1_resp.into_buf().await.expect("h1 body").as_slice(),
      b"hello"
    );
    #[cfg(feature = "h2")]
    {
      let h2 = Client::builder(Rc::clone(core.driver_rc()))
        .with_alpn(AlpnPolicy::H2PriorKnowledge)
        .build()
        .expect("h2 client");
      let h2_resp = h2
        .get(format!("http://{addr}/echo"))
        .send()
        .await
        .expect("h2 response");
      assert_eq!(h2_resp.status().as_u16(), 200);
      let h2_alt = h2_resp.header("alt-svc").expect("h2 alt-svc").to_owned();
      assert!(h2_alt.contains(&format!("h3=\":{port}\"")));
      assert_eq!(
        h2_resp.into_buf().await.expect("h2 body").as_slice(),
        b"hello"
      );
    }

    // HTTP/3 over UDP on the same port.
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
      .expect("h3 handshake timeout")
      .expect("h3 handshake");
    let h3 = H3ClientConn::connect(conn, H3ConnCfg::default())
      .await
      .expect("h3 client");
    let resp = h3
      .request(h3_head("GET", "/echo"), b"")
      .await
      .expect("h3 response");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"hello");
    assert!(
      resp
        .header_li
        .iter()
        .any(|field| field.name.as_slice() == b"alt-svc"
          && field.value.windows(4).any(|win| win == b"h3=\""))
    );

    // A handler field is lower-cased and a handler-owned `alt-svc` is not
    // duplicated by the server-level advertisement.
    let resp = h3
      .request(h3_head("GET", "/upper"), b"")
      .await
      .expect("upper response");
    assert!(
      resp
        .header_li
        .iter()
        .any(|field| field.name.as_slice() == b"x-upper" && field.value.as_slice() == b"Yes")
    );
    let alt_li: Vec<&[u8]> = resp
      .header_li
      .iter()
      .filter(|field| field.name.as_slice() == b"alt-svc")
      .map(|field| field.value.as_slice())
      .collect();
    assert_eq!(alt_li, vec![b"custom".as_slice()]);

    // A deferred head is released for HEAD, so the status and cookie reach the
    // client while the body stays empty.
    let mut reader = h3
      .open_request(h3_head("HEAD", "/deferred"), b"")
      .await
      .expect("deferred head request");
    let (status, header_li) = reader.recv_head().await.expect("deferred head");
    assert_eq!(status, 200);
    assert!(
      header_li.iter().any(
        |field| field.name.as_slice() == b"set-cookie" && field.value.starts_with(b"sid=token")
      )
    );
    assert!(
      reader
        .read_all(1 << 20)
        .await
        .expect("head body")
        .is_empty()
    );

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(10), server_task).await;
  });
}

#[test]
fn restart_generation_routes_old_streams_and_sends_goaway() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let flag = ShutdownFlag::new();
    let server = Server::on(current_net_core(), "127.0.0.1:0")
      .expect("bind")
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_secs(5)))
      .with_shutdown_flag(flag.clone());
    let addr = server.local_addr().expect("local address");
    let (client_tls, server_tls) = tls_pair();
    let h3 = H3Cfg::new(
      addr,
      ServerCfg {
        cfg: EndpointCfg::default()
          .with_identity(DcidRoute::new(0, 0))
          .with_drain_ms(5_000),
        tls: server_tls,
      },
    );
    let server_task = spawn_local(async move {
      server
        .serve_h3(
          Router::new()
            .get("/echo", || async { Response::ok("hello") })
            .get("/upper", || async {
              Response::ok("upper")
                .header("X-Upper", "Yes")
                .header("alt-svc", "custom")
            })
            .get("/deferred", || async {
              let (tx, body) = StreamBody::channel(2);
              spawn_local(async move {
                tx.set_cookie("sid=token");
                if tx.write_head().await.is_err() {
                  return;
                }
                let _ = tx.send("chunk").await;
              })
              .detach();
              Response::stream_deferred(body)
            })
            .get("/long", || async {
              let (tx, body) = StreamBody::channel(2);
              spawn_local(async move {
                for _ in 0..4 {
                  if tx.send("chunk").await.is_err() {
                    return;
                  }
                  sleep(Duration::from_millis(10)).await;
                }
              })
              .detach();
              Response::stream(body)
            }),
          h3,
        )
        .await
        .expect("server");
    });
    let client = Endpoint::client(
      UdpSock::bind(current_net_core(), "127.0.0.1:0").expect("client socket"),
      ClientCfg {
        cfg: EndpointCfg::default(),
        tls: client_tls,
      },
    )
    .expect("client endpoint");
    let client = Rc::new(client);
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
    let h3 = H3ClientConn::connect(conn, H3ConnCfg::default())
      .await
      .expect("h3 client");
    let mut reader = h3
      .open_request(h3_head("GET", "/long"), b"")
      .await
      .expect("long request");
    let (status, _) = reader.recv_head().await.expect("long head");
    assert_eq!(status, 200);
    let first = reader
      .next_chunk(4096)
      .await
      .expect("first chunk")
      .expect("chunk present");
    assert_eq!(first, b"chunk");

    // The old generation drains: GOAWAY stops new streams while accepted bytes
    // keep flowing until the stream ends.
    flag.set();
    let body = reader.read_all(1 << 20).await.expect("remaining body");
    assert_eq!(body, b"chunkchunkchunk");
    wait_until(|| h3.goaway_id().is_some()).await;
    assert!(h3.goaway_id().is_some(), "client did not observe GOAWAY");
    let _ = timeout(Duration::from_secs(10), server_task).await;
    client_flag.set();

    // The kernel routing program sends short-header packets of the old
    // generation back to the old core and new long-header packets to the active
    // generation.
    assert_generation_routing();
  });
}

/// Checks the eBPF routing decision for one restart generation switch.
fn assert_generation_routing() {
  let dcid = DcidRoute::new(0, 3);
  let mut payload = vec![0_u8; 8];
  payload.extend_from_slice(&[0x40]);
  payload.extend_from_slice(&dcid.encode_prefix());
  let prog = BpfProg::reuseport_route(3, 4);
  let ctx = SimCtx {
    ip_protocol: 17,
    payload: &payload,
    hash: 3,
    active_gen: 1,
    core_cnt: 4,
  };
  assert_eq!(prog.simulate(&ctx), Some(3), "old short header must stay");

  let mut initial = vec![0_u8; 8];
  initial.extend_from_slice(&[0xc0]);
  initial.extend_from_slice(&dcid.encode_prefix());
  let ctx = SimCtx {
    ip_protocol: 17,
    payload: &initial,
    hash: 3,
    active_gen: 1,
    core_cnt: 4,
  };
  let chosen = prog.simulate(&ctx).expect("new initial routed");
  assert!(
    chosen >= u32::from(GEN_CNT - 1) * CORE_SLOT_CNT,
    "new Initial must reach the active generation"
  );
}

/// Starts a dual-stack server with `app` and `cfg`.
#[expect(
  clippy::disallowed_types,
  reason = "rustls QUIC configuration is shared through Arc"
)]
async fn start_app<C>(
  app: Router<(), C>,
  cfg: SrvCfg,
) -> (
  SocketAddr,
  ShutdownFlag,
  hio_exec::JoinHandle<()>,
  Arc<ClientConfig>,
)
where
  C: Service<()> + 'static,
{
  let flag = ShutdownFlag::new();
  let server = Server::on(current_net_core(), "127.0.0.1:0")
    .expect("bind")
    .cfg(cfg)
    .with_shutdown_flag(flag.clone());
  let addr = server.local_addr().expect("local address");
  let (client_tls, server_tls) = tls_pair();
  let h3 = H3Cfg::new(
    addr,
    ServerCfg {
      cfg: EndpointCfg::default().with_identity(DcidRoute::new(0, 0)),
      tls: server_tls,
    },
  );
  let task = spawn_local(async move {
    server.serve_h3(app, h3).await.expect("server");
  });
  (addr, flag, task, client_tls)
}

/// Starts a dual-stack server with `cfg` and one `GET /echo` route.
#[expect(
  clippy::disallowed_types,
  reason = "rustls QUIC configuration is shared through Arc"
)]
async fn start_echo(
  cfg: SrvCfg,
) -> (
  SocketAddr,
  ShutdownFlag,
  hio_exec::JoinHandle<()>,
  Arc<ClientConfig>,
) {
  start_app(
    Router::new().get("/echo", || async { Response::ok("hello") }),
    cfg,
  )
  .await
}

/// Dials the dual-stack server over HTTP/3.
#[expect(
  clippy::disallowed_types,
  reason = "rustls QUIC configuration is shared through Arc"
)]
async fn connect_h3(
  addr: SocketAddr,
  client_tls: Arc<ClientConfig>,
) -> (hio_h3::H3ClientConn, ShutdownFlag) {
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
  let flag = ShutdownFlag::new();
  spawn_local({
    let client = Rc::clone(&client);
    let flag = flag.clone();
    async move {
      let _ = client.run(&flag).await;
    }
  })
  .detach();
  let conn = timeout(Duration::from_secs(10), client.connect(addr, SERVER_NAME))
    .await
    .expect("handshake timeout")
    .expect("handshake");
  let h3 = H3ClientConn::connect(conn, H3ConnCfg::default())
    .await
    .expect("h3 client");
  (h3, flag)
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
    let (addr, flag, server_task, client_tls) = start_app(app, SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;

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
fn h3_max_body_len_is_enforced() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let (addr, flag, server_task, client_tls) =
      start_echo(SrvCfg::new().with_max_body_len(4)).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;
    let result = timeout(
      Duration::from_secs(5),
      h3.request(h3_head("POST", "/echo"), &[7; 16]),
    )
    .await
    .expect("body-limit timeout");
    assert!(result.is_err(), "an oversized body must fail the request");

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn h3_read_timeout_leaves_an_idle_connection_open() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let (addr, flag, server_task, client_tls) =
      start_echo(SrvCfg::new().with_read_timeout(Some(Duration::from_millis(300)))).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;
    // The handshake and both SETTINGS are done; no request stream is opened.
    // `read_timeout` must not turn into a connection idle timeout.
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
    let (addr, flag, server_task, client_tls) =
      start_echo(SrvCfg::new().with_read_timeout(Some(Duration::from_millis(50)))).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;
    let stream = h3.conn().open_bidi().await.expect("open bidi");
    // One byte of the frame type opens the stream and then stalls.
    stream.send(&[1]).await.expect("partial frame");
    for _ in 0..200 {
      if h3.conn().close_reason().is_some() {
        break;
      }
      sleep(Duration::from_millis(10)).await;
    }
    assert!(
      h3.conn().close_reason().is_some(),
      "a stalled request head must hit the read timeout"
    );

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn h3_settings_timeout_closes_a_silent_peer() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let (addr, flag, server_task, client_tls) =
      start_echo(SrvCfg::new().with_read_timeout(Some(Duration::from_millis(50)))).await;
    // A raw QUIC client opens a request stream but never the HTTP/3 control
    // stream, so the server can only leave `wait_peer_ready` by timing out.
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

    timeout(Duration::from_secs(5), async {
      while conn.close_reason().is_none() {
        sleep(Duration::from_millis(10)).await;
      }
    })
    .await
    .expect("the server must close a peer that never sends SETTINGS");

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn head_timeout_bounds_a_dripped_request_head() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let (addr, flag, server_task, client_tls) = start_echo(
      SrvCfg::new()
        .with_head_timeout(Duration::from_millis(100))
        .with_read_timeout(Some(Duration::from_secs(2))),
    )
    .await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;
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
    timeout(Duration::from_secs(5), async {
      while h3.conn().close_reason().is_none() {
        sleep(Duration::from_millis(10)).await;
      }
    })
    .await
    .expect("the head budget must close a dripped request head");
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
    let (addr, flag, server_task, client_tls) = start_echo(
      SrvCfg::new()
        .with_head_timeout(Duration::from_millis(100))
        .with_read_timeout(Some(Duration::from_secs(2))),
    )
    .await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;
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
    timeout(Duration::from_secs(5), async {
      while h3.conn().close_reason().is_none() {
        sleep(Duration::from_millis(10)).await;
      }
    })
    .await
    .expect("the head budget must close a QPACK-blocked head");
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
    let (addr, flag, server_task, client_tls) = start_app(
      app,
      SrvCfg::new()
        .with_head_timeout(Duration::from_millis(60))
        .with_read_timeout(Some(Duration::from_secs(2))),
    )
    .await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;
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
    let (addr, flag, server_task, client_tls) =
      start_echo(SrvCfg::new().with_drain_timeout(drain)).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;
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
    for _ in 0..200 {
      if h3.conn().close_reason().is_some() {
        break;
      }
      sleep(Duration::from_millis(10)).await;
    }
    assert!(
      h3.conn().close_reason().is_some(),
      "the client must observe the QUIC close before serve_h3 returns"
    );
    client_flag.set();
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
    let (addr, flag, server_task, client_tls) = start_app(app, SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;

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

/// Reads the process signal mask installed by `signal(SIG...)` handlers.
#[cfg(target_os = "linux")]
fn caught_signal_mask() -> u64 {
  use std::fs;
  let status = fs::read_to_string("/proc/self/status").expect("process status");
  let raw = status
    .lines()
    .find_map(|line| line.strip_prefix("SigCgt:"))
    .expect("SigCgt line")
    .trim();
  u64::from_str_radix(raw, 16).expect("hex signal mask")
}

#[test]
#[cfg(target_os = "linux")]
fn serve_h3_without_flag_does_not_arm_signals() {
  // nextest runs every case in its own process, so no sibling test has armed a
  // signal handler before this point.
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let server = Server::on(current_net_core(), "127.0.0.1:0").expect("bind");
    let addr = server.local_addr().expect("local address");
    let (_, server_tls) = tls_pair();
    let h3 = H3Cfg::new(
      addr,
      ServerCfg {
        cfg: EndpointCfg::default().with_identity(DcidRoute::new(0, 0)),
        tls: server_tls,
      },
    );
    let task = spawn_local(async move {
      let _ = server
        .serve_h3(Router::new().get("/", || async { Response::ok("ok") }), h3)
        .await;
    });
    // Let `serve_h3` reach the TCP accept loop before inspecting the mask.
    sleep(Duration::from_millis(100)).await;
    let mask = caught_signal_mask();
    assert_eq!(mask & (1 << (1 - 1)), 0, "SIGINT must stay unhandled");
    assert_eq!(mask & (1 << (14 - 1)), 0, "SIGTERM must stay unhandled");
    task.abort();
  });
}

/// Body long enough to pass the default compression threshold.
#[cfg(feature = "compress")]
const BIG: &str = "abcdefghijklmnopqrstuvwxyz0123456789abcdefghijklmnopqrstuvwxyz0123456789";

/// Repeats [`BIG`] to a multi-kilobyte payload.
#[cfg(feature = "compress")]
fn big_body() -> String {
  BIG.repeat(1024)
}

/// Decodes one body with the coding named on the wire.
#[cfg(feature = "compress")]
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

/// Encodes `src` with one built-in coding.
#[cfg(feature = "compress")]
fn encode(encoding: Encoding, src: &[u8]) -> Vec<u8> {
  let mut encoder = BuiltinCodec::for_encoding(encoding)
    .expect("built-in codec")
    .one_shot()
    .expect("one-shot encoder");
  let mut out = Vec::new();
  encoder.compress_into(src, &mut out).expect("encode");
  out
}

/// One literal request field used by [`head_with`].
#[cfg(feature = "compress")]
type FieldSpec = (&'static [u8], &'static [u8]);

/// Builds a request head carrying extra regular fields.
#[cfg(feature = "compress")]
fn head_with(method: &str, path: &str, field_li: &[FieldSpec]) -> RequestHead {
  let mut head = h3_head(method, path);
  for &(name, value) in field_li {
    head.field_li.push(HeaderField::new(
      LocalBuf::from_static(name),
      LocalBuf::copy_from_slice(value),
    ));
  }
  head
}

/// Returns one response field by case-insensitive name.
#[cfg(feature = "compress")]
fn resp_header<'a>(resp: &'a hio_h3::H3Response, name: &str) -> Option<&'a [u8]> {
  resp
    .header_li
    .iter()
    .find(|field| field.name.as_slice().eq_ignore_ascii_case(name.as_bytes()))
    .map(|field| field.value.as_slice())
}

/// Whether a response varies on `Accept-Encoding`.
#[cfg(feature = "compress")]
fn varies_on_accept_encoding(resp: &hio_h3::H3Response) -> bool {
  resp_header(resp, "vary").is_some_and(|vary| {
    String::from_utf8_lossy(vary)
      .to_ascii_lowercase()
      .contains("accept-encoding")
  })
}

#[cfg(feature = "compress")]
#[path = "support/negotiation.rs"]
mod negotiation;

#[cfg(feature = "compress")]
#[test]
fn h3_negotiates_all_field_lines() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let app = Router::new().get("/big", || async {
      Response::text(StatusCode::OK, negotiation::plain())
    });
    let (addr, flag, server_task, client_tls) = start_app(app, SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;
    for &(value_li, expected) in negotiation::CASE_LI {
      let field_li = value_li
        .iter()
        .map(|val| (b"accept-encoding".as_slice(), val.as_bytes()))
        .collect::<Vec<_>>();
      let head = head_with("GET", "/big", &field_li);
      let resp = h3.request(head, b"").await.expect("response");
      assert_eq!(resp.status, 200);
      assert_eq!(
        resp_header(&resp, "content-encoding"),
        expected.map(str::as_bytes)
      );
      negotiation::check_body(expected, &resp.body);
    }
    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[cfg(feature = "compress")]
#[test]
fn h3_negotiates_compression_and_weakens_etag() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let app = Router::new().get("/big", || async {
      Response::text(StatusCode::OK, BIG.repeat(1024))
        .header("content-type", "text/plain")
        .header("etag", "\"v1\"")
    });
    let (addr, flag, server_task, client_tls) = start_app(app, SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;

    let head = head_with(
      "GET",
      "/big",
      &[(b"accept-encoding", b"gzip, deflate, br, zstd")],
    );
    let resp = h3.request(head, b"").await.expect("big response");
    assert_eq!(resp.status, 200);
    assert_eq!(
      resp_header(&resp, "content-encoding"),
      Some(b"zstd".as_slice())
    );
    assert!(varies_on_accept_encoding(&resp));
    assert_eq!(resp_header(&resp, "etag"), Some(b"W/\"v1\"".as_slice()));
    assert_eq!(decode("zstd", &resp.body), big_body().into_bytes());

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[cfg(feature = "compress")]
#[test]
fn h3_vary_tracks_negotiation_not_the_request() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let app = Router::new()
      .get("/big", || async {
        Response::text(StatusCode::OK, BIG.repeat(1024)).header("content-type", "text/plain")
      })
      .get("/small", || async {
        Response::text(StatusCode::OK, "small body")
      });
    let (addr, flag, server_task, client_tls) = start_app(app, SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;

    // No coding was offered: the body stays plain, but the response entered
    // negotiation so a shared cache must still key on the field.
    let resp = h3
      .request(h3_head("GET", "/big"), b"")
      .await
      .expect("big response");
    assert_eq!(resp.status, 200);
    assert_eq!(resp_header(&resp, "content-encoding"), None);
    assert!(varies_on_accept_encoding(&resp));
    assert_eq!(resp.body, BIG.repeat(1024).into_bytes());

    // A body below the threshold never negotiates, so it emits no `Vary`.
    let head = head_with("GET", "/small", &[(b"accept-encoding", b"zstd")]);
    let resp = h3.request(head, b"").await.expect("small response");
    assert_eq!(resp.status, 200);
    assert_eq!(resp_header(&resp, "content-encoding"), None);
    assert_eq!(resp_header(&resp, "vary"), None);
    assert_eq!(resp.body, b"small body");

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[cfg(feature = "compress")]
#[test]
fn h3_ineligible_responses_carry_no_vary() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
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
    let (addr, flag, server_task, client_tls) = start_app(app, cfg).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;

    for path in ["/small", "/skip", "/png"] {
      let head = head_with("GET", path, &[(b"accept-encoding", b"zstd")]);
      let resp = h3.request(head, b"").await.expect("path response");
      assert_eq!(resp.status, 200, "{path}");
      assert_eq!(resp_header(&resp, "content-encoding"), None, "{path}");
      assert_eq!(resp_header(&resp, "vary"), None, "{path}");
    }

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[cfg(feature = "compress")]
#[test]
fn h3_disabled_compression_leaves_headers_untouched() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let app = Router::new().get("/big", || async {
      Response::text(StatusCode::OK, BIG.repeat(1024)).header("content-type", "text/plain")
    });
    let cfg = SrvCfg::new().with_compress(CompressCfg::disabled());
    let (addr, flag, server_task, client_tls) = start_app(app, cfg).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;

    let head = head_with("GET", "/big", &[(b"accept-encoding", b"zstd")]);
    let resp = h3.request(head, b"").await.expect("big response");
    assert_eq!(resp.status, 200);
    assert_eq!(resp_header(&resp, "content-encoding"), None);
    assert_eq!(resp_header(&resp, "vary"), None);
    assert_eq!(resp.body, big_body().into_bytes());

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[cfg(feature = "compress")]
#[test]
fn h3_deferred_short_stream_collapses_to_content_length() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let app = Router::new().get("/deferred", || async {
      let (tx, body) = StreamBody::channel(4);
      spawn_local(async move {
        let _ = tx.send(BIG.repeat(512).into_bytes()).await;
        let _ = tx.send(BIG.repeat(512).into_bytes()).await;
      })
      .detach();
      Response::stream_deferred(body)
    });
    let (addr, flag, server_task, client_tls) = start_app(app, SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;

    let head = head_with("GET", "/deferred", &[(b"accept-encoding", b"zstd")]);
    let resp = h3.request(head, b"").await.expect("deferred response");
    assert_eq!(resp.status, 200);
    assert_eq!(
      resp_header(&resp, "content-encoding"),
      Some(b"zstd".as_slice())
    );
    assert_eq!(
      resp_header(&resp, "content-length").map(|len| str::from_utf8(len).unwrap().parse::<usize>()),
      Some(Ok(resp.body.len()))
    );
    assert_eq!(decode("zstd", &resp.body), big_body().into_bytes());

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[cfg(feature = "compress")]
#[test]
fn h3_streaming_flushes_before_the_sender_closes() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let release = Rc::new(Notify::new());
    let app = Router::new().get("/live", {
      let release = Rc::clone(&release);
      move || {
        let release = Rc::clone(&release);
        async move {
          let (tx, body) = StreamBody::channel(4);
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
    let (addr, flag, server_task, client_tls) = start_app(app, SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;

    let head = head_with("GET", "/live", &[(b"accept-encoding", b"zstd")]);
    let mut reader = h3.open_request(head, b"").await.expect("live request");
    let (status, header_li) = reader.recv_head().await.expect("live head");
    assert_eq!(status, 200);
    assert!(header_li.iter().any(|field| {
      field.name.as_slice() == b"content-encoding" && field.value.as_slice() == b"zstd"
    }));

    // The sender is still open, so only a per-chunk flush can produce these
    // bytes before the release below.
    let first = timeout(Duration::from_secs(2), reader.next_chunk(4096))
      .await
      .expect("a chunk must reach the client while the sender is open")
      .expect("chunk result")
      .expect("a chunk is present");
    let mut wire = first;

    release.notify_one();
    wire.extend(reader.read_all(1 << 20).await.expect("remaining body"));
    assert_eq!(decode("zstd", &wire), BIG.repeat(32).into_bytes());

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[cfg(feature = "compress")]
#[test]
fn h3_custom_stack_skips_a_deferred_head() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let cfg = CompressCfg::new().with_pref_li(&[Encoding::Zstd]);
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
    let (addr, flag, server_task, client_tls) = start_app(app, SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;

    let head = head_with("GET", "/deferred", &[(b"accept-encoding", b"zstd")]);
    let resp = h3.request(head, b"").await.expect("deferred response");
    assert_eq!(resp.status, 200);
    // A custom stack cannot fix a representation before the head is released,
    // so the deferred body passes through as identity without `Vary`.
    assert_eq!(resp_header(&resp, "content-encoding"), None);
    assert_eq!(resp_header(&resp, "vary"), None);
    assert_eq!(resp.body, BIG.repeat(32).into_bytes());

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

/// An echo app with a `GET /echo` health route and a `POST /echo` body echo.
#[cfg(feature = "compress")]
fn echo_app() -> Router<(), impl Service<()>> {
  Router::new()
    .get("/echo", || async { Response::ok("hello") })
    .post("/echo", |ctx: hio_srv::Ctx<()>| async move {
      Response::from_vec(StatusCode::OK, ctx.body().to_vec())
    })
}

#[cfg(feature = "compress")]
#[test]
fn h3_decodes_every_coding_and_repeated_fields() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let (addr, flag, server_task, client_tls) = start_app(echo_app(), SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;

    const PLAIN: &[u8] = b"hio request body decompression payload";
    // One layer per supported coding.
    for (coding, body) in [
      ("gzip", encode(Encoding::Gzip, PLAIN)),
      ("br", encode(Encoding::Br, PLAIN)),
      ("zstd", encode(Encoding::Zstd, PLAIN)),
    ] {
      let head = head_with("POST", "/echo", &[(b"content-encoding", coding.as_bytes())]);
      let resp = h3.request(head, &body).await.expect("coded response");
      assert_eq!(resp.status, 200, "coding {coding}");
      assert_eq!(resp.body, PLAIN, "coding {coding}");
    }

    // `gzip, zstd` is applied left to right, so it is encoded gzip then zstd
    // and must be decoded in reverse.
    let layered = encode(Encoding::Zstd, &encode(Encoding::Gzip, PLAIN));
    let head = head_with("POST", "/echo", &[(b"content-encoding", b"gzip, zstd")]);
    let resp = h3.request(head, &layered).await.expect("layered response");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, PLAIN);

    // Repeated fields form the same two-layer chain in wire order.
    let head = head_with(
      "POST",
      "/echo",
      &[
        (b"content-encoding", b"gzip"),
        (b"content-encoding", b"zstd"),
      ],
    );
    let resp = h3.request(head, &layered).await.expect("repeated response");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, PLAIN);

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[cfg(feature = "compress")]
#[test]
fn h3_rejects_unknown_coding_and_keeps_serving() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let (addr, flag, server_task, client_tls) = start_app(echo_app(), SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;

    let head = head_with("POST", "/echo", &[(b"content-encoding", b"x-evil")]);
    let resp = h3.request(head, b"payload").await.expect("bad response");
    assert_eq!(resp.status, 415);

    // Only the rejected request stream ends; the QUIC connection keeps serving.
    let resp = h3
      .request(h3_head("GET", "/echo"), b"")
      .await
      .expect("healthy response");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"hello");

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[cfg(feature = "compress")]
#[test]
fn h3_rejects_a_decompression_bomb_and_keeps_serving() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let cfg = SrvCfg::new().with_max_body_len(4096);
    let (addr, flag, server_task, client_tls) = start_app(echo_app(), cfg).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;

    // One MiB of zeros compresses to a few dozen bytes, so only the decoded
    // size can trip the cap.
    let bomb = encode(Encoding::Zstd, &vec![0_u8; 1 << 20]);
    let head = head_with("POST", "/echo", &[(b"content-encoding", b"zstd")]);
    let resp = h3.request(head, &bomb).await.expect("bomb response");
    assert_eq!(resp.status, 413);

    let resp = h3
      .request(h3_head("GET", "/echo"), b"")
      .await
      .expect("healthy response");
    assert_eq!(resp.status, 200);

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[cfg(feature = "compress")]
#[test]
fn h3_rejects_a_corrupt_frame_and_keeps_serving() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let (addr, flag, server_task, client_tls) = start_app(echo_app(), SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;

    let full = encode(Encoding::Gzip, b"corrupt me");
    let head = head_with("POST", "/echo", &[(b"content-encoding", b"gzip")]);
    let resp = h3
      .request(head, &full[..full.len() / 2])
      .await
      .expect("corrupt response");
    assert_eq!(resp.status, 400);

    let resp = h3
      .request(h3_head("GET", "/echo"), b"")
      .await
      .expect("healthy response");
    assert_eq!(resp.status, 200);

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[cfg(feature = "compress")]
#[test]
fn h3_keeps_the_raw_body_when_decoding_is_disabled() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let cfg = SrvCfg::new().with_compress(CompressCfg::new().with_req_decompress(false));
    let (addr, flag, server_task, client_tls) = start_app(echo_app(), cfg).await;
    let (h3, client_flag) = connect_h3(addr, client_tls).await;

    let body = encode(Encoding::Gzip, b"raw body stays coded");
    let head = head_with("POST", "/echo", &[(b"content-encoding", b"gzip")]);
    let resp = h3.request(head, &body).await.expect("raw response");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, body);

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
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
    let (addr, flag, task, tls) = start_echo(cfg).await;
    let (h3, client_flag) = connect_h3(addr, tls).await;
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
    let (addr, flag, task, tls) = start_app(app, cfg).await;
    let (h3, client_flag) = connect_h3(addr, tls).await;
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
