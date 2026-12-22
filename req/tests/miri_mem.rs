//! Cancellation, reset, pool-reclaim and connection-density audit.
//!
//! The mock half runs under Miri: a stalled handshake is cancelled by a
//! deadline, a truncated response is retried on a fresh connection while the
//! broken one leaves the pool, one hundred HTTP/2 streams are dropped in every
//! state, and a burst followed by the 1 Hz reclaim tick empties the pool.
//!
//! The density half runs on the real loopback backend and parks one thousand
//! keep-alive connections, plaintext and TLS, then reports process RSS and the
//! per-connection userspace TLS footprint.

use std::{
  cell::{Cell, RefCell},
  collections::VecDeque,
  future::{Future, pending, poll_fn},
  io::ErrorKind,
  net::Ipv4Addr,
  pin::{Pin, pin},
  rc::Rc,
  slice::from_raw_parts,
  str::from_utf8,
  task::{Context, Poll, Waker},
  time::Duration,
};

use hio_buf::{LocalBuf, LocalBufMut, ReadRentExt, WriteRentExt};
use hio_exec::{Executor, spawn_local, timeout};
use hio_h2::frame::{CODE_CANCEL, PREFACE};
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_req::{
  Client, ClientBuilder, H2Conn, HeaderRef,
  mid::{RetryCfg, retry_mid},
};
use hio_tcp::TcpListener;
use hio_trait::{
  AsyncReadRent, AsyncReadRentVec, AsyncWriteRent, AsyncWriteRentVec, BufResult, DriverCfg,
  ErrorKind as TraitErrorKind, IoBuf, IoBufMut, IoError, IoResult, IoSliceRaw, IoVecBuf,
  IoVecBufMut,
};

/// Largest slice one mock server reads per call.
const READ_CHUNK: usize = 4096;

/// Stream count of the HTTP/2 cancellation test.
const H2_STREAM_CNT: usize = 100;

/// Body size that exceeds the initial HTTP/2 flow-control window.
const H2_BODY_LEN: usize = 66 * 1024;

/// Requests sent before the reclaim tick in the burst test.
const BURST_CNT: usize = 12;

/// Request pseudo-headers used by the HTTP/2 cancellation streams.
const H2_HEAD: [HeaderRef<'static>; 4] = [
  HeaderRef {
    name: ":method",
    val: "GET",
  },
  HeaderRef {
    name: ":scheme",
    val: "http",
  },
  HeaderRef {
    name: ":authority",
    val: "example.test",
  },
  HeaderRef {
    name: ":path",
    val: "/",
  },
];

/// Builds a client over the mock driver and its simulated clock.
fn mock_client(driver: &Rc<MockDriver>) -> Client<MockDriver, MockDriver> {
  ClientBuilder::new(Rc::clone(driver))
    .with_clock(Rc::clone(driver))
    .build()
    .expect("mock client")
}

/// Returns the offset just past the first occurrence of `needle`.
fn find_slice(raw: &[u8], needle: &[u8]) -> Option<usize> {
  raw.windows(needle.len()).position(|win| win == needle)
}

/// Reads more bytes into `buf`, returning `false` at end of input.
async fn fill<S: AsyncReadRent>(stream: &mut S, buf: &mut Vec<u8>) -> bool {
  let chunk = LocalBufMut::with_cap(READ_CHUNK);
  let (res, chunk) = stream.read(chunk).await;
  match res {
    Ok(0) => false,
    Ok(cnt) => {
      buf.extend_from_slice(&chunk.as_slice()[..cnt]);
      true
    }
    Err(_) => false,
  }
}

/// Reads one request head and returns its length.
async fn read_head<S: AsyncReadRent>(stream: &mut S, buf: &mut Vec<u8>) -> IoResult<usize> {
  loop {
    if let Some(pos) = find_slice(buf, b"\r\n\r\n") {
      return Ok(pos + 4);
    }
    if !fill(stream, buf).await {
      return Err(IoError::from(ErrorKind::UnexpectedEof));
    }
  }
}

/// Parses the `content-length` field of one head.
fn content_len(head: &[u8]) -> usize {
  for line in head.split(|&byte| byte == b'\n') {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let Some(colon) = line.iter().position(|&byte| byte == b':') else {
      continue;
    };
    if line[..colon].eq_ignore_ascii_case(b"content-length")
      && let Ok(text) = from_utf8(&line[colon + 1..])
    {
      return text.trim().parse().unwrap_or(0);
    }
  }
  0
}

/// Builds one fixed-length HTTP/1.1 response.
fn h1_response(body: &[u8]) -> Vec<u8> {
  let mut out = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
  out.extend_from_slice(body);
  out
}

