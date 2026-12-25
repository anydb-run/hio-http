//! Regression tests for panic-free HTTP/3 head/body APIs and non-duplicate
//! STOP_SENDING on explicit RequestBody::stop_sending (`R5L2_25`).

use core::time::Duration;
use std::{cell::RefCell, future::Future, net::SocketAddr, rc::Rc};

use hio_exec::{Executor, join, sleep, spawn_local, timeout};
use hio_h3::{H3ConnCfg, H3ServerConn, HEADERS, QpackEncoder, RequestHead, SETTINGS, code};
#[cfg(target_os = "linux")]
use hio_linux::{LinuxDriver as PlatDriver, LinuxWake as PlatWake};
#[cfg(target_os = "macos")]
use hio_mac::{MacDriver as PlatDriver, MacWake as PlatWake};
use hio_net::NetCore;
use hio_quic::{
  ClientCfg, Endpoint, EndpointCfg, Error as QuicError, QuicConn, QuicRecvStream, ServerCfg,
  crypto::provider, varint,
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
const STREAM_CONTROL: u64 = 0x00;
const STREAM_QPACK_ENCODER: u64 = 0x02;
const STREAM_QPACK_DECODER: u64 = 0x03;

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
  fn new() -> Self {
    let (client_tls, server_tls) = tls_pair();
    let server = Rc::new(
      Endpoint::server(
        UdpSock::bind(current_net_core(), any_addr()).expect("server socket"),
        ServerCfg {
          cfg: EndpointCfg::default().with_identity(DcidRoute::new(0, 0)),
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

fn static_post_frame(stream_id: u64) -> Vec<u8> {
  let mut enc = QpackEncoder::new(0, 0);
  let (block, _) = enc.encode(
    stream_id,
    [
      (&b":method"[..], &b"POST"[..]),
      (&b":scheme"[..], &b"https"[..]),
      (&b":authority"[..], &b"localhost"[..]),
      (&b":path"[..], &b"/reject"[..]),
    ],
  );
  let mut frame = Vec::with_capacity(block.len() + 8);
  varint::put(&mut frame, HEADERS);
  varint::put(&mut frame, block.len() as u64);
  frame.extend_from_slice(&block);
  frame
}

async fn accept_server_uni(conn: &QuicConn) -> QuicRecvStream {
  let mut dec = None;
  for _ in 0..3 {
    let stream = conn.accept_uni().await.expect("accept server uni");
    let mut ty = [0_u8; 1];
    let n = stream.recv(&mut ty).await.expect("read uni type");
    assert_eq!(n, 1);
    match u64::from(ty[0]) {
      STREAM_CONTROL | STREAM_QPACK_ENCODER => {}
      STREAM_QPACK_DECODER => dec = Some(stream),
      other => panic!("unexpected uni stream type {other}"),
    }
  }
  dec.expect("decoder uni")
}

#[test]
fn request_head_non_utf8_method_returns_empty_without_panic() {
  let head = RequestHead {
    method: vec![0xff, 0xfe].into(),
    scheme: Some("https".into()),
    authority: Some("localhost".into()),
    path: Some("/".into()),
    field_li: Vec::new(),
    content_length: None,
  };
  assert_eq!(head.method_str(), "");
}

#[test]
fn explicit_stop_sending_prevents_duplicate_drop_stop_and_cancellation() {
  let rt = Runtime::new().expect("runtime");
  rt.block_on(async {
    let rig = Rig::new();
    let (server_res, client_res) = join(
      rig.server.accept(),
      rig.client.connect(rig.addr, SERVER_NAME),
    )
    .await;
    let server_conn = server_res.expect("server accept");
    let client_conn = client_res.expect("client connect");

    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("h3 accept");
    let srv_dec = accept_server_uni(&client_conn).await;

    let ctrl = client_conn.open_uni().await.expect("ctrl uni");
    let mut settings = Vec::new();
    varint::put(&mut settings, STREAM_CONTROL);
    varint::put(&mut settings, SETTINGS);
    varint::put(&mut settings, 0);
    ctrl.send(&settings).await.expect("send settings");

    let stream = client_conn.open_bidi().await.expect("open bidi");
    stream
      .send(&static_post_frame(stream.id()))
      .await
      .expect("send headers");

    let req = timeout(Duration::from_secs(1), server.accept_request())
      .await
      .expect("accept timeout")
      .expect("accept")
      .expect("request");

    // Mimic `hio_srv::h3::reject`: explicit stop_sending(H3_MESSAGE_ERROR)
    // followed by dropping `req` (and thus `RequestBody` / `BodyReader`).
    req
      .body
      .stop_sending(code::H3_MESSAGE_ERROR)
      .expect("stop_sending");
    let _ = req.send.reset(code::H3_MESSAGE_ERROR);
    drop(req);
    sleep(Duration::from_millis(50)).await;

    // Peer must observe H3_MESSAGE_ERROR (never overwritten by H3_REQUEST_CANCELLED).
    let stopped_code = timeout(Duration::from_millis(500), stream.stopped())
      .await
      .expect("stopped timeout")
      .expect("stopped result");
    assert_eq!(stopped_code, code::H3_MESSAGE_ERROR);

    let mut buf = [0_u8; 16];
    let reset_err = timeout(Duration::from_millis(500), stream.recv(&mut buf))
      .await
      .expect("recv timeout")
      .expect_err("stream must be reset");
    assert!(matches!(reset_err, QuicError::StreamReset(c) if c == code::H3_MESSAGE_ERROR));

    // Drop must not emit a QPACK Stream Cancellation instruction either.
    assert!(
      timeout(Duration::from_millis(80), srv_dec.recv(&mut buf))
        .await
        .is_err(),
      "BodyReader::drop after explicit stop_sending must not emit QPACK cancellation"
    );

    server.stop();
    let drained = timeout(Duration::from_secs(1), server.accept_request())
      .await
      .expect("stop timeout")
      .expect("stop result");
    assert!(drained.is_none());
    rig.stop();
  });
}
