//! Loopback HTTP/3 echo over a self-signed QUIC connection.
//!
//! Run with:
//!
//! ```text
//! cargo run --example echo -p hio_h3
//! ```

use std::{
  cell::RefCell,
  future::Future,
  io::{Write, stdout},
  net::SocketAddr,
  rc::Rc,
  sync::Arc,
  time::Duration,
};

use hio_buf::LocalBuf;
use hio_exec::{Executor, spawn_local, timeout};
use hio_h3::{
  ALPN_H3, H3ClientConn, H3ConnCfg, H3ServerConn, HeaderField, RequestHead, ResponseHead,
};
#[cfg(target_os = "linux")]
use hio_linux::{LinuxDriver as PlatDriver, LinuxWake as PlatWake};
#[cfg(target_os = "macos")]
use hio_mac::{MacDriver as PlatDriver, MacWake as PlatWake};
use hio_net::NetCore;
use hio_quic::{ClientCfg, Endpoint, EndpointCfg, ServerCfg, crypto::provider};
use hio_quic_dcid::DcidRoute;
use hio_signal::ShutdownFlag;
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
use itoa::Buffer;
use rustls::{
  ClientConfig, RootCertStore, ServerConfig,
  pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};

/// Server name carried by the generated certificate.
const SERVER_NAME: &str = "localhost";

/// Builds a self-signed client/server TLS pair with the HTTP/3 ALPN.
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
  client.alpn_protocols = vec![ALPN_H3.to_vec()];
  let mut server = ServerConfig::builder_with_provider(Arc::new(provider()))
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_no_client_auth()
    .with_single_cert(vec![cert_der], key)
    .expect("server configuration");
  server.alpn_protocols = vec![ALPN_H3.to_vec()];
  (Arc::new(client), Arc::new(server))
}

/// Loopback address on an ephemeral port.
fn any_addr() -> SocketAddr {
  "127.0.0.1:0".parse().expect("loopback address")
}

fn main() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let (client_tls, server_tls) = tls_pair();
    let server = Rc::new(
      Endpoint::server(
        UdpSock::bind(current_net_core(), any_addr()).expect("server socket"),
        ServerCfg {
          cfg: EndpointCfg::default().with_identity(DcidRoute::new(0, 0)),
          tls: server_tls,
        },
      )
      .expect("server endpoint"),
    );
    let client = Rc::new(
      Endpoint::client(
        UdpSock::bind(current_net_core(), any_addr()).expect("client socket"),
        ClientCfg {
          cfg: EndpointCfg::default(),
          tls: client_tls,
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

    let server_conn = server.accept().await.expect("server handshake");
    let cfg = H3ConnCfg::default();
    let mut h3 = H3ServerConn::accept(server_conn, cfg)
      .await
      .expect("server h3");
    spawn_local(async move {
      while let Ok(Some(req)) = h3.accept_request().await {
        let (head, mut body, writer) = req.into_part();
        let data = body.read_all(1 << 20).await.expect("request body");
        let mut num = Buffer::new();
        let resp = ResponseHead::new(200)
          .header(b"x-path".to_vec(), head.path_str().as_bytes().to_vec())
          .header(
            b"x-len".to_vec(),
            num.format(data.len()).as_bytes().to_vec(),
          );
        writer.write_head(resp, false).await.expect("response head");
        writer
          .write_chunk(&data, true)
          .await
          .expect("response body");
      }
    })
    .detach();

    let client_conn = timeout(Duration::from_secs(10), client.connect(addr, SERVER_NAME))
      .await
      .expect("handshake timeout")
      .expect("client handshake");
    let h3 = H3ClientConn::connect(client_conn, cfg)
      .await
      .expect("client h3");
    let resp = h3
      .request(
        RequestHead {
          method: LocalBuf::from_static(b"POST"),
          scheme: Some(LocalBuf::from_static(b"https")),
          authority: Some(LocalBuf::from_static(SERVER_NAME.as_bytes())),
          path: Some(LocalBuf::from_static(b"/echo")),
          field_li: vec![HeaderField::new(b"x-trace".to_vec(), b"echo-demo".to_vec())],
          content_length: None,
        },
        b"hello over http/3",
      )
      .await
      .expect("response");

    let mut out = stdout();
    let _ = writeln!(out, "status {}", resp.status);
    let _ = writeln!(out, "body {}", String::from_utf8_lossy(&resp.body));

    client_flag.set();
    server_flag.set();
  });
}