// ---------------------------------------------------------------------------
// Handshake cancellation
// ---------------------------------------------------------------------------

#[test]
fn a_stalled_handshake_is_cancelled_and_dropped() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let exec = Executor::with_driver_clock(driver);
  let dropped = Rc::new(Cell::new(false));
  let flag = Rc::clone(&dropped);
  let out = exec.block_on(async move {
    struct Guard(Rc<Cell<bool>>);
    impl Drop for Guard {
      fn drop(&mut self) {
        self.0.set(true);
      }
    }
    let stalled = async move {
      let _guard = Guard(flag);
      pending::<()>().await;
    };
    timeout(Duration::from_millis(2), stalled).await
  });
  assert!(out.is_err(), "the deadline must win the race");
  assert!(dropped.get(), "cancellation must drop the handshake state");
}

#[cfg(all(feature = "tls", not(miri)))]
#[test]
#[expect(
  clippy::disallowed_types,
  reason = "rustls requires Arc for shared TLS config"
)]
fn a_stalled_tls_handshake_is_cancelled() {
  use std::sync::Arc;

  use hio_tcp::TcpStream;
  use hio_tls::TlsConnector;
  use rustls::{ClientConfig, RootCertStore, pki_types::CertificateDer};
  use rustls_graviola_quic::default_provider;

  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let cert_der = CertificateDer::from(hio_fixture::LOCALHOST_CERT_DER);
    let mut root_li = RootCertStore::empty();
    root_li.add(cert_der).expect("trust anchor");
    let client_cfg = ClientConfig::builder_with_provider(Arc::new(default_provider()))
      .with_safe_default_protocol_versions()
      .expect("safe protocol versions")
      .with_root_certificates(root_li)
      .with_no_client_auth();

    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("address");
    let _stall = spawn_local(async move {
      let Ok((tcp, _peer)) = listener.accept().await else {
        return;
      };
      let _hold = tcp;
      pending::<()>().await;
    });

    let tcp = TcpStream::connect(core.clone(), ("127.0.0.1", addr.port()))
      .await
      .expect("connect");
    let out = timeout(
      Duration::from_millis(5),
      TlsConnector::new(Arc::new(client_cfg), core.shared_pool()).connect("localhost", tcp),
    )
    .await;
    assert!(out.is_err(), "the TLS handshake must be cancelled");
  });
}

// ---------------------------------------------------------------------------
// Truncated response, retry and pool eviction
// ---------------------------------------------------------------------------

/// Serves requests; the second one is truncated and closes the connection.
async fn serve_flaky<S: AsyncReadRent + AsyncWriteRent>(mut stream: S, cnt: Rc<Cell<usize>>) {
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
    let idx = cnt.get();
    cnt.set(idx + 1);
    if idx == 1 {
      let _ = stream
        .write_all(LocalBuf::from_static(b"HTTP/1.1 200 OK\r\nContent-Len"))
        .await;
      return;
    }
    let body = if idx == 0 {
      b"seed".as_slice()
    } else {
      b"recovered".as_slice()
    };
    if stream
      .write_all(LocalBuf::copy_from_slice(&h1_response(body)))
      .await
      .0
      .is_err()
    {
      return;
    }
    let _ = stream.flush().await;
  }
}

#[test]
fn retry_evicts_the_broken_connection_and_recovers() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("address");
    let cnt = Rc::new(Cell::new(0_usize));
    let _server = spawn_local(async move {
      loop {
        let Ok((stream, _peer)) = listener.accept().await else {
          return;
        };
        drop(spawn_local(serve_flaky(stream, Rc::clone(&cnt))));
      }
    });
    let client = mock_client(&driver);
    let url = format!("http://127.0.0.1:{}/retry", addr.port());

    let seed = client.get(url.clone()).send().await.expect("seed request");
    assert_eq!(
      seed.into_buf().await.expect("seed body").as_slice(),
      b"seed"
    );
    assert_eq!(client.idle_conn_cnt(), 1);

    let resp = client
      .get(url)
      .send_with(retry_mid(
        RetryCfg::new().with_delay(Duration::from_millis(1)),
      ))
      .await
      .expect("retried request");
    assert_eq!(
      resp.into_buf().await.expect("retried body").as_slice(),
      b"recovered"
    );
    // The broken lease was discarded and the healthy retry is parked.
    assert_eq!(client.idle_conn_cnt(), 1);
    assert_eq!(client.buf_live_block_cnt(), 0);
  });
}

