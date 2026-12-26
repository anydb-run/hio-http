//! Integration tests for `UR7_01` (HTTP/2 `Body::File` zero-copy framing) and
//! `UR7_02` (off-core blocking file reads and scratch-buffer recovery on error).

use core::{cell::Cell, net::Ipv4Addr, time::Duration};
use std::{
  env::temp_dir,
  fs::{File, OpenOptions, remove_file},
  io::Write,
  net::SocketAddr,
  path::PathBuf,
  process::id,
  rc::Rc,
};

use hio_buf::{LocalBuf, LocalBufMut, WriteRentExt};
use hio_exec::{Executor, JoinHandle, sleep, spawn_local, yield_now};
#[cfg(feature = "h2")]
use hio_http_base::vocab::StatusCode;
use hio_mock::MockDriver;
use hio_net::NetCore;
#[cfg(feature = "h2")]
use hio_req::{H2Conn, H2Stream, HeaderRef};
use hio_signal::ShutdownFlag;
use hio_srv::{Response, Router, Server, SrvCfg};
#[cfg(feature = "h2")]
use hio_tcp::{OwnedReadHalf, OwnedWriteHalf};
use hio_tcp::{TcpListener, TcpStream};
use hio_trait::{AsyncReadRent, DriverCfg, SignalKind, TcpDriver};

type MockExec = Executor<MockDriver, Rc<MockDriver>>;
type MockSetup = (Rc<MockDriver>, MockExec, NetCore<MockDriver>);
#[cfg(feature = "h2")]
type OwnedConn = (OwnedReadHalf<MockDriver>, OwnedWriteHalf<MockDriver>);

/// Removes a temporary test file when dropped.
struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
  fn drop(&mut self) {
    let _ = remove_file(&self.0);
  }
}

/// Temporary pattern file handle and expected payload bytes.
struct PatternFile {
  _guard: TempFileGuard,
  file: Rc<File>,
  data: Vec<u8>,
}

fn setup() -> Option<MockSetup> {
  let driver_res = MockDriver::new(&DriverCfg::new());
  assert!(driver_res.is_ok(), "mock driver init failed");
  let Ok((driver, _wake)) = driver_res else {
    return None;
  };
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  let core = NetCore::new(Rc::clone(&driver));
  Some((driver, exec, core))
}

fn any_addr() -> SocketAddr {
  SocketAddr::from((Ipv4Addr::LOCALHOST, 0))
}

fn create_pattern_file(tag: &str, len: usize) -> Option<PatternFile> {
  let path = temp_dir().join(format!("hio_srv_ur7_{tag}_{}.bin", id()));
  let guard = TempFileGuard(path.clone());
  let data: Vec<u8> = (0..len)
    .map(|idx| ((idx.wrapping_mul(37).wrapping_add(11)) & 0xff) as u8)
    .collect();
  let open_res = OpenOptions::new()
    .create(true)
    .truncate(true)
    .write(true)
    .open(&path);
  assert!(open_res.is_ok(), "create temp file failed");
  let Ok(mut writer) = open_res else {
    return None;
  };
  assert!(writer.write_all(&data).is_ok(), "write temp file failed");
  drop(writer);
  let file_res = File::open(&path);
  assert!(file_res.is_ok(), "open temp file failed");
  let Ok(opened) = file_res else {
    return None;
  };
  Some(PatternFile {
    _guard: guard,
    file: Rc::new(opened),
    data,
  })
}

async fn write_all_bytes<D: TcpDriver>(stream: &mut TcpStream<D>, data: &[u8]) {
  let (res, _) = stream.write_all(LocalBuf::copy_from_slice(data)).await;
  assert!(res.is_ok(), "tcp write failed");
}

