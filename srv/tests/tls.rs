//! Server-side TLS handshake and request over the deterministic mock transport.

#![cfg(feature = "tls")]

use core::{str::from_utf8, time::Duration};
#[expect(
  clippy::disallowed_types,
  reason = "rustls requires Arc for shared TLS config"
)]
use std::sync::Arc;
use std::{net::SocketAddr, rc::Rc};

use hio_buf::{LocalBufMut, WriteRentExt};
use hio_exec::{Executor, spawn_local};
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_signal::ShutdownFlag;
use hio_srv::{Response, Router, Server, SrvCfg};
use hio_tcp::{TcpListener, TcpStream};
use hio_tls::{TlsAcceptor, TlsConnector, TlsStream};
use hio_trait::{AsyncReadRent, DriverCfg, SignalKind};
use rustls::{
  ClientConfig, RootCertStore, ServerConfig,
  pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};
use rustls_graviola_quic::default_provider;

/// Server name carried by the self-signed certificate.
const SERVER_NAME: &str = "localhost";

/// Wildcard loopback address of the mock fabric.
fn any_addr() -> SocketAddr {
  "127.0.0.1:0".parse().expect("loopback address")
}

/// Builds a client/server configuration pair over a fresh self-signed cert.
#[expect(
  clippy::disallowed_types,
  reason = "rustls requires Arc for shared TLS config"
)]
fn pair() -> (Arc<ClientConfig>, Arc<ServerConfig>) {
  pair_with_alpn(None)
}

/// Builds a client/server pair that offers one ALPN protocol.
#[expect(
  clippy::disallowed_types,
  reason = "rustls requires Arc for shared TLS config"
)]
fn pair_with_alpn(alpn: Option<&[u8]>) -> (Arc<ClientConfig>, Arc<ServerConfig>) {
  let cert_der = CertificateDer::from(hio_fixture::LOCALHOST_CERT_DER);
  let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(hio_fixture::KEY_DER));
  let mut root = RootCertStore::empty();
  root.add(cert_der.clone()).expect("trust anchor");
  let mut client = ClientConfig::builder_with_provider(Arc::new(default_provider()))
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_root_certificates(root)
    .with_no_client_auth();
  let mut server = ServerConfig::builder_with_provider(Arc::new(default_provider()))
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_no_client_auth()
    .with_single_cert(vec![cert_der], key)
    .expect("server configuration");
  if let Some(proto) = alpn {
    client.alpn_protocols = vec![proto.to_vec()];
    server.alpn_protocols = vec![proto.to_vec()];
  }
  (Arc::new(client), Arc::new(server))
}

/// Reads until the response head and its declared body are complete.
async fn read_response<S: AsyncReadRent>(io: &mut S) -> Vec<u8> {
  let mut buf = Vec::new();
  loop {
    if let Some(head_end) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
      let head = from_utf8(&buf[..head_end + 4]).expect("head is UTF-8");
      let len = head
        .split("\r\n")
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map(|(_, val)| val.trim().parse::<usize>().expect("numeric length"))
        .unwrap_or(0);
      if buf.len() >= head_end + 4 + len {
        return buf;
      }
    }
    let chunk = LocalBufMut::with_cap(8192);
    let (res, back) = io.read(chunk).await;
    let cnt = res.expect("tls read");
    assert!(cnt > 0, "connection closed before the response completed");
    buf.extend_from_slice(&back.as_slice()[..cnt]);
  }
}

