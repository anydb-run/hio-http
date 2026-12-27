//! Real loopback plaintext and TLS connection-density measurements.

#[cfg(target_os = "macos")]
use std::process::{Command, id};
use std::{fs, net::Ipv4Addr, rc::Rc, thread, time::Duration};
#[cfg(feature = "tls")]
use std::{net::IpAddr, sync::Arc};

use hio_buf::{LocalBuf, WriteRentExt};
#[cfg(feature = "tls")]
use hio_dns::{DnsCfg, Resolver};
use hio_exec::{Executor, sleep, spawn_local};
#[cfg(target_os = "linux")]
use hio_linux::LinuxDriver as NativeDriver;
#[cfg(target_os = "macos")]
use hio_mac::MacDriver as NativeDriver;
use hio_net::NetCore;
#[cfg(feature = "tls")]
use hio_req::AlpnPolicy;
use hio_req::{Client, ClientBuilder, PoolCfg, ReqDriver, ReqError};
use hio_tcp::TcpListener;
#[cfg(feature = "tls")]
use hio_tls::TlsAcceptor;
use hio_trait::{AsyncReadRent, AsyncWriteRent, DriverCfg};
#[cfg(feature = "tls")]
use ihash::{HashMap, HashMapExt};
#[cfg(feature = "tls")]
use rustls::{
  ClientConfig, RootCertStore, ServerConfig,
  pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};
#[cfg(feature = "tls")]
use rustls_graviola_quic::default_provider;

use super::common::{content_len, fill, h1_response, read_head};

/// Connections parked in the pool by one density run.
const CONN_CNT: usize = 1000;

/// Time the server holds each response so every connection stays in flight.
const HOLD: Duration = Duration::from_millis(600);

/// Process resident set size in kilobytes.
#[cfg(target_os = "linux")]
fn rss_kb() -> u64 {
  let Ok(status) = fs::read_to_string("/proc/self/status") else {
    return 0;
  };
  for line in status.lines() {
    if let Some(rest) = line.strip_prefix("VmRSS:") {
      return rest.trim().trim_end_matches(" kB").parse().unwrap_or(0);
    }
  }
  0
}

/// Process resident set size in kilobytes.
///
/// macOS has no procfs; `ps` reports the resident-set figure the kernel keeps
/// for the process.
#[cfg(target_os = "macos")]
#[expect(
  clippy::disallowed_methods,
  reason = "macOS has no procfs, so the audit asks ps for the resident set"
)]
fn rss_kb() -> u64 {
  let pid = id().to_string();
  let out = Command::new("ps").args(["-o", "rss=", "-p", &pid]).output();
  match out {
    Ok(out) => String::from_utf8_lossy(&out.stdout)
      .trim()
      .parse()
      .unwrap_or(0),
    Err(_) => 0,
  }
}

/// Number of file descriptors the process currently holds.
#[cfg(target_os = "linux")]
fn fd_cnt() -> usize {
  fs::read_dir("/proc/self/fd").map_or(0, |dir| dir.count())
}

/// Number of file descriptors the process currently holds.
#[cfg(target_os = "macos")]
fn fd_cnt() -> usize {
  fs::read_dir("/dev/fd").map_or(0, |dir| dir.count())
}

/// Raises the soft open-file limit so one density run can park its sockets.
///
/// Many Linux images start with a soft limit of 1024 while the hard limit is
/// far higher. One run parks a thousand loopback pairs, so both ends plus the
/// driver need well over 2,000 descriptors at once.
#[cfg(target_os = "linux")]
fn raise_nofile() {
  /// `RLIMIT_NOFILE` selector from `linux/resource.h`.
  const RLIMIT_NOFILE: i32 = 7;
  /// Soft limit that comfortably covers a thousand loopback pairs.
  const NOFILE_MIN: u64 = 8192;

  /// Mirror of the C `struct rlimit` on 64-bit Linux.
  #[repr(C)]
  struct Rlimit {
    /// Current soft limit.
    rlim_cur: u64,
    /// Ceiling the soft limit may be raised to.
    rlim_max: u64,
  }

  unsafe extern "C" {
    fn getrlimit(resource: i32, lim: *mut Rlimit) -> i32;
    fn setrlimit(resource: i32, lim: *const Rlimit) -> i32;
  }

  let mut lim = Rlimit {
    rlim_cur: 0,
    rlim_max: 0,
  };
  // SAFETY: `RLIMIT_NOFILE` selects the open-file limit and `lim` is a live,
  // aligned `struct rlimit`; `Rlimit` mirrors that layout (two `rlim_t`,
  // `u64` on 64-bit Linux), so the kernel writes only those two fields.
  if unsafe { getrlimit(RLIMIT_NOFILE, &raw mut lim) } != 0 || lim.rlim_cur >= NOFILE_MIN {
    return;
  }
  lim.rlim_cur = NOFILE_MIN.min(lim.rlim_max);
  // SAFETY: `RLIMIT_NOFILE` selects the open-file limit and `lim` is a live,
  // aligned `struct rlimit` in that same layout; `rlim_cur` was clamped to
  // `rlim_max`, so the new soft limit is valid.
  let _ = unsafe { setrlimit(RLIMIT_NOFILE, &raw const lim) };
}

