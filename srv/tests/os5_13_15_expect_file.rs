//! Integration tests for `OS5_13` (on-demand `100 Continue` and empty-body
//! keep-alive guard) and `OS5_15` (`Body::File` range, `HEAD`, and chunking).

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
use hio_exec::{Executor, JoinHandle, spawn_local, yield_now};
use hio_http_base::vocab::StatusCode;
#[cfg(target_os = "linux")]
use hio_linux::LinuxDriver as PlatDriver;
#[cfg(target_os = "macos")]
use hio_mac::MacDriver as PlatDriver;
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_signal::ShutdownFlag;
use hio_srv::{Ctx, Response, Router, Server, SrvCfg};
use hio_tcp::{TcpListener, TcpStream};
use hio_trait::{AsyncReadRent, DriverCfg, SignalKind, TcpDriver};

#[cfg(unix)]
#[path = "support/mid_driver.rs"]
mod mid_driver;
#[path = "support/ur5_expect_sendfile.rs"]
mod ur5_expect_sendfile;

type MockExec = Executor<MockDriver, Rc<MockDriver>>;
type MockSetup = (Rc<MockDriver>, MockExec, NetCore<MockDriver>);

/// Removes a temporary test file when dropped.
struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
  fn drop(&mut self) {
    let _ = remove_file(&self.0);
  }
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