#[test]
fn tls_handshake_serves_request() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  let (client_cfg, server_cfg) = pair();
  let addr = any_addr();
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let pool = core.shared_pool();
    let listener = TcpListener::bind(core.clone(), addr).expect("bind");
    let local = listener.local_addr().expect("local address");
    let flag = ShutdownFlag::new();
    let acceptor = TlsAcceptor::new(server_cfg, Rc::clone(&pool));
    let app = Router::new().get("/tls", || async { Response::ok("secure") });
    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new())
      .with_tls(acceptor)
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let tcp = TcpStream::connect(core, local)
      .await
      .expect("client connect");
    let connector = TlsConnector::new(client_cfg, pool);
    let mut tls: TlsStream<TcpStream<MockDriver>> = connector
      .connect(SERVER_NAME, tcp)
      .await
      .expect("client handshake");
    let (res, _) = tls
      .write_all(b"GET /tls HTTP/1.1\r\nHost: x\r\n\r\n".to_vec())
      .await;
    res.expect("tls write");
    let raw = read_response(&mut tls).await;
    let text = from_utf8(&raw).expect("response is UTF-8");
    assert!(text.starts_with("HTTP/1.1 200 OK"), "{text}");
    assert!(text.ends_with("secure"), "{text}");

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

#[cfg(not(feature = "h2"))]
#[test]
fn tls_rejects_non_http11_alpn() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  let (client_cfg, server_cfg) = pair_with_alpn(Some(b"h2"));
  let addr = any_addr();
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let pool = core.shared_pool();
    let listener = TcpListener::bind(core.clone(), addr).expect("bind");
    let local = listener.local_addr().expect("local address");
    let flag = ShutdownFlag::new();
    let acceptor = TlsAcceptor::new(server_cfg, Rc::clone(&pool));
    let app = Router::new().get("/tls", || async { Response::ok("secure") });
    let srv = Server::with_listener(listener)
      .with_tls(acceptor)
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    let tcp = TcpStream::connect(core, local)
      .await
      .expect("client connect");
    let connector = TlsConnector::new(client_cfg, pool);
    let mut tls = connector
      .connect(SERVER_NAME, tcp)
      .await
      .expect("handshake negotiates h2");
    let chunk = LocalBufMut::with_cap(16);
    let (res, _) = tls.read(chunk).await;
    assert!(
      matches!(res, Ok(0) | Err(_)),
      "server must close an h2-only connection"
    );

    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
  });
}

/// A stalled TLS handshake is closed by the head budget and cannot pin a
/// graceful stop for the whole drain window.
#[test]
fn tls_handshake_timeout_releases_stalled_connection() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  let (_client_cfg, server_cfg) = pair();
  let addr = any_addr();
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let pool = core.shared_pool();
    let listener = TcpListener::bind(core.clone(), addr).expect("bind");
    let local = listener.local_addr().expect("local address");
    let flag = ShutdownFlag::new();
    let acceptor = TlsAcceptor::new(server_cfg, Rc::clone(&pool));
    let app = Router::new().get("/tls", || async { Response::ok("secure") });
    let srv = Server::with_listener(listener)
      .cfg(
        SrvCfg::new()
          .with_head_timeout(Duration::from_millis(100))
          .with_drain_timeout(Duration::from_secs(30)),
      )
      .with_tls(acceptor)
      .with_shutdown_flag(flag);
    let task = spawn_local(async move { srv.serve(app).await });

    // A raw client that never sends a ClientHello is closed once the head
    // budget elapses instead of parking the handshake forever.
    let mut tcp = TcpStream::connect(core.clone(), local)
      .await
      .expect("client connect");
    let (res, _) = tcp.read(LocalBufMut::with_cap(16)).await;
    assert_eq!(
      res.expect("read"),
      0,
      "the head budget must close the stalled handshake"
    );
    drop(tcp);

    // The next stalled handshake is spawned inside the drain gate, so the stop
    // must wait for its head budget and then finish far inside the 30 s drain
    // window.
    let start = Duration::from_nanos(driver.now_ns());
    let _stalled = TcpStream::connect(core, local)
      .await
      .expect("second client connect");
    hio_exec::sleep(Duration::from_millis(1)).await;
    driver.inject_signal(SignalKind::Terminate);
    task.await.expect("server task").expect("serve");
    let elapsed = Duration::from_nanos(driver.now_ns()) - start;
    assert!(
      elapsed >= Duration::from_millis(100) && elapsed < Duration::from_secs(5),
      "the stalled handshake must bound the drain, took {elapsed:?}"
    );
  });
}