async fn read_head<D: TcpDriver>(stream: &mut TcpStream<D>, raw: &mut Vec<u8>) -> (u16, String) {
  loop {
    if let Some(pos) = raw.windows(4).position(|win| win == b"\r\n\r\n") {
      let head_text = String::from_utf8_lossy(&raw[..pos + 4]).into_owned();
      let status = head_text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok());
      assert!(
        status.is_some(),
        "missing HTTP status code in {head_text:?}"
      );
      let Some(code) = status else {
        return (0, head_text);
      };
      raw.drain(..pos + 4);
      return (code, head_text);
    }
    let (res, buf) = stream.read(LocalBufMut::with_cap(4096)).await;
    assert!(res.is_ok(), "tcp read failed waiting for head");
    let Ok(cnt) = res else {
      return (0, String::new());
    };
    assert!(cnt > 0, "unexpected EOF waiting for response head");
    raw.extend_from_slice(&buf.as_slice()[..cnt]);
  }
}

async fn read_exact_body<D: TcpDriver>(
  stream: &mut TcpStream<D>,
  raw: &mut Vec<u8>,
  len: usize,
) -> Vec<u8> {
  while raw.len() < len {
    let (res, buf) = stream.read(LocalBufMut::with_cap(8192)).await;
    assert!(res.is_ok(), "tcp read failed waiting for body");
    let Ok(cnt) = res else {
      return Vec::new();
    };
    assert!(cnt > 0, "unexpected EOF inside response body");
    raw.extend_from_slice(&buf.as_slice()[..cnt]);
  }
  raw.drain(..len).collect()
}

fn find_header<'a>(head_text: &'a str, name: &str) -> Option<&'a str> {
  for line in head_text.lines().skip(1) {
    if let Some((key, val)) = line.split_once(':')
      && key.trim().eq_ignore_ascii_case(name)
    {
      return Some(val.trim());
    }
  }
  None
}

async fn shutdown_server<T: 'static>(
  driver: &MockDriver,
  flag: &ShutdownFlag,
  task: JoinHandle<T>,
) {
  driver.inject_signal(SignalKind::Interrupt);
  for _ in 0..64 {
    if flag.hit() {
      break;
    }
    yield_now().await;
  }
  let _ = task.await;
}

#[cfg(feature = "h2")]
fn req_head<'a>(method: &'a str, path: &'a str) -> [HeaderRef<'a>; 4] {
  [
    HeaderRef {
      name: ":method",
      val: method,
    },
    HeaderRef {
      name: ":scheme",
      val: "http",
    },
    HeaderRef {
      name: ":path",
      val: path,
    },
    HeaderRef {
      name: ":authority",
      val: "localhost",
    },
  ]
}

#[cfg(feature = "h2")]
async fn h2_conn(core: &NetCore<MockDriver>, addr: SocketAddr) -> Option<Rc<H2Conn<OwnedConn>>> {
  let tcp_res = TcpStream::connect(core.clone(), addr).await;
  assert!(tcp_res.is_ok(), "h2 tcp connect failed");
  let Ok(tcp) = tcp_res else {
    return None;
  };
  let (rx, tx) = tcp.into_split();
  let conn_res = H2Conn::new((rx, tx));
  assert!(conn_res.is_ok(), "h2 client handshake failed");
  let Ok(conn) = conn_res else {
    return None;
  };
  Some(Rc::new(conn))
}

#[cfg(feature = "h2")]
async fn read_h2_body(stream: &mut H2Stream) -> Vec<u8> {
  let mut out = Vec::new();
  loop {
    let chunk_res = stream.next_chunk().await;
    assert!(chunk_res.is_ok(), "h2 body chunk failed");
    let Ok(chunk_opt) = chunk_res else {
      return out;
    };
    let Some(chunk) = chunk_opt else {
      break;
    };
    out.extend_from_slice(&chunk);
  }
  out
}

