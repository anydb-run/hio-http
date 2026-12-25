//! Regression tests for HTTP/3 head_active admission bound and drain_stream stop lifecycle (`RL2_07`).

use core::time::Duration;
use std::{cell::RefCell, future::Future, net::SocketAddr, rc::Rc};

use hio_exec::{Executor, sleep, spawn_local, timeout};
use hio_h3::{H3ConnCfg, H3ServerConn, code};
#[cfg(target_os = "linux")]
use hio_linux::{LinuxDriver as PlatDriver, LinuxWake as PlatWake};
#[cfg(target_os = "macos")]
use hio_mac::{MacDriver as PlatDriver, MacWake as PlatWake};
use hio_net::NetCore;
use hio_quic::{
  ClientCfg, Endpoint, EndpointCfg, Error as QuicError, ServerCfg, crypto::provider, varint,
};
use hio_quic_dcid::DcidRoute;
use hio_signal::ShutdownFlag;
use hio_trait::{DriverCfg, IoResult};
use hio_udp::UdpSock;
use rustls::{
  ClientConfig, RootCertStore, ServerConfig,
  pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};

const SERVER_NAME: &str = "localhost";
const ALPN: &[u8] = hio_h3::ALPN_H3;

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
  client.alpn_protocols = vec![ALPN.to_vec()];
  let mut server = ServerConfig::builder_with_provider(provider().into())
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_no_client_auth()
    .with_single_cert(vec![cert_der], key)
    .expect("server configuration");
  server.alpn_protocols = vec![ALPN.to_vec()];
  (client, server)
}

struct Rig {
  server: Rc<Endpoint<PlatDriver>>,
  client: Rc<Endpoint<PlatDriver>>,
  addr: SocketAddr,
  server_flag: ShutdownFlag,
  client_flag: ShutdownFlag,
}

