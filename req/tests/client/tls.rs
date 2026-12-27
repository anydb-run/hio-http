//! TLS, ALPN selection, trust and handshake cancellation.

use std::{
  cell::RefCell,
  net::{IpAddr, Ipv4Addr, SocketAddr},
  rc::Rc,
  sync::Arc,
  time::Duration,
};

use hio_buf::{BufPool, LocalBuf, LocalBufMut, ReadRentExt, SizeClass};
use hio_dns::{DnsCfg, Resolver};
use hio_exec::{Executor, spawn_local, timeout};
use hio_fs::{File, OpenOpt, create_dir_all};
use hio_h2::frame::PREFACE;
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_req::{AlpnPolicy, Client, ClientBuilder, ReqError};
use hio_tcp::TcpListener;
use hio_tls::{SecretExtract, TlsAcceptor};
use hio_trait::DriverCfg;
use ihash::{HashMap, HashMapExt};
use rustls::{
  ClientConfig, RootCertStore, ServerConfig,
  pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};
use rustls_graviola_quic::default_provider;

use super::{
  common::{FILE_LEN, H2_STREAM_CNT, serve_h1},
  h2_common::serve_h2,
};
use crate::handshake::assert_stalled_tls_handshake_times_out;

/// Buffer classes consulted by the leak checks.
#[cfg(feature = "tls")]
const CLASS_LI: [SizeClass; 5] = [
  SizeClass::K1,
  SizeClass::K2,
  SizeClass::K4,
  SizeClass::K16,
  SizeClass::K64,
];

/// Sums the live blocks of every buffer class.
#[cfg(feature = "tls")]
fn live_block_cnt(pool: &BufPool) -> usize {
  CLASS_LI
    .iter()
    .map(|class| pool.live_block_cnt(*class))
    .sum()
}

/// Builds one trusting client configuration and one server configuration.
#[expect(
  clippy::disallowed_types,
  reason = "rustls requires Arc for shared TLS config"
)]
fn cfg_pair(server_alpn: &[&[u8]]) -> (ClientConfig, Arc<ServerConfig>) {
  let cert_der = CertificateDer::from(hio_fixture::LOCALHOST_CERT_DER);
  let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(hio_fixture::KEY_DER));
  let mut root_li = RootCertStore::empty();
  root_li.add(cert_der.clone()).expect("trust anchor");
  let mut client = ClientConfig::builder_with_provider(Arc::new(default_provider()))
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_root_certificates(root_li)
    .with_no_client_auth();
  client.enable_secret_extraction();
  let mut server = ServerConfig::builder_with_provider(Arc::new(default_provider()))
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_no_client_auth()
    .with_single_cert(vec![cert_der], key)
    .expect("server configuration");
  server.send_tls13_tickets = 0;
  server.alpn_protocols = server_alpn.iter().map(|proto| proto.to_vec()).collect();
  client.alpn_protocols = server_alpn.iter().map(|proto| proto.to_vec()).collect();
  (client, Arc::new(server))
}

/// Builds a client that resolves `localhost` and trusts the test anchor.
fn tls_client(
  driver: &Rc<MockDriver>,
  core: &NetCore<MockDriver>,
  cfg: ClientConfig,
) -> Rc<Client<MockDriver, MockDriver>> {
  let mut map = HashMap::new();
  map.insert(
    "localhost".to_owned(),
    vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
  );
  let resolver = Resolver::new(core.clone(), DnsCfg::new().with_host_map(map));
  Rc::new(
    ClientBuilder::new(Rc::clone(driver))
      .with_clock(Rc::clone(driver))
      .with_resolver(resolver)
      .with_tls_cfg(cfg)
      .build()
      .expect("TLS client"),
  )
}

/// Binds a mock listener.
fn listen(core: &NetCore<MockDriver>) -> (TcpListener<MockDriver>, SocketAddr) {
  let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
  let addr = listener.local_addr().expect("listener address");
  (listener, addr)
}

/// Accepts TLS connections and serves HTTP/1.1 on each.
async fn accept_tls_h1(listener: TcpListener<MockDriver>, acceptor: TlsAcceptor) {
  loop {
    let Ok((tcp, _peer)) = listener.accept().await else {
      return;
    };
    let Ok(tls) = acceptor.accept(tcp).await else {
      continue;
    };
    drop(spawn_local(serve_h1(tls)));
  }
}

/// Accepts TLS connections and serves HTTP/2 on each.
async fn accept_tls_h2(listener: TcpListener<MockDriver>, acceptor: TlsAcceptor) {
  loop {
    let Ok((tcp, _peer)) = listener.accept().await else {
      return;
    };
    let Ok(tls) = acceptor.accept(tcp).await else {
      continue;
    };
    drop(spawn_local(serve_h2(tls)));
  }
}