#[cfg(feature = "h2")]
#[test]
fn ur7_01_h2_body_file_empty_inline_medium_slice_full_and_head() {
  const TOTAL_LEN: usize = 200_000;
  const INLINE_OFF: usize = 5;
  const INLINE_LEN: usize = 13;
  const MED_OFF: usize = 100;
  const MED_LEN: usize = 4096;
  const SLICE_OFF: usize = 137;
  const SLICE_LEN: usize = 131_072;

  let Some(PatternFile {
    _guard,
    file: file_rc,
    data: expected,
  }) = create_pattern_file("h2_basic", TOTAL_LEN)
  else {
    return;
  };
  let Some((driver, exec, core)) = setup() else {
    return;
  };
  exec.block_on(async move {
    let bind_res = TcpListener::bind(core.clone(), any_addr());
    assert!(bind_res.is_ok(), "bind failed");
    let Ok(listener) = bind_res else {
      return;
    };
    let addr_res = listener.local_addr();
    assert!(addr_res.is_ok(), "local_addr failed");
    let Ok(addr) = addr_res else {
      return;
    };
    let flag = ShutdownFlag::new();
    let srv_flag = flag.clone();

    let f_empty = Rc::clone(&file_rc);
    let f_inline = Rc::clone(&file_rc);
    let f_med = Rc::clone(&file_rc);
    let f_slice = Rc::clone(&file_rc);
    let f_full = Rc::clone(&file_rc);
    let router = Router::new()
      .get("/empty", move || {
        let fh = Rc::clone(&f_empty);
        async move { Response::file(fh, 10, 0) }
      })
      .get("/inline", move || {
        let fh = Rc::clone(&f_inline);
        async move { Response::file(fh, INLINE_OFF as u64, INLINE_LEN as u64) }
      })
      .get("/medium", move || {
        let fh = Rc::clone(&f_med);
        async move { Response::file(fh, MED_OFF as u64, MED_LEN as u64) }
      })
      .get("/slice", move || {
        let fh = Rc::clone(&f_slice);
        async move {
          Response::new(StatusCode::from_u16(206)).file_body(fh, SLICE_OFF as u64, SLICE_LEN as u64)
        }
      })
      .get("/full", move || {
        let fh = Rc::clone(&f_full);
        async move { Response::file(fh, 0, TOTAL_LEN as u64) }
      });

    let srv_task = spawn_local(async move {
      let _ = Server::with_listener(listener)
        .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(50)))
        .with_shutdown_flag(srv_flag)
        .serve(router)
        .await;
    });

    let Some(conn) = h2_conn(&core, addr).await else {
      return;
    };

    // 1. Zero-length Body::File.
    let s_empty = conn.start_request(&req_head("GET", "/empty"), true).await;
    assert!(s_empty.is_ok(), "start /empty failed");
    let Ok(mut s_empty) = s_empty else {
      return;
    };
    let head = s_empty.recv_head().await;
    assert!(head.is_ok(), "empty head failed");
    let Ok(head) = head else {
      return;
    };
    assert_eq!(head.status(), 200);
    assert_eq!(head.header_str("content-length"), Some("0"));
    assert!(read_h2_body(&mut s_empty).await.is_empty());

    // 2. Tiny Body::File (<= LocalBuf::INLINE_CAP).
    let s_inline = conn.start_request(&req_head("GET", "/inline"), true).await;
    assert!(s_inline.is_ok(), "start /inline failed");
    let Ok(mut s_inline) = s_inline else {
      return;
    };
    let head = s_inline.recv_head().await;
    assert!(head.is_ok(), "inline head failed");
    let Ok(head) = head else {
      return;
    };
    assert_eq!(head.status(), 200);
    assert_eq!(head.header_str("content-length"), Some("13"));
    assert_eq!(
      read_h2_body(&mut s_inline).await,
      expected[INLINE_OFF..INLINE_OFF + INLINE_LEN]
    );

    // 3. Single-chunk Body::File (> LocalBuf::INLINE_CAP, <= 64 KiB).
    let s_med = conn.start_request(&req_head("GET", "/medium"), true).await;
    assert!(s_med.is_ok(), "start /medium failed");
    let Ok(mut s_med) = s_med else {
      return;
    };
    let head = s_med.recv_head().await;
    assert!(head.is_ok(), "medium head failed");
    let Ok(head) = head else {
      return;
    };
    assert_eq!(head.status(), 200);
    assert_eq!(head.header_str("content-length"), Some("4096"));
    assert_eq!(
      read_h2_body(&mut s_med).await,
      expected[MED_OFF..MED_OFF + MED_LEN]
    );

    // 4. Multi-chunk offset slice (206 Partial Content).
    let s_slice = conn.start_request(&req_head("GET", "/slice"), true).await;
    assert!(s_slice.is_ok(), "start /slice failed");
    let Ok(mut s_slice) = s_slice else {
      return;
    };
    let head = s_slice.recv_head().await;
    assert!(head.is_ok(), "slice head failed");
    let Ok(head) = head else {
      return;
    };
    assert_eq!(head.status(), 206);
    assert_eq!(head.header_str("content-length"), Some("131072"));
    assert_eq!(
      read_h2_body(&mut s_slice).await,
      expected[SLICE_OFF..SLICE_OFF + SLICE_LEN]
    );

    // 5. HEAD on Body::File reports Content-Length with no body bytes.
    let s_head = conn.start_request(&req_head("HEAD", "/full"), true).await;
    assert!(s_head.is_ok(), "start HEAD /full failed");
    let Ok(mut s_head) = s_head else {
      return;
    };
    let head = s_head.recv_head().await;
    assert!(head.is_ok(), "HEAD head failed");
    let Ok(head) = head else {
      return;
    };
    assert_eq!(head.status(), 200);
    assert_eq!(head.header_str("content-length"), Some("200000"));
    assert!(read_h2_body(&mut s_head).await.is_empty());

    // 6. Full 200_000-byte file crossing multiple 64 KiB chunks and flow-control windows.
    let s_full = conn.start_request(&req_head("GET", "/full"), true).await;
    assert!(s_full.is_ok(), "start /full failed");
    let Ok(mut s_full) = s_full else {
      return;
    };
    let head = s_full.recv_head().await;
    assert!(head.is_ok(), "full head failed");
    let Ok(head) = head else {
      return;
    };
    assert_eq!(head.status(), 200);
    assert_eq!(head.header_str("content-length"), Some("200000"));
    assert_eq!(read_h2_body(&mut s_full).await, expected);

    drop(conn);
    shutdown_server(&driver, &flag, srv_task).await;
  });
}

