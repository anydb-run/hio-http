//! Shared cancellation fixtures for request integration tests.

use std::{future::pending, net::Ipv4Addr, rc::Rc, sync::Arc, time::Duration};

use hio_exec::{Elapsed, Executor, spawn_local, timeout};
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_tcp::{TcpListener, TcpStream};
use hio_tls::TlsConnector;
use hio_trait::DriverCfg;
use rustls::ClientConfig;

/// Builds a connector at rustls's shared-configuration boundary.
#[expect(
  clippy::disallowed_types,
  reason = "rustls requires Arc for shared TLS config"
)]
fn tls_connector(client_cfg: ClientConfig, core: &NetCore<MockDriver>) -> TlsConnector {
  TlsConnector::new(Arc::new(client_cfg), core.shared_pool())
}

/// Holds the accepted socket open until the deadline cancels the TLS handshake.
pub(crate) fn assert_stalled_tls_handshake_times_out(client_cfg: ClientConfig) {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("listener address");
    let _stall = spawn_local(async move {
      let Ok((tcp, _peer)) = listener.accept().await else {
        return;
      };
      let _hold = tcp;
      pending::<()>().await;
    });
    let connector = tls_connector(client_cfg, &core);
    let tcp = TcpStream::connect(core.clone(), ("127.0.0.1", addr.port()))
      .await
      .expect("connect");
    let out: Result<_, Elapsed> = timeout(
      Duration::from_millis(5),
      connector.connect("localhost", tcp),
    )
    .await;
    assert!(
      out.is_err(),
      "the deadline must return hio_exec::Elapsed, not an inner TLS/IO result"
    );
  });
}