/// One keep-alive server that holds each answer for [`HOLD`].
async fn serve_one<S: AsyncReadRent + AsyncWriteRent>(mut stream: S) {
  let mut buf = Vec::new();
  loop {
    let Ok(head_end) = read_head(&mut stream, &mut buf).await else {
      return;
    };
    let head = buf[..head_end].to_vec();
    let len = content_len(&head);
    while buf.len() < head_end + len {
      if !fill(&mut stream, &mut buf).await {
        return;
      }
    }
    buf.drain(..head_end + len);
    sleep(HOLD).await;
    if stream
      .write_all(LocalBuf::copy_from_slice(&h1_response(b"ok")))
      .await
      .0
      .is_err()
    {
      return;
    }
    let _ = stream.flush().await;
  }
}

/// Runs `CONN_CNT` concurrent requests and returns the idle count.
async fn burst<D>(client: Rc<Client<D>>, base: String) -> usize
where
  D: ReqDriver,
{
  let mut join_li = Vec::with_capacity(CONN_CNT);
  for idx in 0..CONN_CNT {
    let task_client = Rc::clone(&client);
    let url = format!("{base}{idx}");
    join_li.push(spawn_local(async move {
      task_client.get(url).send().await?.into_buf().await?;
      Ok::<(), ReqError>(())
    }));
  }
  for join in join_li {
    join.await.expect("request task").expect("request");
  }
  client.idle_conn_cnt()
}

/// Asserts the offload outcome a TLS density run must report.
///
/// With `ktls` compiled on Linux the record layer moves to the kernel once
/// the `tls` module is loaded, so every parked connection reports offload and
/// no userspace TLS state. Without offload each connection keeps its
/// userspace machine, whose footprint must stay below 2 KB.
///
/// The probe asks `hio_tls` instead of this crate's own feature flags: a
/// workspace build unifies features, so `ktls` can be on here even when this
/// crate never requested it.
#[cfg(feature = "tls")]
fn check_tls_density(idle: usize, ktls: usize, user_tls_size: usize) {
  #[cfg(target_os = "linux")]
  {
    // A module that is built into the kernel has no `/proc/modules` line, but
    // it still shows up under `/sys/module`.
    let module_loaded = fs::metadata("/sys/module/tls").is_ok()
      || fs::read_to_string("/proc/modules")
        .is_ok_and(|raw| raw.lines().any(|line| line.starts_with("tls ")));
    if hio_tls::ktls_compiled() && module_loaded {
      assert_eq!(
        ktls, idle,
        "every connection must be offloaded once the tls module is loaded"
      );
      assert_eq!(
        user_tls_size, 0,
        "an offloaded connection keeps no userspace TLS state"
      );
      return;
    }
  }
  assert_eq!(ktls, 0, "no connection can report offload here");
  assert!(
    user_tls_size <= idle * 2048,
    "userspace TLS state exceeds 2 KB per connection"
  );
}

#[expect(
  clippy::disallowed_macros,
  reason = "the density audit owns its measurement output"
)]
fn report(kind: &str, rss_delta_kb: i64, idle: usize, ktls: usize, user_tls_size: usize) {
  let kb_per_conn = usize::try_from(rss_delta_kb.max(0))
    .unwrap_or(0)
    .checked_div(idle)
    .unwrap_or(0);
  println!(
    "{kind}: conn={idle} ktls_cnt={ktls} user_tls_size={user_tls_size} \
     rss_delta_kb={rss_delta_kb} kb_per_conn={kb_per_conn}"
  );
}

/// Reports descriptor measurements at the test harness output boundary.
#[expect(
  clippy::disallowed_macros,
  reason = "the density audit owns its measurement output"
)]
fn report_fd(kind: &str, before: usize, peak: usize, after: usize) {
  println!("{kind}: fd_before={before} fd_peak={peak} fd_after={after}");
}