#[cfg(feature = "h2")]
#[test]
fn ur7_01_h2_body_file_range_overflow_premature_eof_and_stream_cancel() {
  const TOTAL_LEN: usize = 256 * 1024;

  let Some(PatternFile {
    _guard,
    file: file_rc,
    data: expected,
  }) = create_pattern_file("h2_err", TOTAL_LEN)
  else {
    return;
  };
  let Some((driver, exec, core)) = setup() else {
    return;
  };
  exec.block_on(async move {
    let bind_res = TcpListener::bind(core.clone(), any_addr());
    assert!(bind_res.is_ok(), "bind failed");
    let Ok(listener) = bind_res else {
      return;
    };
    let addr_res = listener.local_addr();
    assert!(addr_res.is_ok(), "local_addr failed");
    let Ok(addr) = addr_res else {
      return;
    };
    let flag = ShutdownFlag::new();
    let srv_flag = flag.clone();

    let f_overflow = Rc::clone(&file_rc);
    let f_short = Rc::clone(&file_rc);
    let f_big = Rc::clone(&file_rc);
    let router = Router::new()
      .get("/overflow", move || {
        let fh = Rc::clone(&f_overflow);
        async move { Response::file(fh, u64::MAX - 4, 16) }
      })
      .get("/short", move || {
        let fh = Rc::clone(&f_short);
        async move { Response::file(fh, 0, (TOTAL_LEN + 8192) as u64) }
      })
      .get("/big", move || {
        let fh = Rc::clone(&f_big);
        async move { Response::file(fh, 0, TOTAL_LEN as u64) }
      })
      .get("/ping", || async { Response::ok("pong") });

    let srv_task = spawn_local(async move {
      let _ = Server::with_listener(listener)
        .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(50)))
        .with_shutdown_flag(srv_flag)
        .serve(router)
        .await;
    });

    let Some(conn) = h2_conn(&core, addr).await else {
      return;
    };

    // 1. Overflow range must reset only its own stream.
    let s_ov = conn
      .start_request(&req_head("GET", "/overflow"), true)
      .await;
    assert!(s_ov.is_ok(), "start /overflow failed");
    let Ok(mut s_ov) = s_ov else {
      return;
    };
    assert!(
      s_ov.recv_head().await.is_err(),
      "overflow range must reset stream"
    );

    // 2. Premature EOF during pump_file_chunks must reset the stream cleanly.
    let s_short = conn.start_request(&req_head("GET", "/short"), true).await;
    assert!(s_short.is_ok(), "start /short failed");
    let Ok(mut s_short) = s_short else {
      return;
    };
    if s_short.recv_head().await.is_ok() {
      let mut saw_err = false;
      loop {
        match s_short.next_chunk().await {
          Ok(Some(_)) => {}
          Ok(None) => break,
          Err(_) => {
            saw_err = true;
            break;
          }
        }
      }
      assert!(
        saw_err,
        "premature EOF must reset stream instead of clean EOF"
      );
    }

    // 3. Mid-stream client RST_STREAM (dropping H2Stream) leaves connection healthy
    // and allows concurrent timer + fast request progress on the same core.
    for _ in 0..8 {
      let s_abort = conn.start_request(&req_head("GET", "/big"), true).await;
      assert!(s_abort.is_ok(), "start /big abort failed");
      let Ok(mut s_abort) = s_abort else {
        return;
      };
      let head = s_abort.recv_head().await;
      assert!(head.is_ok(), "big abort head failed");
      let first = s_abort.next_chunk().await;
      assert!(first.is_ok(), "big abort first chunk failed");
      drop(s_abort);
    }

    let timer_ticks = Rc::new(Cell::new(0u32));
    let timer_ticks_bg = Rc::clone(&timer_ticks);
    let timer_done = Rc::new(Cell::new(false));
    let timer_done_bg = Rc::clone(&timer_done);
    let timer_task = spawn_local(async move {
      for _ in 0..4 {
        sleep(Duration::from_millis(1)).await;
        timer_ticks_bg.set(timer_ticks_bg.get() + 1);
      }
      timer_done_bg.set(true);
    });

    let s_big = conn.start_request(&req_head("GET", "/big"), true).await;
    assert!(s_big.is_ok(), "start /big full failed");
    let Ok(mut s_big) = s_big else {
      return;
    };
    let s_ping = conn.start_request(&req_head("GET", "/ping"), true).await;
    assert!(s_ping.is_ok(), "start /ping failed");
    let Ok(mut s_ping) = s_ping else {
      return;
    };

    let ping_head = s_ping.recv_head().await;
    assert!(ping_head.is_ok(), "ping head failed");
    assert_eq!(read_h2_body(&mut s_ping).await, b"pong");

    let big_head = s_big.recv_head().await;
    assert!(big_head.is_ok(), "big head failed");
    assert_eq!(read_h2_body(&mut s_big).await, expected);

    let _ = timer_task.await;
    assert!(timer_done.get());
    assert_eq!(timer_ticks.get(), 4);

    drop(conn);
    shutdown_server(&driver, &flag, srv_task).await;
  });
}