#[test]
fn h2_over_tls_multiplexes_after_the_alpn_split() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let (client_cfg, server_cfg) = cfg_pair(&[b"h2"]);
    let (listener, addr) = listen(&core);
    let _server = spawn_local(accept_tls_h2(
      listener,
      TlsAcceptor::new(server_cfg, core.shared_pool()),
    ));
    let client = tls_client(&driver, &core, client_cfg);
    let base = format!("https://localhost:{}/", addr.port());

    // The first exchange negotiates `h2`, splits the TLS stream into owned
    // halves and parks them in one multiplexed connection.
    let body = client
      .get(format!("{base}warm"))
      .send()
      .await
      .expect("warm h2 request")
      .into_buf()
      .await
      .expect("warm h2 body");
    assert_eq!(body.as_slice(), b"h2:/warm");
    assert_eq!(client.h2_conn_cnt(), 1);

    let mut join_li = Vec::with_capacity(H2_STREAM_CNT);
    for idx in 0..H2_STREAM_CNT {
      let task_client = Rc::clone(&client);
      let url = format!("{base}s{idx}");
      join_li.push(spawn_local(async move {
        let body = task_client.get(url).send().await?.into_buf().await?;
        Ok::<LocalBuf, ReqError>(body)
      }));
    }
    for (idx, join) in join_li.into_iter().enumerate() {
      let body = join.await.expect("request task").expect("request");
      assert_eq!(body.as_slice(), format!("h2:/s{idx}").as_bytes());
    }
    assert_eq!(client.h2_conn_cnt(), 1);

    // Every block the client pooled is returned once the connection and its
    // read task are gone.
    let pool = client.buf_pool();
    drop(client);
    // The reader is aborted and the writer drains the queued `GOAWAY` before
    // shutting the TLS record layer down, so give the executor a bounded
    // number of turns to release both halves.
    let mut turn = 0;
    while live_block_cnt(&pool) != 0 && turn < 64 {
      let noop = spawn_local(async {});
      noop.await.expect("noop task");
      turn += 1;
    }
    assert_eq!(live_block_cnt(&pool), 0, "no pooled block survives");
  });
}

#[test]
fn auto_selects_h2_when_the_server_offers_it() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let (client_cfg, server_cfg) = cfg_pair(&[b"h2", b"http/1.1"]);
    let (listener, addr) = listen(&core);
    let acceptor = TlsAcceptor::new(server_cfg, core.shared_pool());
    let seen = Rc::new(RefCell::new(Vec::new()));
    let seen_srv = Rc::clone(&seen);
    let handle = spawn_local(async move {
      let Ok((tcp, _peer)) = listener.accept().await else {
        return;
      };
      let mut tls = acceptor.accept(tcp).await.expect("server handshake");
      let (res, buf) = tls.read_exact(LocalBufMut::with_cap(PREFACE.len())).await;
      res.expect("preface read");
      *seen_srv.borrow_mut() = buf.as_slice().to_vec();
    });

    let client = tls_client(&driver, &core, client_cfg);
    // The peer closes right after the preface, so the exchange ends in an
    // error; the protocol choice is what the test observes.
    let _ = client
      .get(format!("https://localhost:{}/", addr.port()))
      .send()
      .await;
    handle.await.expect("sniff task");
    assert_eq!(seen.borrow().as_slice(), PREFACE);
  });
}

#[test]
fn auto_falls_back_to_http1_when_only_http1_is_offered() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let (client_cfg, server_cfg) = cfg_pair(&[b"http/1.1"]);
    let (listener, addr) = listen(&core);
    let _server = spawn_local(accept_tls_h1(
      listener,
      TlsAcceptor::new(server_cfg, core.shared_pool()),
    ));
    let client = tls_client(&driver, &core, client_cfg);
    let resp = client
      .get(format!("https://localhost:{}/ok", addr.port()))
      .send()
      .await
      .expect("TLS fallback request");
    assert_eq!(resp.into_buf().await.expect("TLS body").as_slice(), b"ok");
    assert_eq!(client.idle_conn_cnt(), 1);
  });
}

#[test]
fn file_body_falls_back_to_encrypted_copy() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let (client_cfg, server_cfg) = cfg_pair(&[b"http/1.1"]);
    let (listener, addr) = listen(&core);
    let _server = spawn_local(accept_tls_h1(
      listener,
      TlsAcceptor::new(server_cfg, core.shared_pool()),
    ));
    let client = tls_client(&driver, &core, client_cfg);
    create_dir_all(&*driver, "/w").await.expect("mock root");
    let path = "/w/tls-upload.bin";
    let payload: Vec<u8> = (0..FILE_LEN).map(|idx| (idx % 253) as u8).collect();
    let file = OpenOpt::new(Rc::clone(&driver))
      .read(true)
      .write(true)
      .create(true)
      .truncate(true)
      .open(path)
      .await
      .expect("open file");
    let (res, _) = file
      .write_all_at(LocalBuf::copy_from_slice(&payload), 0)
      .await;
    res.expect("write file");
    let file = File::open(Rc::clone(&driver), path).await.expect("reopen");
    let resp = client
      .post(format!("https://localhost:{}/echo", addr.port()))
      .body_file(file, 0, FILE_LEN as u64)
      .send()
      .await
      .expect("TLS file upload");
    assert_eq!(
      resp.into_buf().await.expect("TLS echo").as_slice(),
      payload.as_slice()
    );
  });
}