// ---------------------------------------------------------------------------
// HTTP/2 stream cancellation
// ---------------------------------------------------------------------------

/// Full-duplex pipe shared by the client and the peer.
struct Pipe {
  /// `buf[side]` holds the bytes readable by `side`.
  buf: [VecDeque<u8>; 2],
  /// `closed[side]` is set once `side` shut its write direction.
  closed: [bool; 2],
  /// Reader waker of every side.
  waker: [Option<Waker>; 2],
}

impl Pipe {
  /// Creates an open pipe.
  const fn new() -> Self {
    Self {
      buf: [VecDeque::new(), VecDeque::new()],
      closed: [false, false],
      waker: [None, None],
    }
  }
}

/// One end of the in-memory pipe.
#[derive(Clone)]
struct End {
  /// Shared pipe.
  pipe: Rc<RefCell<Pipe>>,
  /// Side index of this end.
  side: usize,
}

impl End {
  /// Builds one end over `pipe`.
  fn new(pipe: &Rc<RefCell<Pipe>>, side: usize) -> Self {
    Self {
      pipe: Rc::clone(pipe),
      side,
    }
  }
}

impl AsyncReadRent for End {
  async fn read<B: IoBufMut>(&mut self, mut buf: B) -> BufResult<usize, B> {
    let side = self.side;
    let pipe = Rc::clone(&self.pipe);
    let res = poll_fn(|cx| {
      let mut state = pipe.borrow_mut();
      let queue = &mut state.buf[side];
      if !queue.is_empty() {
        let cnt = queue.len().min(buf.buf_cap());
        if cnt == 0 {
          return Poll::Ready(Ok(0));
        }
        // SAFETY: the loop below initializes exactly the first `cnt` bytes,
        // which `set_len` publishes.
        let slot_li = unsafe { buf.as_uninit() };
        for (idx, byte) in queue.drain(..cnt).enumerate() {
          slot_li[idx].write(byte);
        }
        // SAFETY: the loop above initialized exactly the first `cnt` bytes.
        unsafe { buf.set_len(cnt) };
        return Poll::Ready(Ok(cnt));
      }
      if state.closed[1 - side] {
        return Poll::Ready(Ok(0));
      }
      state.waker[side] = Some(cx.waker().clone());
      Poll::Pending
    })
    .await;
    (res, buf)
  }
}

impl AsyncReadRentVec for End {
  async fn read_vec<B: IoVecBufMut>(&mut self, buf: B) -> BufResult<usize, B> {
    (Err(unsupported()), buf)
  }
}

impl AsyncWriteRent for End {
  async fn write<B: IoBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    let peer = 1 - self.side;
    let mut state = self.pipe.borrow_mut();
    if state.closed[peer] {
      return (Err(broken()), buf);
    }
    state.buf[peer].extend(buf.as_init().iter().copied());
    let waker = state.waker[peer].take();
    drop(state);
    if let Some(waker) = waker {
      waker.wake();
    }
    (Ok(buf.buf_len()), buf)
  }

  async fn flush(&mut self) -> IoResult<()> {
    Ok(())
  }

  async fn shutdown(&mut self) -> IoResult<()> {
    let peer = 1 - self.side;
    let mut state = self.pipe.borrow_mut();
    state.closed[self.side] = true;
    let waker = state.waker[peer].take();
    drop(state);
    if let Some(waker) = waker {
      waker.wake();
    }
    Ok(())
  }
}

impl AsyncWriteRentVec for End {
  async fn write_vec<B: IoVecBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    let peer = 1 - self.side;
    let mut entry_li = [IoSliceRaw::EMPTY; 4];
    let (raw, cnt) = buf.into_raw_vec(&mut entry_li);
    let mut state = self.pipe.borrow_mut();
    if state.closed[peer] {
      // SAFETY: `raw` was just produced by `into_raw_vec` on `buf` and is
      // rebuilt exactly once here, so no other owner exists.
      return (Err(TraitErrorKind::BrokenPipe.into()), unsafe {
        B::from_raw(raw)
      });
    }
    let mut total = 0usize;
    for entry in &entry_li[..cnt] {
      if entry.len == 0 {
        continue;
      }
      // SAFETY: the entry came from `IoBuf::into_raw` on a live element whose
      // owner token is `raw`, so it covers `entry.len` readable bytes.
      let part = unsafe { from_raw_parts(entry.ptr, entry.len) };
      state.buf[peer].extend(part.iter().copied());
      total += entry.len;
    }
    let waker = state.waker[peer].take();
    drop(state);
    if let Some(waker) = waker {
      waker.wake();
    }
    // SAFETY: `raw` came from `into_raw_vec` and has not been restored.
    (Ok(total), unsafe { B::from_raw(raw) })
  }
}