/// Pins one thousand plaintext keep-alive connections and reports the cost.
fn run_plain_density() {
  let fd_before = fd_cnt();
  let rss_before = rss_kb();
  let (driver, wake) = NativeDriver::new(&DriverCfg::new()).expect("native driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::new(Rc::clone(&driver));
  let (client, fd_peak) = exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("address");
    let _server = spawn_local(async move {
      loop {
        let Ok((stream, _peer)) = listener.accept().await else {
          return;
        };
        drop(spawn_local(serve_one(stream)));
      }
    });
    let client = Rc::new(
      ClientBuilder::new(Rc::clone(&driver))
        .with_pool_cfg(
          PoolCfg::new()
            .with_max_idle_per_site(CONN_CNT)
            .with_max_idle_total(CONN_CNT),
        )
        .build()
        .expect("client"),
    );
    let base = format!("http://127.0.0.1:{}/", addr.port());
    let idle = burst(Rc::clone(&client), base).await;
    assert_eq!(idle, CONN_CNT, "one idle connection per request");
    assert_eq!(client.buf_live_block_cnt(), 0);
    assert_eq!(client.ktls_conn_cnt(), 0);
    assert_eq!(client.user_tls_size(), 0);
    let rss_after = rss_kb();
    report("plain", rss_after as i64 - rss_before as i64, idle, 0, 0);
    (client, fd_cnt())
  });
  drop(client);
  drop(core);
  drop(exec);
  drop(driver);
  drop(wake);
  thread::sleep(Duration::from_millis(50));
  let fd_after = fd_cnt();
  report_fd("plain", fd_before, fd_peak, fd_after);
  assert!(
    fd_after <= fd_before,
    "plain descriptors leaked: {fd_before} -> {fd_after}"
  );
}

/// Builds the TLS configuration at rustls's shared ownership boundary.
#[cfg(feature = "tls")]
#[expect(
  clippy::disallowed_types,
  reason = "rustls requires Arc for shared TLS config"
)]
fn tls_cfg(core: &NetCore<NativeDriver>) -> (ClientConfig, TlsAcceptor) {
  let cert_der = CertificateDer::from(hio_fixture::LOCALHOST_CERT_DER);
  let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(hio_fixture::KEY_DER));
  let mut root_li = RootCertStore::empty();
  root_li.add(cert_der.clone()).expect("trust anchor");
  let client_cfg = ClientConfig::builder_with_provider(Arc::new(default_provider()))
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_root_certificates(root_li)
    .with_no_client_auth();
  let mut server_cfg = ServerConfig::builder_with_provider(Arc::new(default_provider()))
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_no_client_auth()
    .with_single_cert(vec![cert_der], key)
    .expect("server configuration");
  server_cfg.send_tls13_tickets = 0;
  server_cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
  let acceptor = TlsAcceptor::new(Arc::new(server_cfg), core.shared_pool());
  (client_cfg, acceptor)
}

/// Pins one thousand TLS keep-alive connections and reports the cost.
#[cfg(feature = "tls")]
fn run_tls_density() {
  let fd_before = fd_cnt();
  let rss_before = rss_kb();
  let (driver, wake) = NativeDriver::new(&DriverCfg::new()).expect("native driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::new(Rc::clone(&driver));
  let (client, fd_peak) = exec.block_on(async {
    let (client_cfg, acceptor) = tls_cfg(&core);
    let acceptor = Rc::new(acceptor);

    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("address");
    let _server = spawn_local(async move {
      loop {
        let Ok((tcp, _peer)) = listener.accept().await else {
          return;
        };
        let acceptor = Rc::clone(&acceptor);
        drop(spawn_local(async move {
          let Ok(tls) = acceptor.accept(tcp).await else {
            return;
          };
          serve_one(tls).await;
        }));
      }
    });

    let mut map = HashMap::new();
    map.insert(
      "localhost".to_owned(),
      vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    );
    let resolver = Resolver::new(core.clone(), DnsCfg::new().with_host_map(map));
    let client = Rc::new(
      ClientBuilder::new(Rc::clone(&driver))
        .with_resolver(resolver)
        .with_alpn(AlpnPolicy::Http1Only)
        .with_tls_cfg(client_cfg)
        .with_pool_cfg(
          PoolCfg::new()
            .with_max_idle_per_site(CONN_CNT)
            .with_max_idle_total(CONN_CNT),
        )
        .build()
        .expect("client"),
    );
    let base = format!("https://localhost:{}/", addr.port());
    let idle = burst(Rc::clone(&client), base).await;
    assert_eq!(idle, CONN_CNT, "one idle TLS connection per request");
    assert_eq!(client.buf_live_block_cnt(), 0);
    let ktls = client.ktls_conn_cnt();
    let user_tls_size = client.user_tls_size();
    check_tls_density(idle, ktls, user_tls_size);
    let rss_after = rss_kb();
    report(
      "tls",
      rss_after as i64 - rss_before as i64,
      idle,
      ktls,
      user_tls_size,
    );
    (client, fd_cnt())
  });
  drop(client);
  drop(core);
  drop(exec);
  drop(driver);
  drop(wake);
  thread::sleep(Duration::from_millis(50));
  let fd_after = fd_cnt();
  report_fd("tls", fd_before, fd_peak, fd_after);
  assert!(
    fd_after <= fd_before,
    "tls descriptors leaked: {fd_before} -> {fd_after}"
  );
}

/// Runs both density halves in sequence.
///
/// Sequential halves keep the descriptor baseline meaningful: no sibling
/// thread holds a thousand descriptors while the other half runs.
#[test]
fn thousand_keep_alive_conn() {
  #[cfg(target_os = "linux")]
  raise_nofile();
  run_plain_density();
  #[cfg(feature = "tls")]
  run_tls_density();
}