#[test]
fn tls_handshake_is_cancelled_by_a_short_timeout() {
  let (client_cfg, _server_cfg) = cfg_pair(&[b"http/1.1"]);
  assert_stalled_tls_handshake_times_out(client_cfg);
}

/// Builds the HTTP/1.1 acceptor used by the default trust-store test.
#[expect(
  clippy::disallowed_types,
  reason = "rustls requires Arc for shared TLS config"
)]
fn http1_acceptor(core: &NetCore<MockDriver>, cert_der: CertificateDer<'static>) -> TlsAcceptor {
  let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(hio_fixture::KEY_DER));
  let mut server_cfg = ServerConfig::builder_with_provider(Arc::new(default_provider()))
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_no_client_auth()
    .with_single_cert(vec![cert_der], key)
    .expect("server config");
  server_cfg.send_tls13_tickets = 0;
  server_cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
  TlsAcceptor::new(Arc::new(server_cfg), core.shared_pool())
}

#[test]
fn default_tls_accepts_extra_root_cert_and_rejects_untrusted() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let cert_der = CertificateDer::from(hio_fixture::LOCALHOST_CERT_DER);
    let (listener, addr) = listen(&core);
    let _server = spawn_local(accept_tls_h1(
      listener,
      http1_acceptor(&core, cert_der.clone()),
    ));

    let mut map = HashMap::new();
    map.insert(
      "localhost".to_owned(),
      vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    );
    let dns_cfg = DnsCfg::new().with_host_map(map);

    // Default TLS config (webpki-roots) builds without `with_tls_cfg` and rejects untrusted self-signed certs
    let untrusted = ClientBuilder::new(Rc::clone(&driver))
      .with_clock(Rc::clone(&driver))
      .with_resolver(Resolver::new(core.clone(), dns_cfg.clone()))
      .build()
      .expect("default TLS client");
    let err = untrusted
      .get(format!("https://localhost:{}/ok", addr.port()))
      .send()
      .await
      .expect_err("untrusted cert must fail");
    assert!(matches!(err, ReqError::Tls(_)), "{err:?}");

    // `with_root_cert` appends an extra trust anchor on top of the built-in Mozilla roots
    let trusted = ClientBuilder::new(Rc::clone(&driver))
      .with_clock(Rc::clone(&driver))
      .with_resolver(Resolver::new(core, dns_cfg))
      .with_root_cert(cert_der.to_vec())
      .build()
      .expect("client with extra root");
    let resp = trusted
      .get(format!("https://localhost:{}/ok", addr.port()))
      .send()
      .await
      .expect("trusted TLS request");
    assert_eq!(resp.into_buf().await.expect("TLS body").as_slice(), b"ok");
  });
}

#[test]
fn prior_knowledge_rejects_tls_without_h2_alpn() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    // The server offers no ALPN, so the handshake completes without `h2`.
    let (client_cfg, server_cfg) = cfg_pair(&[]);
    let (listener, addr) = listen(&core);
    let acceptor = TlsAcceptor::new(server_cfg, core.shared_pool());
    let server = spawn_local(async move {
      let Ok((tcp, _peer)) = listener.accept().await else {
        return;
      };
      let mut tls = acceptor.accept(tcp).await.expect("server handshake");
      assert_eq!(tls.alpn_protocol(), None);
      // A rejected exchange never sends an HTTP/1.1 request line.
      let read = timeout(
        Duration::from_millis(50),
        tls.read_exact(LocalBufMut::with_cap(16)),
      )
      .await;
      assert!(
        matches!(read, Ok((Err(_), _))),
        "the client must not fall back to HTTP/1.1"
      );
    });

    let mut map = HashMap::new();
    map.insert(
      "localhost".to_owned(),
      vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    );
    let client = Rc::new(
      ClientBuilder::new(Rc::clone(&driver))
        .with_clock(Rc::clone(&driver))
        .with_resolver(Resolver::new(
          core.clone(),
          DnsCfg::new().with_host_map(map),
        ))
        .with_tls_cfg(client_cfg)
        .with_alpn(AlpnPolicy::H2PriorKnowledge)
        .build()
        .expect("prior-knowledge client"),
    );
    match client
      .get(format!("https://localhost:{}/ok", addr.port()))
      .send()
      .await
    {
      Err(ReqError::H2 { code, detail }) => {
        assert_eq!(code, 1);
        assert!(detail.contains("h2"), "{detail}");
      }
      Err(err) => panic!("unexpected error: {err:?}"),
      Ok(_) => panic!("H2PriorKnowledge must not fall back to HTTP/1.1"),
    }
    server.await.expect("server task");
  });
}
