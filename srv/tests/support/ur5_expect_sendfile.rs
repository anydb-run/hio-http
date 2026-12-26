//! Regression tests for `UR5_03` (`send_file_via_driver` mid-transfer
//! `Unsupported` safety) and `UR5_04` (`ReqBody::next_chunk` cancellation safety
//! and buffered-mode `Expect: 100-continue`).

use core::{
  cell::{Cell, RefCell},
  future::ready,
  time::Duration,
};
use std::rc::Rc;
#[cfg(unix)]
use std::{
  env::temp_dir,
  fs::{File, OpenOptions},
  io::Write,
  process::id,
};

use hio_buf::LocalBufMut;
#[cfg(unix)]
use hio_exec::Executor;
use hio_exec::{Either, select, sleep, spawn_local, yield_now};
use hio_http_base::vocab::StatusCode;
use hio_mock::MockDriver;
#[cfg(unix)]
use hio_net::NetCore;
use hio_signal::ShutdownFlag;
use hio_srv::{Ctx, Response, Router, Server, SrvCfg, SrvError};
use hio_tcp::{TcpListener, TcpStream};
use hio_trait::{AsyncReadRent, ErrorKind, SignalKind};

#[cfg(unix)]
use super::TempFileGuard;
#[cfg(unix)]
use super::mid_driver::MidUnsupportedDriver;
use super::{
  any_addr, assert_eof, find_header, read_exact_body, read_head, setup, shutdown_server,
  write_all_bytes,
};