/// Error for an unsupported scatter/gather call.
fn unsupported() -> IoError {
  IoError::new(TraitErrorKind::Unsupported)
}

/// Error for a write to a closed peer.
fn broken() -> IoError {
  IoError::new(TraitErrorKind::BrokenPipe)
}

/// Reads exactly `len` bytes from one pipe end.
async fn read_raw(io: &mut End, len: usize) -> Vec<u8> {
  let buf = LocalBufMut::with_cap(len);
  let (res, buf) = io.read_exact(buf).await;
  res.expect("peer read");
  buf.as_slice()[..len].to_vec()
}

/// Writes one frame into the pipe.
async fn write_frame(io: &mut End, kind: u8, flag: u8, id: u32, payload: &[u8]) {
  let mut dst = LocalBufMut::with_cap(9 + payload.len());
  let len = payload.len();
  dst.put_u8((len >> 16) as u8);
  dst.put_u8((len >> 8) as u8);
  dst.put_u8(len as u8);
  dst.put_u8(kind);
  dst.put_u8(flag);
  dst.put_slice(&(id & 0x7fff_ffff).to_be_bytes());
  dst.put_slice(payload);
  let (res, _) = io.write_all(dst.freeze()).await;
  res.expect("peer write");
}

/// Reads one frame, returning `None` on a clean end of input.
async fn read_frame(io: &mut End) -> Option<(u8, u8, u32, Vec<u8>)> {
  let head = {
    let buf = LocalBufMut::with_cap(9);
    let (res, buf) = io.read_exact(buf).await;
    if res.is_err() {
      return None;
    }
    buf.as_slice()[..9].to_vec()
  };
  let len = (usize::from(head[0]) << 16) | (usize::from(head[1]) << 8) | usize::from(head[2]);
  let kind = head[3];
  let flag = head[4];
  let id = u32::from_be_bytes([head[5], head[6], head[7], head[8]]) & 0x7fff_ffff;
  let payload = read_raw(io, len).await;
  Some((kind, flag, id, payload))
}

/// Peer that finishes the settings exchange and counts cancels.
async fn count_cancel(mut peer: End, target: usize) -> usize {
  let preface = read_raw(&mut peer, PREFACE.len()).await;
  assert_eq!(preface.as_slice(), PREFACE);
  let Some((kind, ..)) = read_frame(&mut peer).await else {
    return 0;
  };
  assert_eq!(kind, 0x4, "client settings");
  write_frame(&mut peer, 0x4, 0, 0, &[]).await;
  write_frame(&mut peer, 0x4, 0x1, 0, &[]).await;
  let mut cancel_cnt = 0usize;
  while let Some((kind, _, _, payload)) = read_frame(&mut peer).await {
    if kind == 0x3
      && payload.len() == 4
      && u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]) == CODE_CANCEL
    {
      cancel_cnt += 1;
      if cancel_cnt == target {
        break;
      }
    }
  }
  cancel_cnt
}

/// Polls one future once with a no-op waker.
fn poll_once<F: Future>(fut: Pin<&mut F>) -> Poll<F::Output> {
  let mut cx = Context::from_waker(Waker::noop());
  fut.poll(&mut cx)
}

#[test]
fn hundred_h2_stream_cancels_without_leaking() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let exec = Executor::with_driver_clock(driver);
  exec.block_on(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client_io = (End::new(&pipe, 0), End::new(&pipe, 0));
    let peer_io = End::new(&pipe, 1);
    let conn = H2Conn::new(client_io).expect("h2 connection");
    let peer = spawn_local(count_cancel(peer_io, H2_STREAM_CNT));

    let big = LocalBuf::copy_from_slice(&vec![7u8; H2_BODY_LEN]);
    let mut keep_li = Vec::new();
    for idx in 0..H2_STREAM_CNT {
      // One stream blocks on the connection window, forty are dropped right
      // after HEADERS, and the rest are dropped after their END_STREAM.
      match idx {
        0 => {
          let mut stream = conn
            .start_request(&H2_HEAD, false)
            .await
            .expect("start stream");
          {
            let mut send = pin!(stream.send_data(big.clone(), true));
            let _ = poll_once(send.as_mut());
          }
          drop(stream);
        }
        1..=40 => {
          let stream = conn
            .start_request(&H2_HEAD, false)
            .await
            .expect("start stream");
          drop(stream);
        }
        _ => {
          let stream = conn
            .start_request(&H2_HEAD, true)
            .await
            .expect("start stream");
          keep_li.push(stream);
        }
      }
    }
    drop(keep_li);
    assert_eq!(conn.active_cnt(), 0, "every stream left the map");

    let cancel_cnt = peer.await.expect("peer task");
    assert_eq!(
      cancel_cnt, H2_STREAM_CNT,
      "every dropped stream sent CANCEL"
    );
    drop(conn);
    // Give the executor a turn to drop the aborted reader task and its lease.
    for _ in 0..4 {
      let noop = spawn_local(async {});
      noop.await.expect("noop task");
    }
  });
}