impl Rig {
  fn new(bidi_limit: u64, uni_limit: u64) -> Self {
    let (client_tls, server_tls) = tls_pair();
    let server = Rc::new(
      Endpoint::server(
        UdpSock::bind(current_net_core(), any_addr()).expect("server socket"),
        ServerCfg {
          cfg: EndpointCfg::default()
            .with_identity(DcidRoute::new(0, 0))
            .with_max_stream(bidi_limit, uni_limit),
          tls: server_tls.into(),
        },
      )
      .expect("server endpoint"),
    );
    let client = Rc::new(
      Endpoint::client(
        UdpSock::bind(current_net_core(), any_addr()).expect("client socket"),
        ClientCfg {
          cfg: EndpointCfg::default().with_identity(DcidRoute::new(0, 0)),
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

  fn stop(&self) {
    self.client_flag.set();
    self.server_flag.set();
  }
}

#[test]
fn req_acceptor_rejects_streams_above_head_active_bound() {
  let rt = Runtime::new().expect("runtime");
  rt.block_on(async {
    let rig = Rig::new(128, 32);
    let (server_res, client_res) = hio_exec::join(
      rig.server.accept(),
      rig.client.connect(rig.addr, SERVER_NAME),
    )
    .await;
    let server_conn = server_res.expect("server accept");
    let client_conn = client_res.expect("client connect");

    let srv_cfg = H3ConnCfg {
      head_timeout: Duration::from_secs(10),
      ..H3ConnCfg::default()
    };
    let mut server = H3ServerConn::accept(server_conn, srv_cfg)
      .await
      .expect("h3 accept");

    // Client control stream with empty SETTINGS so server enters head reading.
    let ctrl = client_conn.open_uni().await.expect("ctrl uni");
    let mut settings = Vec::new();
    varint::put(&mut settings, 0x00); // STREAM_CONTROL
    varint::put(&mut settings, 0x04); // SETTINGS frame type
    varint::put(&mut settings, 0x00); // length 0
    ctrl.send(&settings).await.expect("send settings");

    // Park 64 head_task instances by opening 64 bidi streams that withhold HEADERS.
    let mut held = Vec::with_capacity(64);
    for _ in 0..64 {
      let s = client_conn.open_bidi().await.expect("open stalled bidi");
      s.send(&[0x21, 0x00]).await.expect("send grease frame");
      held.push(s);
    }

    // Wait briefly so all 64 streams enter req_acceptor and park inside head_task.
    sleep(Duration::from_millis(50)).await;

    // The 65th stream exceeds max_head_active (= 64) and must be rejected immediately.
    let excess = client_conn.open_bidi().await.expect("open excess bidi");
    excess
      .send(&[0x21, 0x00])
      .await
      .expect("send grease on excess");
    let mut buf = [0_u8; 16];
    let err = timeout(Duration::from_millis(500), excess.recv(&mut buf))
      .await
      .expect("excess stream rejection timeout")
      .expect_err("65th concurrent head must be rejected");
    assert!(
      matches!(err, QuicError::StreamReset(c) if c == code::H3_REQUEST_REJECTED),
      "expected H3_REQUEST_REJECTED, got {err:?}"
    );

    server.stop();
    let drained = timeout(Duration::from_secs(2), server.accept_request())
      .await
      .expect("accept_request stop timeout")
      .expect("accept_request result");
    assert!(drained.is_none());
    rig.stop();
  });
}

#[test]
fn unknown_uni_drain_streams_cap_concurrency_and_exit_on_stop() {
  let rt = Runtime::new().expect("runtime");
  rt.block_on(async {
    let rig = Rig::new(32, 64);
    let (server_res, client_res) = hio_exec::join(
      rig.server.accept(),
      rig.client.connect(rig.addr, SERVER_NAME),
    )
    .await;
    let server_conn = server_res.expect("server accept");
    let client_conn = client_res.expect("client connect");

    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("h3 accept");

    // Client control stream with empty SETTINGS.
    let ctrl = client_conn.open_uni().await.expect("ctrl uni");
    let mut settings = Vec::new();
    varint::put(&mut settings, 0x00);
    varint::put(&mut settings, 0x04);
    varint::put(&mut settings, 0x00);
    ctrl.send(&settings).await.expect("send settings");

    // Open 24 unknown unidirectional streams (type 0x21 = GREASE, > MAX_DRAIN_ACTIVE = 16)
    // and leave them open without FIN.
    let mut uni_li = Vec::with_capacity(24);
    let mut hdr = Vec::new();
    varint::put(&mut hdr, 0x21);
    for _ in 0..24 {
      let s = client_conn.open_uni().await.expect("open unknown uni");
      s.send(&hdr).await.expect("send uni type");
      uni_li.push(s);
    }

    sleep(Duration::from_millis(50)).await;

    // Excess streams above MAX_DRAIN_ACTIVE (= 16) must receive STOP_SENDING immediately.
    let mut rejected = 0usize;
    for s in &uni_li {
      if matches!(
        s.send(&[0x00]).await,
        Err(QuicError::StreamStop(c)) if c == code::H3_NO_ERROR
      ) {
        rejected += 1;
      }
    }
    assert!(
      rejected >= 8,
      "expected at least 8 excess unknown uni streams rejected with STOP_SENDING, got {rejected}"
    );

    // Calling stop() must immediately wake and terminate every remaining drain_stream task,
    // issuing STOP_SENDING(H3_NO_ERROR) on the remaining active streams.
    server.stop();
    sleep(Duration::from_millis(50)).await;
    for s in &uni_li {
      let res = timeout(Duration::from_millis(200), s.send(&[0x00]))
        .await
        .expect("stop_sending check timeout");
      assert!(
        matches!(res, Err(QuicError::StreamStop(_)) | Err(QuicError::Closed)),
        "drain_stream must stop on server.stop(): got {res:?}"
      );
    }

    let drained = timeout(Duration::from_secs(1), server.accept_request())
      .await
      .expect("accept_request stop timeout")
      .expect("accept_request result");
    assert!(drained.is_none());
    rig.stop();
  });
}
