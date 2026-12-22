//! Loopback HTTP/1.1, HTTP/2 and HTTP/3 throughput and latency comparison.
//!
//! Run on one core with the release profile:
//!
//! ```text
//! cargo run --release --example proto_bench -p hio_srv --features h2,h3
//! ```
//!
//! Both scenarios use the same router: a small response and a streamed payload.
//! The HTTP/3 listener shares the TCP port, so the comparison measures the
//! protocol stack and not a different deployment shape. Every number printed is
//! measured on the running host; nothing is estimated.

use std::{
  cell::RefCell,
  future::Future,
  io::{Stdout, Write, stdout},
  net::SocketAddr,
  rc::Rc,
  sync::Arc,
  time::{Duration, Instant},
};

use hio_buf::LocalBuf;
use hio_exec::{Executor, sleep, spawn_local};
use hio_h3::{H3ClientConn, H3ConnCfg, RequestHead};
#[cfg(target_os = "linux")]
use hio_linux::{LinuxDriver as PlatDriver, LinuxWake as PlatWake};
#[cfg(target_os = "macos")]
use hio_mac::{MacDriver as PlatDriver, MacWake as PlatWake};
use hio_net::NetCore;
use hio_quic::{ClientCfg, Endpoint, EndpointCfg, ServerCfg, crypto::provider};
use hio_req::{AlpnPolicy, Client};
use hio_signal::ShutdownFlag;
use hio_srv::{H3Cfg, Response, Router, Server, SrvCfg, StreamBody};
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

/// Small response body length.
const SMALL_LEN: usize = 200;
/// Chunks of one streamed response.
const CHUNK_CNT: usize = 8;
/// Bytes per streamed chunk.
const CHUNK_LEN: usize = 64 * 1024;
/// Small-request count per protocol.
const SMALL_REQ: usize = 2_000;
/// Warm-up count per protocol.
const WARM_REQ: usize = 50;
/// Streamed-request count per protocol.
const STREAM_REQ: usize = 100;
/// Server name carried by the generated certificate.
const SERVER_NAME: &str = "localhost";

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
  client.alpn_protocols = vec![hio_h3::ALPN_H3.to_vec()];
  let mut server = ServerConfig::builder_with_provider(Arc::new(provider()))
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_no_client_auth()
    .with_single_cert(vec![cert_der], key)
    .expect("server configuration");
  server.alpn_protocols = vec![hio_h3::ALPN_H3.to_vec()];
  (Arc::new(client), Arc::new(server))
}

/// One measured scenario.
struct Stat {
  /// Requests completed.
  cnt: usize,
  /// Total payload bytes.
  byte: u64,
  /// Elapsed nanoseconds.
  nano: u128,
  /// Per-request latencies in nanoseconds, sorted.
  lat: Vec<u64>,
}

impl Stat {
  /// Builds an empty result.
  fn new() -> Self {
    Self {
      cnt: 0,
      byte: 0,
      nano: 0,
      lat: Vec::new(),
    }
  }

  /// Requests per second.
  fn req_s(&self) -> f64 {
    self.cnt as f64 / (self.nano as f64 / 1e9)
  }

  /// Payload MiB per second.
  fn mib_s(&self) -> f64 {
    self.byte as f64 / (1024.0 * 1024.0) / (self.nano as f64 / 1e9)
  }

  /// Latency quantile in microseconds.
  fn quantile_us(&self, num: usize, den: usize) -> f64 {
    if self.lat.is_empty() {
      return 0.0;
    }
    let idx = (self.lat.len() * num / den).min(self.lat.len() - 1);
    self.lat[idx] as f64 / 1e3
  }
}

/// Builds one HTTP/3 request head.
fn h3_head(path: &str) -> RequestHead {
  RequestHead {
    method: LocalBuf::from_static(b"GET"),
    scheme: Some(LocalBuf::from_static(b"https")),
    authority: Some(LocalBuf::from_static(SERVER_NAME.as_bytes())),
    path: Some(LocalBuf::copy_from_slice(path.as_bytes())),
    field_li: Vec::new(),
    content_length: None,
  }
}