#[test]
fn ur7_02_h1_fallback_disconnect_returns_buffer_and_keeps_loop_nonblocking() {
  const TOTAL_LEN: usize = 256 * 1024;
  const DISCONNECT_ROUNDS: usize = 16;

  let Some(PatternFile {
    _guard,
    file: file_rc,
    data: expected,
  }) = create_pattern_file("h1_fallback", TOTAL_LEN)
  else {
    return;
  };
  let Some((driver, exec, core)) = setup() else {
    return;
  };
  exec.block_on(async move {
    let bind_res = TcpListener::bind(core.clone(), any_addr());
    assert!(bind_res.is_ok(), "bind failed");
    let Ok(listener) = bind_res else {
      return;
    };
    let addr_res = listener.local_addr();
    assert!(addr_res.is_ok(), "local_addr failed");
    let Ok(addr) = addr_res else {
      return;
    };
    let flag = ShutdownFlag::new();
    let srv_flag = flag.clone();

    let f_big = Rc::clone(&file_rc);
    let router = Router::new()
      // No `with_send_file()`: forces H1 responses through `pump_file_chunks`.
      .get("/big", move || {
        let fh = Rc::clone(&f_big);
        async move { Response::file(fh, 0, TOTAL_LEN as u64) }
      })
      .get("/ping", || async { Response::ok("pong") });

    let srv_task = spawn_local(async move {
      let _ = Server::with_listener(listener)
        .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(50)))
        .with_shutdown_flag(srv_flag)
        .serve(router)
        .await;
    });

    // Repeated mid-transfer client disconnects exercise write_chunk error buffer return.
    for _ in 0..DISCONNECT_ROUNDS {
      let conn_res = TcpStream::connect(core.clone(), addr).await;
      assert!(conn_res.is_ok(), "disconnect-round connect failed");
      let Ok(mut cli) = conn_res else {
        return;
      };
      write_all_bytes(&mut cli, b"GET /big HTTP/1.1\r\nHost: x\r\n\r\n").await;
      let mut raw = Vec::new();
      let (status, head) = read_head(&mut cli, &mut raw).await;
      assert_eq!(status, 200);
      assert_eq!(find_header(&head, "content-length"), Some("262144"));
      let _ = read_exact_body(&mut cli, &mut raw, 1024).await;
      drop(cli);
      yield_now().await;
    }

    // Concurrent timer + fast /ping + full multi-chunk Body::File transfer on the same core.
    let timer_ticks = Rc::new(Cell::new(0u32));
    let timer_ticks_bg = Rc::clone(&timer_ticks);
    let timer_task = spawn_local(async move {
      for _ in 0..4 {
        sleep(Duration::from_millis(1)).await;
        timer_ticks_bg.set(timer_ticks_bg.get() + 1);
      }
    });

    let big_conn_res = TcpStream::connect(core.clone(), addr).await;
    assert!(big_conn_res.is_ok(), "big connect failed");
    let Ok(mut big_cli) = big_conn_res else {
      return;
    };
    write_all_bytes(
      &mut big_cli,
      b"GET /big HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    )
    .await;

    let ping_conn_res = TcpStream::connect(core, addr).await;
    assert!(ping_conn_res.is_ok(), "ping connect failed");
    let Ok(mut ping_cli) = ping_conn_res else {
      return;
    };
    write_all_bytes(
      &mut ping_cli,
      b"GET /ping HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    )
    .await;

    let mut ping_raw = Vec::new();
    let (ping_status, _) = read_head(&mut ping_cli, &mut ping_raw).await;
    assert_eq!(ping_status, 200);
    assert_eq!(
      read_exact_body(&mut ping_cli, &mut ping_raw, 4).await,
      b"pong"
    );
    drop(ping_cli);

    let mut big_raw = Vec::new();
    let (big_status, big_head) = read_head(&mut big_cli, &mut big_raw).await;
    assert_eq!(big_status, 200);
    assert_eq!(find_header(&big_head, "content-length"), Some("262144"));
    assert_eq!(
      read_exact_body(&mut big_cli, &mut big_raw, TOTAL_LEN).await,
      expected
    );
    drop(big_cli);

    let _ = timer_task.await;
    assert_eq!(timer_ticks.get(), 4);

    shutdown_server(&driver, &flag, srv_task).await;
  });
}
