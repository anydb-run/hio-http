//! Shared QUIC/HTTP3 test runtime and endpoint rig for `hio_h3` integration tests.

use core::time::Duration;
use std::{cell::RefCell, future::Future, net::SocketAddr, rc::Rc};

use hio_exec::{Executor, join, spawn_local, timeout};
use hio_h3::ALPN_H3;
#[cfg(target_os = "linux")]
use hio_linux::{LinuxDriver as PlatDriver, LinuxWake as PlatWake};
#[cfg(target_os = "macos")]
use hio_mac::{MacDriver as PlatDriver, MacWake as PlatWake};
use hio_net::NetCore;
use hio_quic::{ClientCfg, Endpoint, EndpointCfg, QuicConn, ServerCfg, crypto::provider};
use hio_quic_dcid::DcidRoute;
use hio_signal::ShutdownFlag;
use hio_trait::{DriverCfg, IoResult};
use hio_udp::UdpSock;
use rustls::{
  ClientConfig, RootCertStore, ServerConfig,
  pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};

/// Server name carried by the localhost test certificate.
pub const SERVER_NAME: &str = "localhost";

thread_local! {
  static CURRENT_NET: RefCell<Option<NetCore<PlatDriver>>> = const { RefCell::new(None) };
}

struct NetGuard(Option<NetCore<PlatDriver>>);

impl Drop for NetGuard {
  fn drop(&mut self) {
    let prev = self.0.take();
    CURRENT_NET.with(|slot| *slot.borrow_mut() = prev);
  }
}

/// Single-core driver and task executor for `hio_h3` integration tests.
pub struct Runtime {
  driver: Rc<PlatDriver>,
  _wake: PlatWake,
}

impl Runtime {
  /// Builds a test runtime backed by the platform driver.
  pub fn new() -> IoResult<Self> {
    let (driver, wake) = PlatDriver::new(&DriverCfg::new())?;
    Ok(Self {
      driver,
      _wake: wake,
    })
  }

  /// Drives `fut` to completion with a thread-local [`NetCore`] active.
  pub fn block_on<F: Future>(&self, fut: F) -> F::Output {
    let core = NetCore::new(Rc::clone(&self.driver));
    let prev = CURRENT_NET.with(|slot| slot.borrow_mut().replace(core));
    let _guard = NetGuard(prev);
    Executor::new(Rc::clone(&self.driver)).block_on(Box::pin(fut))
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

fn any_addr() -> SocketAddr {
  "127.0.0.1:0".parse().expect("loopback address")
}

fn tls_pair() -> (ClientConfig, ServerConfig) {
  let cert_der = CertificateDer::from(hio_fixture::LOCALHOST_CERT_DER);
  let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(hio_fixture::KEY_DER));
  let mut root = RootCertStore::empty();
  root.add(cert_der.clone()).expect("trust anchor");
  let mut client = ClientConfig::builder_with_provider(provider().into())
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_root_certificates(root)
    .with_no_client_auth();
  client.alpn_protocols = vec![ALPN_H3.to_vec()];
  let mut server = ServerConfig::builder_with_provider(provider().into())
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_no_client_auth()
    .with_single_cert(vec![cert_der], key)
    .expect("server configuration");
  server.alpn_protocols = vec![ALPN_H3.to_vec()];
  (client, server)
}

/// Loopback client and server QUIC endpoints plus their event-loop tasks.
pub struct Rig {
  /// Server endpoint.
  pub server: Rc<Endpoint<PlatDriver>>,
  /// Client endpoint.
  pub client: Rc<Endpoint<PlatDriver>>,
  /// Server listening address.
  pub addr: SocketAddr,
  /// Server loop shutdown latch.
  pub server_flag: ShutdownFlag,
  /// Client loop shutdown latch.
  pub client_flag: ShutdownFlag,
}

impl Rig {
  /// Builds both endpoints with optional stream concurrency and window limits.
  pub fn with_cfg(
    bidi_limit: Option<u64>,
    uni_limit: Option<u64>,
    stream_window: Option<u64>,
  ) -> Self {
    let (client_tls, server_tls) = tls_pair();
    let mut server_cfg = EndpointCfg::default().with_identity(DcidRoute::new(0, 0));
    if let (Some(bidi), Some(uni)) = (bidi_limit, uni_limit) {
      server_cfg = server_cfg.with_max_stream(bidi, uni);
    }
    let server = Rc::new(
      Endpoint::server(
        UdpSock::bind(current_net_core(), any_addr()).expect("server socket"),
        ServerCfg {
          cfg: server_cfg,
          tls: server_tls.into(),
        },
      )
      .expect("server endpoint"),
    );

    let mut client_cfg = EndpointCfg::default().with_identity(DcidRoute::new(0, 0));
    if let (Some(bidi), Some(uni)) = (bidi_limit, uni_limit) {
      client_cfg = client_cfg.with_max_stream(bidi, uni);
    }
    if let Some(window) = stream_window {
      client_cfg = client_cfg.with_stream_window(window).with_max_data(4 << 20);
    }
    let client = Rc::new(
      Endpoint::client(
        UdpSock::bind(current_net_core(), any_addr()).expect("client socket"),
        ClientCfg {
          cfg: client_cfg,
          tls: client_tls.into(),
        },
      )
      .expect("client endpoint"),
    );
    let addr = server.local_addr().expect("server address");
    let server_flag = ShutdownFlag::new();
    let client_flag = ShutdownFlag::new();
    for (endpoint, flag) in [
      (Rc::clone(&server), server_flag.clone()),
      (Rc::clone(&client), client_flag.clone()),
    ] {
      spawn_local(async move {
        let _ = endpoint.run(&flag).await;
      })
      .detach();
    }
    Self {
      server,
      client,
      addr,
      server_flag,
      client_flag,
    }
  }

  /// Completes one QUIC handshake.
  pub async fn connect(&self) -> (QuicConn, QuicConn) {
    let pair = timeout(
      Duration::from_secs(10),
      join(
        self.server.accept(),
        self.client.connect(self.addr, SERVER_NAME),
      ),
    )
    .await
    .expect("handshake timed out");
    (
      pair.0.expect("server handshake"),
      pair.1.expect("client handshake"),
    )
  }

  /// Signals both endpoint loops to stop.
  pub fn stop(&self) {
    self.client_flag.set();
    self.server_flag.set();
  }
}