fn main() {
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
        cfg: EndpointCfg::default(),
        tls: server_tls,
      },
    );
    let app = Router::new()
      .get("/small", || async {
        Response::ok(LocalBuf::from_static(&[b'x'; SMALL_LEN]))
      })
      .get("/stream", || async {
        let (tx, body) = StreamBody::channel(4);
        spawn_local(async move {
          let chunk = LocalBuf::from_static(&[b'z'; CHUNK_LEN]);
          for _ in 0..CHUNK_CNT {
            if tx.send(chunk.clone()).await.is_err() {
              return;
            }
          }
        })
        .detach();
        Response::stream(body)
      });
    let server_task = spawn_local(async move {
      server.serve_h3(app, h3).await.expect("dual-stack server");
    });
    sleep(Duration::from_millis(100)).await;

    let core = current_net_core();
    let h1 = Client::builder(Rc::clone(core.driver_rc()))
      .with_alpn(AlpnPolicy::Http1Only)
      .build()
      .expect("h1 client");
    let h2 = Client::builder(Rc::clone(core.driver_rc()))
      .with_alpn(AlpnPolicy::H2PriorKnowledge)
      .build()
      .expect("h2 client");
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
    let conn = client
      .connect(addr, SERVER_NAME)
      .await
      .expect("h3 handshake");
    let h3 = H3ClientConn::connect(conn, H3ConnCfg::default())
      .await
      .expect("h3 client");

    let mut out = stdout();
    let _ = writeln!(out, "loopback HTTP protocol comparison");
    let _ = writeln!(out, "small response: {SMALL_LEN} B, {SMALL_REQ} requests");
    let _ = writeln!(
      out,
      "stream response: {CHUNK_CNT} x {CHUNK_LEN} B, {STREAM_REQ} requests"
    );
    let _ = writeln!(out);
    let _ = writeln!(
      out,
      "{:<6} {:<12} {:>10} {:>10} {:>10} {:>10}",
      "proto", "scenario", "req/s", "MiB/s", "p50 us", "p99 us"
    );

    for _ in 0..WARM_REQ {
      let _ = h1.get(format!("http://{addr}/small")).send().await;
    }
    for _ in 0..WARM_REQ {
      let _ = h2.get(format!("http://{addr}/small")).send().await;
    }
    for _ in 0..WARM_REQ {
      let _ = h3.request(h3_head("/small"), b"").await;
    }

    let stat = bench_h1(&h1, addr, "/small", SMALL_REQ).await;
    report(&mut out, "h1", "small", &stat);
    let stat = bench_h2(&h2, addr, "/small", SMALL_REQ).await;
    report(&mut out, "h2", "small", &stat);
    let stat = bench_h3(&h3, "/small", SMALL_REQ).await;
    report(&mut out, "h3", "small", &stat);

    let stat = bench_h1(&h1, addr, "/stream", STREAM_REQ).await;
    report(&mut out, "h1", "stream", &stat);
    let stat = bench_h2(&h2, addr, "/stream", STREAM_REQ).await;
    report(&mut out, "h2", "stream", &stat);
    let stat = bench_h3(&h3, "/stream", STREAM_REQ).await;
    report(&mut out, "h3", "stream", &stat);

    client_flag.set();
    flag.set();
    let _ = server_task.await;
  });
}

/// Measures sequential HTTP/1.1 requests.
async fn bench_h1(client: &Client<PlatDriver>, addr: SocketAddr, path: &str, cnt: usize) -> Stat {
  let url = format!("http://{addr}{path}");
  let mut stat = Stat::new();
  let start = Instant::now();
  for _ in 0..cnt {
    let one = Instant::now();
    let resp = client.get(url.clone()).send().await.expect("h1 request");
    let body = resp.into_buf().await.expect("h1 body");
    stat.lat.push(one.elapsed().as_nanos() as u64);
    stat.byte += body.len() as u64;
    stat.cnt += 1;
  }
  stat.nano = start.elapsed().as_nanos();
  stat.lat.sort_unstable();
  stat
}

/// Measures sequential HTTP/2 requests over one multiplexed connection.
async fn bench_h2(client: &Client<PlatDriver>, addr: SocketAddr, path: &str, cnt: usize) -> Stat {
  let url = format!("http://{addr}{path}");
  let mut stat = Stat::new();
  let start = Instant::now();
  for _ in 0..cnt {
    let one = Instant::now();
    let resp = client.get(url.clone()).send().await.expect("h2 request");
    let body = resp.into_buf().await.expect("h2 body");
    stat.lat.push(one.elapsed().as_nanos() as u64);
    stat.byte += body.len() as u64;
    stat.cnt += 1;
  }
  stat.nano = start.elapsed().as_nanos();
  stat.lat.sort_unstable();
  stat
}

/// Measures sequential HTTP/3 requests over one QUIC connection.
async fn bench_h3(client: &H3ClientConn, path: &str, cnt: usize) -> Stat {
  let mut stat = Stat::new();
  let start = Instant::now();
  for _ in 0..cnt {
    let one = Instant::now();
    let resp = client
      .request(h3_head(path), b"")
      .await
      .expect("h3 request");
    stat.lat.push(one.elapsed().as_nanos() as u64);
    stat.byte += resp.body.len() as u64;
    stat.cnt += 1;
  }
  stat.nano = start.elapsed().as_nanos();
  stat.lat.sort_unstable();
  stat
}

/// Writes one measured row.
fn report(out: &mut Stdout, proto: &str, scenario: &str, stat: &Stat) {
  let _ = writeln!(
    out,
    "{:<6} {:<12} {:>10.0} {:>10.2} {:>10.1} {:>10.1}",
    proto,
    scenario,
    stat.req_s(),
    stat.mib_s(),
    stat.quantile_us(50, 100),
    stat.quantile_us(99, 100)
  );
}