#[test]
fn ur5_04_next_chunk_cancel_before_continue_keeps_expect_gate() {
  let Some((driver, exec, core)) = setup() else {
    return;
  };
  exec.block_on(async {
    let Ok(listener) = TcpListener::bind(core.clone(), any_addr()) else {
      return;
    };
    let Ok(addr) = listener.local_addr() else {
      return;
    };
    let flag = ShutdownFlag::new();
    let srv_flag = flag.clone();
    let aborted_seen = Rc::new(Cell::new(false));
    let aborted_flag = Rc::clone(&aborted_seen);
    let cli_abort: Rc<RefCell<Option<TcpStream<MockDriver>>>> = Rc::new(RefCell::new(None));
    let cli_abort_drop = Rc::clone(&cli_abort);

    let router = Router::new()
      .put("/cancel-ok", |ctx: Ctx<()>| async move {
        let Some(mut body) = ctx.take_stream_body() else {
          return Response::new(StatusCode::INTERNAL_SERVER_ERROR);
        };
        // Poll once to arm `ExpectState::Pending` and drop before `pump` flushes `100`.
        assert!(matches!(
          select(body.next_chunk(), ready(())).await,
          Either::Right(())
        ));
        let Ok(Some(first)) = body.next_chunk().await else {
          return Response::new(StatusCode::BAD_REQUEST);
        };
        Response::from_vec(StatusCode::OK, first.to_vec())
      })
      .put("/cancel-abort", move |ctx: Ctx<()>| {
        let seen = Rc::clone(&aborted_flag);
        let cli_slot = Rc::clone(&cli_abort_drop);
        async move {
          let Some(mut body) = ctx.take_stream_body() else {
            return Response::new(StatusCode::INTERNAL_SERVER_ERROR);
          };
          assert!(matches!(
            select(body.next_chunk(), ready(())).await,
            Either::Right(())
          ));
          // Drop the client synchronously before `pump` runs `send_100_continue`,
          // so the second `next_chunk()` must observe `ConnectionAborted` from
          // the retained `ExpectGate` rather than the underlying `BrokenPipe`.
          let taken = cli_slot.borrow_mut().take();
          assert!(taken.is_some());
          drop(taken);
          let res = body.next_chunk().await;
          assert!(
            matches!(&res, Err(SrvError::Io(err)) if err.kind() == ErrorKind::ConnectionAborted),
            "expected ConnectionAborted, got {res:?}"
          );
          seen.set(true);
          Response::new(StatusCode::BAD_REQUEST)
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

    let Ok(mut cli1) = TcpStream::connect(core.clone(), addr).await else {
      return;
    };
    write_all_bytes(
      &mut cli1,
      b"PUT /cancel-ok HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\nExpect: 100-continue\r\n\r\n",
    )
    .await;
    let mut raw1 = Vec::new();
    let (interim, _) = read_head(&mut cli1, &mut raw1).await;
    assert_eq!(interim, 100);
    write_all_bytes(&mut cli1, b"world").await;
    let (status1, _) = read_head(&mut cli1, &mut raw1).await;
    assert_eq!(status1, 200);
    assert_eq!(read_exact_body(&mut cli1, &mut raw1, 5).await, b"world");
    drop(cli1);

    // Cancel first `next_chunk()`, then drop client before `100 Continue` can flush:
    // the second `next_chunk()` must still await the retained `ExpectGate` and see `ConnectionAborted`.
    let Ok(mut cli2) = TcpStream::connect(core, addr).await else {
      return;
    };
    write_all_bytes(
      &mut cli2,
      b"PUT /cancel-abort HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\nExpect: 100-continue\r\n\r\n",
    )
    .await;
    *cli_abort.borrow_mut() = Some(cli2);
    for _ in 0..64 {
      if aborted_seen.get() {
        break;
      }
      sleep(Duration::from_millis(1)).await;
    }
    assert!(aborted_seen.get());
    shutdown_server(&driver, &flag, srv_task).await;
  });
}

#[test]
fn ur5_04_buffered_mode_sends_100_continue_eagerly_before_dispatch() {
  let Some((driver, exec, core)) = setup() else {
    return;
  };
  exec.block_on(async {
    let Ok(listener) = TcpListener::bind(core.clone(), any_addr()) else {
      return;
    };
    let Ok(addr) = listener.local_addr() else {
      return;
    };
    let flag = ShutdownFlag::new();
    let srv_flag = flag.clone();
    let router = Router::new()
      .put("/buf", |ctx: Ctx<()>| async move {
        Response::from_vec(StatusCode::OK, ctx.body().to_vec())
      })
      .put("/empty", || async { Response::ok("ok") });

    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(50)))
      .with_shutdown_flag(srv_flag);
    let srv_task = spawn_local(async move { srv.serve(router).await });

    let Ok(mut cli1) = TcpStream::connect(core.clone(), addr).await else {
      return;
    };
    write_all_bytes(
      &mut cli1,
      b"PUT /buf HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\nExpect: 100-continue\r\n\r\n",
    )
    .await;
    let mut raw1 = Vec::new();
    let (interim, _) = read_head(&mut cli1, &mut raw1).await;
    assert_eq!(interim, 100);
    write_all_bytes(&mut cli1, b"eager").await;
    let (status1, head1) = read_head(&mut cli1, &mut raw1).await;
    assert_eq!(status1, 200);
    assert_eq!(find_header(&head1, "connection"), Some("keep-alive"));
    assert_eq!(read_exact_body(&mut cli1, &mut raw1, 5).await, b"eager");
    drop(cli1);

    let Ok(mut cli2) = TcpStream::connect(core, addr).await else {
      return;
    };
    write_all_bytes(
      &mut cli2,
      b"PUT /empty HTTP/1.1\r\nHost: x\r\nContent-Length: 0\r\nExpect: 100-continue\r\n\r\n",
    )
    .await;
    let mut raw2 = Vec::new();
    let (status2, head2) = read_head(&mut cli2, &mut raw2).await;
    assert_eq!(status2, 200);
    assert_eq!(find_header(&head2, "connection"), Some("close"));
    assert_eq!(read_exact_body(&mut cli2, &mut raw2, 2).await, b"ok");
    assert_eof(&mut cli2, &raw2).await;
    drop(cli2);
    shutdown_server(&driver, &flag, srv_task).await;
  });
}

#[cfg(unix)]
#[test]
fn ur5_03_send_file_mid_transfer_unsupported_aborts_without_resending_prefix() {
  const TOTAL_LEN: usize = 150_000;
  let path = temp_dir().join(format!("hio_srv_ur5_03_{}.bin", id()));
  let _guard = TempFileGuard(path.clone());
  let expected: Vec<u8> = (0..TOTAL_LEN).map(|idx| (idx & 0xff) as u8).collect();
  {
    let Ok(mut writer) = OpenOptions::new()
      .create(true)
      .truncate(true)
      .write(true)
      .open(&path)
    else {
      return;
    };
    assert!(writer.write_all(&expected).is_ok());
  }
  let Ok(opened) = File::open(&path) else {
    return;
  };
  let file_rc = Rc::new(opened);
  let Ok((driver, _wake)) = MidUnsupportedDriver::new() else {
    return;
  };
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  let core = NetCore::new(Rc::clone(&driver));
  exec.block_on(async move {
    let Ok(listener) = TcpListener::bind(core.clone(), any_addr()) else {
      return;
    };
    let Ok(addr) = listener.local_addr() else {
      return;
    };
    let flag = ShutdownFlag::new();
    let srv_flag = flag.clone();
    let fh = Rc::clone(&file_rc);
    let router = Router::new().get("/mid-unsupported", move || {
      let file = Rc::clone(&fh);
      async move { Response::file(file, 0, TOTAL_LEN as u64) }
    });
    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(50)))
      .with_send_file()
      .with_shutdown_flag(srv_flag);
    let srv_task = spawn_local(async move { srv.serve(router).await });

    let Ok(mut cli) = TcpStream::connect(core, addr).await else {
      return;
    };
    write_all_bytes(
      &mut cli,
      b"GET /mid-unsupported HTTP/1.1\r\nHost: x\r\n\r\n",
    )
    .await;
    let mut raw = Vec::new();
    let (status, _) = read_head(&mut cli, &mut raw).await;
    assert_eq!(status, 200);
    loop {
      let (res, buf) = cli.read(LocalBufMut::with_cap(8192)).await;
      let Ok(cnt) = res else {
        break;
      };
      if cnt == 0 {
        break;
      }
      raw.extend_from_slice(&buf.as_slice()[..cnt]);
    }
    assert_eq!(driver.send_calls(), 2);
    assert_eq!(raw.len(), 65_536);
    assert_eq!(raw, expected[..65_536]);
    drop(cli);
    driver.inject_signal(SignalKind::Interrupt);
    for _ in 0..64 {
      if flag.hit() {
        break;
      }
      yield_now().await;
    }
    let _ = srv_task.await;
  });
}
