//! Shared fixtures for the HTTP/3 server suite: the executor runtime, the TLS
//! pair, HTTP/3 frame builders, server startup helpers and close assertions.

use std::{
  cell::RefCell,
  future::Future,
  net::SocketAddr,
  rc::Rc,
  sync::Arc,
  time::{Duration, Instant},
};

use hio_buf::LocalBuf;
use hio_exec::{Executor, JoinHandle, sleep, spawn_local, timeout};
use hio_h3::{H3ClientConn, H3ConnCfg, RequestHead};
#[cfg(target_os = "linux")]
use hio_linux::{LinuxDriver as PlatDriver, LinuxWake as PlatWake};
#[cfg(target_os = "macos")]
use hio_mac::{MacDriver as PlatDriver, MacWake as PlatWake};
use hio_net::NetCore;
use hio_quic::{ClientCfg, Endpoint, EndpointCfg, QuicConn, ServerCfg, crypto::provider};
use hio_quic_dcid::DcidRoute;
use hio_signal::ShutdownFlag;
use hio_srv::{H3Cfg, Response, Router, Server, Service, SrvCfg};
use hio_trait::{DriverCfg, IoResult};
use hio_udp::UdpSock;
use rustls::{
  ClientConfig, RootCertStore, ServerConfig,
  pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};

thread_local! {
  static CURRENT_NET: RefCell<Option<NetCore<PlatDriver>>> = const { RefCell::new(None) };
}

/// Restores the previous network core when one runtime block ends.
struct NetGuard(Option<NetCore<PlatDriver>>);

impl Drop for NetGuard {
  fn drop(&mut self) {
    let prev = self.0.take();
    CURRENT_NET.with(|slot| {
      *slot.borrow_mut() = prev;
    });
  }
}

/// Driver and wake handle shared by every block of one test.
pub(super) struct Runtime {
  driver: Rc<PlatDriver>,
  _wake: PlatWake,
}

impl Runtime {
  /// Creates the platform driver pair.
  pub(super) fn new() -> IoResult<Self> {
    let (driver, wake) = PlatDriver::new(&DriverCfg::new())?;
    Ok(Self {
      driver,
      _wake: wake,
    })
  }

  /// Runs one future on a fresh local executor and network core.
  pub(super) fn block_on<F: Future>(&self, fut: F) -> F::Output {
    let core = NetCore::new(Rc::clone(&self.driver));
    let prev = CURRENT_NET.with(|slot| slot.borrow_mut().replace(core));
    let _guard = NetGuard(prev);
    Executor::new(Rc::clone(&self.driver)).block_on(fut)
  }
}

/// Network core of the running `Runtime::block_on` block.
pub(super) fn current_net_core() -> NetCore<PlatDriver> {
  CURRENT_NET.with(|slot| {
    slot
      .borrow()
      .as_ref()
      .expect("current_net_core called outside Runtime::block_on")
      .clone()
  })
}

/// Server name carried by the generated certificate.
pub(super) const SERVER_NAME: &str = "localhost";

/// ALPN protocol of HTTP/3.
const ALPN: &[u8] = hio_h3::ALPN_H3;

/// Builds a self-signed client/server pair with the HTTP/3 ALPN.
#[expect(
  clippy::disallowed_types,
  reason = "rustls QUIC configuration is shared through Arc"
)]
pub(super) fn tls_pair() -> (Arc<ClientConfig>, Arc<ServerConfig>) {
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
pub(super) fn h3_head(method: &str, path: &str) -> RequestHead {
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
pub(super) fn put_qpack_int(out: &mut Vec<u8>, val: u64, prefix: u8, first: u8) {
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
pub(super) fn put_frame(out: &mut Vec<u8>, ty: u64, payload: &[u8]) {
  put_varint(out, ty);
  put_varint(out, payload.len() as u64);
  out.extend_from_slice(payload);
}

/// Reads one QUIC variable-length integer, advancing `pos`.
pub(super) fn read_varint(buf: &[u8], pos: &mut usize) -> u64 {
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
pub(super) type FieldPair<'a> = (&'a [u8], &'a [u8]);

/// Builds a QPACK field section with literal names and no dynamic reference.
pub(super) fn field_section(field_li: &[FieldPair<'_>]) -> Vec<u8> {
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
pub(super) async fn wait_until(cond: impl Fn() -> bool) {
  for _ in 0..200 {
    if cond() {
      return;
    }
    sleep(Duration::from_millis(5)).await;
  }
}

/// Longest wait for one connection close in this suite.
const CLOSE_WAIT: Duration = Duration::from_secs(5);

/// Waits for the QUIC close cause of `conn`.
///
/// Fails when `what` stays open for the whole [`CLOSE_WAIT`] budget.
pub(super) async fn wait_close(conn: &QuicConn, what: &str) -> (bool, u64, String) {
  let start = Instant::now();
  loop {
    if let Some(reason) = conn.close_reason() {
      return reason;
    }
    assert!(
      start.elapsed() < CLOSE_WAIT,
      "{what} did not close within {CLOSE_WAIT:?}"
    );
    sleep(Duration::from_millis(5)).await;
  }
}

/// Waits for the close cause of `conn` and asserts the HTTP/3 code `want`.
pub(super) async fn expect_close_code(conn: &QuicConn, what: &str, want: u64) {
  let (app, code, reason) = wait_close(conn, what).await;
  assert!(app, "{what} closed without an application error: {reason}");
  assert_eq!(code, want, "{what} closed with {reason}");
}

/// Starts a dual-stack server with `app` and `cfg`.
pub(super) async fn start_app<C>(
  app: Router<(), C>,
  cfg: SrvCfg,
) -> (SocketAddr, ShutdownFlag, JoinHandle<()>)
where
  C: Service<()> + 'static,
{
  let flag = ShutdownFlag::new();
  let server = Server::on(current_net_core(), "127.0.0.1:0")
    .expect("bind")
    .cfg(cfg)
    .with_shutdown_flag(flag.clone());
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
    server.serve_h3(app, h3).await.expect("server");
  });
  (addr, flag, task)
}

/// Starts a dual-stack server with `cfg` and one `GET /echo` route.
pub(super) async fn start_echo(cfg: SrvCfg) -> (SocketAddr, ShutdownFlag, JoinHandle<()>) {
  start_app(
    Router::new().get("/echo", || async { Response::ok("hello") }),
    cfg,
  )
  .await
}

/// Dials the dual-stack server over HTTP/3.
pub(super) async fn connect_h3(addr: SocketAddr) -> (H3ClientConn, ShutdownFlag) {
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