/// Server that answers one keep-alive request and then loops.
async fn serve_keep_alive<S: AsyncReadRent + AsyncWriteRent>(mut stream: S) {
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

#[test]
fn burst_then_reclaim_empties_the_pool() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  let client = mock_client(&driver);
  {
    let url_base = exec.block_on(async {
      let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
      let addr = listener.local_addr().expect("address");
      let _server = spawn_local(async move {
        loop {
          let Ok((stream, _peer)) = listener.accept().await else {
            return;
          };
          drop(spawn_local(serve_keep_alive(stream)));
        }
      });
      let base = format!("http://127.0.0.1:{}/", addr.port());
      for idx in 0..BURST_CNT {
        let body = client
          .get(format!("{base}{idx}"))
          .send()
          .await
          .expect("burst request")
          .into_buf()
          .await
          .expect("burst body");
        assert_eq!(body.as_slice(), b"ok");
      }
      assert!(client.idle_conn_cnt() > 0, "the burst seeded the pool");
      base
    });
    let _ = url_base;
  }
  driver.advance_clock(Duration::from_secs(120));
  exec.ctx().advance_time(driver.now_ns());
  assert_eq!(
    client.idle_conn_cnt(),
    0,
    "the sweep closed every idle lease"
  );
  assert_eq!(client.idle_site_cnt(), 0, "the site map is empty");
  assert_eq!(client.buf_live_block_cnt(), 0, "no pooled block survives");
}

// ---------------------------------------------------------------------------
// Real loopback density
// ---------------------------------------------------------------------------

#[expect(
  clippy::disallowed_macros,
  reason = "the density half reports its measurements on stdout"
)]
#[cfg(all(not(miri), any(target_os = "linux", target_os = "macos")))]
mod density {
  #[cfg(target_os = "macos")]
  use std::process::{Command, id};
  use std::{fs, net::Ipv4Addr, rc::Rc, thread, time::Duration};

  use hio_buf::{LocalBuf, WriteRentExt};
  use hio_exec::{Executor, sleep, spawn_local};
  #[cfg(target_os = "linux")]
  use hio_linux::LinuxDriver as NativeDriver;
  #[cfg(target_os = "macos")]
  use hio_mac::MacDriver as NativeDriver;
  use hio_net::NetCore;
  use hio_req::{Client, ClientBuilder, PoolCfg, ReqDriver, ReqError};
  use hio_tcp::TcpListener;
  use hio_trait::{AsyncReadRent, AsyncWriteRent, DriverCfg};

  use super::{content_len, fill, h1_response, read_head};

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
    println!("plain: fd_before={fd_before} fd_peak={fd_peak} fd_after={fd_after}");
    assert!(
      fd_after <= fd_before,
      "plain descriptors leaked: {fd_before} -> {fd_after}"
    );
  }

  /// Pins one thousand TLS keep-alive connections and reports the cost.
  #[cfg(feature = "tls")]
  #[expect(
    clippy::disallowed_types,
    reason = "rustls requires Arc for shared TLS config"
  )]
  fn run_tls_density() {
    use std::{net::IpAddr, sync::Arc};

    use hio_dns::{DnsCfg, Resolver};
    use hio_req::AlpnPolicy;
    use hio_tls::TlsAcceptor;
    use ihash::{HashMap, HashMapExt};
    use rustls::{
      ClientConfig, RootCertStore, ServerConfig,
      pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
    };
    use rustls_graviola_quic::default_provider;

    let fd_before = fd_cnt();
    let rss_before = rss_kb();
    let (driver, wake) = NativeDriver::new(&DriverCfg::new()).expect("native driver");
    let core = NetCore::new(Rc::clone(&driver));
    let exec = Executor::new(Rc::clone(&driver));
    let (client, fd_peak) = exec.block_on(async {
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
      let acceptor = Rc::new(TlsAcceptor::new(Arc::new(server_cfg), core.shared_pool()));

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
    println!("tls: fd_before={fd_before} fd_peak={fd_peak} fd_after={fd_after}");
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
}