async fn assert_eof<D: TcpDriver>(stream: &mut TcpStream<D>, raw: &[u8]) {
  assert!(raw.is_empty(), "unexpected trailing bytes before EOF");
  let (res, _) = stream.read(LocalBufMut::with_cap(64)).await;
  let Ok(cnt) = res else {
    return;
  };
  assert_eq!(cnt, 0, "expected connection close EOF, read {cnt} bytes");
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

#[test]
fn os5_13_expect_100_rejected_skips_continue_and_closes_conn() {
  let Some((driver, exec, core)) = setup() else {
    return;
  };
  exec.block_on(async {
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
    let chunks_read = Rc::new(Cell::new(0usize));
    let chunks_seen = Rc::clone(&chunks_read);
    let chunks_taken = Rc::clone(&chunks_read);

    let router = Router::new()
      .put("/auth", move |ctx: Ctx<()>| {
        let seen = Rc::clone(&chunks_seen);
        async move {
          if ctx.header("x-auth") != Some("allow") {
            return Response::new(StatusCode::FORBIDDEN);
          }
          if let Some(mut body) = ctx.take_stream_body() {
            while let Ok(Some(_)) = body.next_chunk().await {
              seen.set(seen.get() + 1);
            }
          }
          Response::ok("ok")
        }
      })
      .put("/take-only", move |ctx: Ctx<()>| {
        let seen = Rc::clone(&chunks_taken);
        async move {
          // Taking `ReqBody` alone without pulling chunks must still suppress `100 Continue`.
          let _body = ctx.take_stream_body();
          seen.set(seen.get());
          Response::new(StatusCode::PAYLOAD_TOO_LARGE)
        }
      });

    let srv = Server::with_listener(listener)
      .cfg(
        SrvCfg::new()
          .with_stream_body(true)
          .with_drain_timeout(Duration::from_millis(50)),
      )
      .with_shutdown_flag(srv_flag);
    let srv_task = spawn_local(async move { srv.serve(router).await });

    // Case 1: handler rejects before reading body -> no 100 Continue, Connection: close, EOF.
    let conn1 = TcpStream::connect(core.clone(), addr).await;
    assert!(conn1.is_ok(), "connect 1 failed");
    let Ok(mut cli1) = conn1 else {
      return;
    };
    write_all_bytes(
      &mut cli1,
      b"PUT /auth HTTP/1.1\r\nHost: x\r\nContent-Length: 1024\r\nExpect: 100-continue\r\n\r\n",
    )
    .await;
    let mut raw1 = Vec::new();
    let (status1, head1) = read_head(&mut cli1, &mut raw1).await;
    assert_eq!(status1, 403);
    assert_eq!(find_header(&head1, "connection"), Some("close"));
    assert_eq!(find_header(&head1, "content-length"), Some("0"));
    assert_eof(&mut cli1, &raw1).await;
    drop(cli1);

    // Case 2: handler calls `take_stream_body()` then rejects without pulling -> still no 100 Continue.
    let conn2 = TcpStream::connect(core, addr).await;
    assert!(conn2.is_ok(), "connect 2 failed");
    let Ok(mut cli2) = conn2 else {
      return;
    };
    write_all_bytes(
      &mut cli2,
      b"PUT /take-only HTTP/1.1\r\nHost: x\r\nContent-Length: 512\r\nExpect: 100-continue\r\n\r\n",
    )
    .await;
    let mut raw2 = Vec::new();
    let (status2, head2) = read_head(&mut cli2, &mut raw2).await;
    assert_eq!(status2, 413);
    assert_eq!(find_header(&head2, "connection"), Some("close"));
    assert_eof(&mut cli2, &raw2).await;
    drop(cli2);

    assert_eq!(chunks_read.get(), 0);
    shutdown_server(&driver, &flag, srv_task).await;
  });
}

#[test]
fn os5_13_expect_100_explicit_and_lazy_pull_keep_alive() {
  let Some((driver, exec, core)) = setup() else {
    return;
  };
  exec.block_on(async {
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

    let router = Router::new()
      .put("/explicit", |ctx: Ctx<()>| async move {
        if ctx.send_continue().await.is_err() {
          return Response::new(StatusCode::INTERNAL_SERVER_ERROR);
        }
        let Ok(body) = ctx.read_body(1024).await else {
          return Response::new(StatusCode::BAD_REQUEST);
        };
        Response::from_vec(StatusCode::OK, body.to_vec())
      })
      .put("/lazy", |ctx: Ctx<()>| async move {
        let Some(mut stream) = ctx.take_stream_body() else {
          return Response::new(StatusCode::INTERNAL_SERVER_ERROR);
        };
        let mut out = Vec::new();
        loop {
          match stream.next_chunk().await {
            Ok(Some(chunk)) => out.extend_from_slice(chunk.as_slice()),
            Ok(None) => break,
            Err(_) => return Response::new(StatusCode::BAD_REQUEST),
          }
        }
        Response::from_vec(StatusCode::OK, out)
      })
      .get("/ping", |ctx: Ctx<()>| async move {
        // Calling send_continue on a non-Expect GET must be a harmless no-op.
        if ctx.send_continue().await.is_err() {
          return Response::new(StatusCode::INTERNAL_SERVER_ERROR);
        }
        Response::ok("pong")
      });

    let srv = Server::with_listener(listener)
      .cfg(
        SrvCfg::new()
          .with_stream_body(true)
          .with_drain_timeout(Duration::from_millis(50)),
      )
      .with_shutdown_flag(srv_flag);
    let srv_task = spawn_local(async move { srv.serve(router).await });

    let conn = TcpStream::connect(core, addr).await;
    assert!(conn.is_ok(), "connect failed");
    let Ok(mut cli) = conn else {
      return;
    };
    let mut raw = Vec::new();

    // Explicit `ctx.send_continue().await` emits 100, consumes body, preserves keep-alive.
    write_all_bytes(
      &mut cli,
      b"PUT /explicit HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\nExpect: 100-continue\r\n\r\n",
    )
    .await;
    let (interim1, _) = read_head(&mut cli, &mut raw).await;
    assert_eq!(interim1, 100);
    write_all_bytes(&mut cli, b"hello").await;
    let (status1, head1) = read_head(&mut cli, &mut raw).await;
    assert_eq!(status1, 200);
    assert_eq!(find_header(&head1, "connection"), Some("keep-alive"));
    assert_eq!(read_exact_body(&mut cli, &mut raw, 5).await, b"hello");

    // Lazy `ReqBody::next_chunk()` on same connection emits 100 and keeps connection alive.
    write_all_bytes(
      &mut cli,
      b"PUT /lazy HTTP/1.1\r\nHost: x\r\nContent-Length: 6\r\nExpect: 100-continue\r\n\r\n",
    )
    .await;
    let (interim2, _) = read_head(&mut cli, &mut raw).await;
    assert_eq!(interim2, 100);
    write_all_bytes(&mut cli, b"abcdef").await;
    let (status2, head2) = read_head(&mut cli, &mut raw).await;
    assert_eq!(status2, 200);
    assert_eq!(find_header(&head2, "connection"), Some("keep-alive"));
    assert_eq!(read_exact_body(&mut cli, &mut raw, 6).await, b"abcdef");

    // Third request reuses the exact same keep-alive connection.
    write_all_bytes(&mut cli, b"GET /ping HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let (status3, head3) = read_head(&mut cli, &mut raw).await;
    assert_eq!(status3, 200);
    assert_eq!(find_header(&head3, "connection"), Some("keep-alive"));
    assert_eq!(read_exact_body(&mut cli, &mut raw, 4).await, b"pong");

    drop(cli);
    shutdown_server(&driver, &flag, srv_task).await;
  });
}

#[test]
fn os5_13_expect_100_empty_body_skips_continue_and_forces_close() {
  let Some((driver, exec, core)) = setup() else {
    return;
  };
  exec.block_on(async {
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

    let router = Router::new()
      .put("/empty", || async { Response::ok("empty-ok") })
      .get("/empty-get", || async { Response::ok("get-ok") });

    let srv = Server::with_listener(listener)
      .cfg(
        SrvCfg::new()
          .with_stream_body(true)
          .with_drain_timeout(Duration::from_millis(50)),
      )
      .with_shutdown_flag(srv_flag);
    let srv_task = spawn_local(async move { srv.serve(router).await });

    // Content-Length: 0 + Expect: 100-continue -> no 100 Continue, Connection: close.
    let conn1 = TcpStream::connect(core.clone(), addr).await;
    assert!(conn1.is_ok(), "connect 1 failed");
    let Ok(mut cli1) = conn1 else {
      return;
    };
    write_all_bytes(
      &mut cli1,
      b"PUT /empty HTTP/1.1\r\nHost: x\r\nContent-Length: 0\r\nExpect: 100-continue\r\n\r\n",
    )
    .await;
    let mut raw1 = Vec::new();
    let (status1, head1) = read_head(&mut cli1, &mut raw1).await;
    assert_eq!(status1, 200);
    assert_eq!(find_header(&head1, "connection"), Some("close"));
    assert_eq!(read_exact_body(&mut cli1, &mut raw1, 8).await, b"empty-ok");
    assert_eof(&mut cli1, &raw1).await;
    drop(cli1);

    // Omitted Content-Length + Expect: 100-continue -> no 100 Continue, Connection: close.
    let conn2 = TcpStream::connect(core, addr).await;
    assert!(conn2.is_ok(), "connect 2 failed");
    let Ok(mut cli2) = conn2 else {
      return;
    };
    write_all_bytes(
      &mut cli2,
      b"GET /empty-get HTTP/1.1\r\nHost: x\r\nExpect: 100-continue\r\n\r\n",
    )
    .await;
    let mut raw2 = Vec::new();
    let (status2, head2) = read_head(&mut cli2, &mut raw2).await;
    assert_eq!(status2, 200);
    assert_eq!(find_header(&head2, "connection"), Some("close"));
    assert_eq!(read_exact_body(&mut cli2, &mut raw2, 6).await, b"get-ok");
    assert_eof(&mut cli2, &raw2).await;
    drop(cli2);

    shutdown_server(&driver, &flag, srv_task).await;
  });
}

#[test]
fn os5_15_body_file_range_multi_chunk_and_head() {
  const TOTAL_LEN: usize = 150_000;
  const SLICE_OFF: usize = 137;
  const SLICE_LEN: usize = 131_072;

  let path = temp_dir().join(format!("hio_srv_os5_15_{}.bin", id()));
  let _guard = TempFileGuard(path.clone());
  let expected: Vec<u8> = (0..TOTAL_LEN)
    .map(|idx| ((idx.wrapping_mul(31).wrapping_add(7)) & 0xff) as u8)
    .collect();
  {
    let open_res = OpenOptions::new()
      .create(true)
      .truncate(true)
      .write(true)
      .open(&path);
    assert!(open_res.is_ok(), "create temp file failed");
    let Ok(mut writer) = open_res else {
      return;
    };
    assert!(
      writer.write_all(&expected).is_ok(),
      "write temp file failed"
    );
  }
  let file_res = File::open(&path);
  assert!(file_res.is_ok(), "open temp file failed");
  let Ok(opened) = file_res else {
    return;
  };
  let file_rc = Rc::new(opened);

  assert_eq!(
    Response::file(Rc::clone(&file_rc), 5, 42).body_len(),
    Some(42)
  );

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

    let f_slice = Rc::clone(&file_rc);
    let f_full = Rc::clone(&file_rc);
    let f_empty = Rc::clone(&file_rc);
    let router = Router::new()
      .get("/slice", move || {
        let fh = Rc::clone(&f_slice);
        async move {
          Response::new(StatusCode::from_u16(206)).file_body(fh, SLICE_OFF as u64, SLICE_LEN as u64)
        }
      })
      .get("/full", move || {
        let fh = Rc::clone(&f_full);
        async move { Response::file(fh, 0, TOTAL_LEN as u64) }
      })
      .get("/empty", move || {
        let fh = Rc::clone(&f_empty);
        async move { Response::file(fh, 10, 0) }
      });

    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(50)))
      .with_shutdown_flag(srv_flag);
    let srv_task = spawn_local(async move { srv.serve(router).await });

    let conn = TcpStream::connect(core, addr).await;
    assert!(conn.is_ok(), "connect failed");
    let Ok(mut cli) = conn else {
      return;
    };
    let mut raw = Vec::new();

    // 1. Offset + multi-chunk range read (206 Partial Content).
    write_all_bytes(&mut cli, b"GET /slice HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let (status1, head1) = read_head(&mut cli, &mut raw).await;
    assert_eq!(status1, 206);
    assert_eq!(find_header(&head1, "content-length"), Some("131072"));
    assert_eq!(find_header(&head1, "connection"), Some("keep-alive"));
    let body1 = read_exact_body(&mut cli, &mut raw, SLICE_LEN).await;
    assert_eq!(body1, expected[SLICE_OFF..SLICE_OFF + SLICE_LEN]);

    // 2. HEAD on Body::File emits exact Content-Length without writing body bytes.
    write_all_bytes(&mut cli, b"HEAD /full HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let (status2, head2) = read_head(&mut cli, &mut raw).await;
    assert_eq!(status2, 200);
    assert_eq!(find_header(&head2, "content-length"), Some("150000"));
    assert_eq!(find_header(&head2, "connection"), Some("keep-alive"));
    assert!(raw.is_empty(), "HEAD unexpectedly carried body bytes");

    // 3. Full file GET across multiple 64 KiB chunks.
    write_all_bytes(&mut cli, b"GET /full HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let (status3, head3) = read_head(&mut cli, &mut raw).await;
    assert_eq!(status3, 200);
    assert_eq!(find_header(&head3, "content-length"), Some("150000"));
    let body3 = read_exact_body(&mut cli, &mut raw, TOTAL_LEN).await;
    assert_eq!(body3, expected);

    // 4. Zero-length Body::File emits Content-Length: 0 cleanly on same keep-alive socket.
    write_all_bytes(
      &mut cli,
      b"GET /empty HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    )
    .await;
    let (status4, head4) = read_head(&mut cli, &mut raw).await;
    assert_eq!(status4, 200);
    assert_eq!(find_header(&head4, "content-length"), Some("0"));
    assert_eq!(find_header(&head4, "connection"), Some("close"));
    assert_eof(&mut cli, &raw).await;

    drop(cli);
    shutdown_server(&driver, &flag, srv_task).await;
  });
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn os5_15_send_file_exact_kernel_zero_copy_and_head() {
  const TOTAL_LEN: usize = 262_144;
  const SLICE_OFF: usize = 313;
  const SLICE_LEN: usize = 196_608;

  let path = temp_dir().join(format!("hio_srv_os5_15_zc_{}.bin", id()));
  let _guard = TempFileGuard(path.clone());
  let expected: Vec<u8> = (0..TOTAL_LEN)
    .map(|idx| ((idx.wrapping_mul(29).wrapping_add(3)) & 0xff) as u8)
    .collect();
  {
    let open_res = OpenOptions::new()
      .create(true)
      .truncate(true)
      .write(true)
      .open(&path);
    assert!(open_res.is_ok(), "create temp file failed");
    let Ok(mut writer) = open_res else {
      return;
    };
    assert!(
      writer.write_all(&expected).is_ok(),
      "write temp file failed"
    );
  }
  let file_res = File::open(&path);
  assert!(file_res.is_ok(), "open temp file failed");
  let Ok(opened) = file_res else {
    return;
  };
  let file_rc = Rc::new(opened);

  let drv_res = PlatDriver::new(&DriverCfg::new());
  assert!(drv_res.is_ok(), "platform driver init failed");
  let Ok((driver, _wake)) = drv_res else {
    return;
  };
  let exec = Executor::new(Rc::clone(&driver));
  let core = NetCore::new(Rc::clone(&driver));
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

    let f_slice = Rc::clone(&file_rc);
    let f_full = Rc::clone(&file_rc);
    let router = Router::new()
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

    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(50)))
      .with_send_file()
      .with_shutdown_flag(srv_flag);
    let srv_task = spawn_local(async move { srv.serve(router).await });

    let conn = TcpStream::connect(core, addr).await;
    assert!(conn.is_ok(), "connect failed");
    let Ok(mut cli) = conn else {
      return;
    };
    let mut raw = Vec::new();

    write_all_bytes(&mut cli, b"GET /slice HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let (status1, head1) = read_head(&mut cli, &mut raw).await;
    assert_eq!(status1, 206);
    assert_eq!(find_header(&head1, "content-length"), Some("196608"));
    assert_eq!(find_header(&head1, "connection"), Some("keep-alive"));
    let body1 = read_exact_body(&mut cli, &mut raw, SLICE_LEN).await;
    assert_eq!(body1, expected[SLICE_OFF..SLICE_OFF + SLICE_LEN]);

    write_all_bytes(&mut cli, b"HEAD /full HTTP/1.1\r\nHost: x\r\n\r\n").await;
    let (status2, head2) = read_head(&mut cli, &mut raw).await;
    assert_eq!(status2, 200);
    assert_eq!(find_header(&head2, "content-length"), Some("262144"));
    assert!(raw.is_empty(), "HEAD unexpectedly carried body bytes");

    write_all_bytes(
      &mut cli,
      b"GET /full HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    )
    .await;
    let (status3, head3) = read_head(&mut cli, &mut raw).await;
    assert_eq!(status3, 200);
    assert_eq!(find_header(&head3, "content-length"), Some("262144"));
    assert_eq!(find_header(&head3, "connection"), Some("close"));
    let body3 = read_exact_body(&mut cli, &mut raw, TOTAL_LEN).await;
    assert_eq!(body3, expected);
    assert_eof(&mut cli, &raw).await;

    drop(cli);
    flag.set();
    let _ = srv_task.await;
  });
}
