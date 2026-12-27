//! Handshake cancellation, retry eviction and idle-pool reclamation.

use std::{cell::Cell, future::pending, net::Ipv4Addr, rc::Rc, time::Duration};

use hio_buf::{LocalBuf, WriteRentExt};
use hio_exec::{Executor, spawn_local, timeout};
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_req::mid::{RetryCfg, retry_mid};
use hio_tcp::TcpListener;
use hio_trait::{AsyncReadRent, AsyncWriteRent, DriverCfg};

use super::common::{content_len, fill, h1_response, mock_client, read_head, serve_keep_alive};

/// Requests sent before the reclaim tick in the burst test.
const BURST_CNT: usize = 12;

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
