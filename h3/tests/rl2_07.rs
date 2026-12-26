//! Regression tests for HTTP/3 head_active admission bound and drain_stream stop lifecycle (`RL2_07`).

mod common;

use core::time::Duration;

use common::{Rig, Runtime};
use hio_exec::{sleep, timeout};
use hio_h3::{H3ConnCfg, H3ServerConn, code};
use hio_quic::{Error as QuicError, varint};

#[test]
fn req_acceptor_rejects_streams_above_head_active_bound() {
  let rt = Runtime::new().expect("runtime");
  rt.block_on(async {
    let rig = Rig::with_cfg(Some(128), Some(32), None);
    let (server_conn, client_conn) = rig.connect().await;

    let srv_cfg = H3ConnCfg {
      head_timeout: Duration::from_secs(10),
      ..H3ConnCfg::default()
    };
    let mut server = H3ServerConn::accept(server_conn, srv_cfg)
      .await
      .expect("h3 accept");

    // Client control stream with empty SETTINGS so server enters head reading.
    let ctrl = client_conn.open_uni().await.expect("ctrl uni");
    let mut settings = Vec::new();
    varint::put(&mut settings, 0x00); // STREAM_CONTROL
    varint::put(&mut settings, 0x04); // SETTINGS frame type
    varint::put(&mut settings, 0x00); // length 0
    ctrl.send(&settings).await.expect("send settings");

    // Park 64 head_task instances by opening 64 bidi streams that withhold HEADERS.
    let mut held = Vec::with_capacity(64);
    for _ in 0..64 {
      let s = client_conn.open_bidi().await.expect("open stalled bidi");
      s.send(&[0x21, 0x00]).await.expect("send grease frame");
      held.push(s);
    }

    // Wait briefly so all 64 streams enter req_acceptor and park inside head_task.
    sleep(Duration::from_millis(50)).await;

    // The 65th stream exceeds max_head_active (= 64) and must be rejected immediately.
    let excess = client_conn.open_bidi().await.expect("open excess bidi");
    excess
      .send(&[0x21, 0x00])
      .await
      .expect("send grease on excess");
    let mut buf = [0_u8; 16];
    let err = timeout(Duration::from_millis(500), excess.recv(&mut buf))
      .await
      .expect("excess stream rejection timeout")
      .expect_err("65th concurrent head must be rejected");
    assert!(
      matches!(err, QuicError::StreamReset(c) if c == code::H3_REQUEST_REJECTED),
      "expected H3_REQUEST_REJECTED, got {err:?}"
    );

    server.stop();
    let drained = timeout(Duration::from_secs(2), server.accept_request())
      .await
      .expect("accept_request stop timeout")
      .expect("accept_request result");
    assert!(drained.is_none());
    rig.stop();
  });
}

#[test]
fn unknown_uni_drain_streams_cap_concurrency_and_exit_on_stop() {
  let rt = Runtime::new().expect("runtime");
  rt.block_on(async {
    let rig = Rig::with_cfg(Some(32), Some(64), None);
    let (server_conn, client_conn) = rig.connect().await;

    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("h3 accept");

    // Client control stream with empty SETTINGS.
    let ctrl = client_conn.open_uni().await.expect("ctrl uni");
    let mut settings = Vec::new();
    varint::put(&mut settings, 0x00);
    varint::put(&mut settings, 0x04);
    varint::put(&mut settings, 0x00);
    ctrl.send(&settings).await.expect("send settings");

    // Open 24 unknown unidirectional streams (type 0x21 = GREASE, > MAX_DRAIN_ACTIVE = 16)
    // and leave them open without FIN.
    let mut uni_li = Vec::with_capacity(24);
    let mut hdr = Vec::new();
    varint::put(&mut hdr, 0x21);
    for _ in 0..24 {
      let s = client_conn.open_uni().await.expect("open unknown uni");
      s.send(&hdr).await.expect("send uni type");
      uni_li.push(s);
    }

    sleep(Duration::from_millis(50)).await;

    // Excess streams above MAX_DRAIN_ACTIVE (= 16) must receive STOP_SENDING immediately.
    let mut rejected = 0usize;
    for s in &uni_li {
      if matches!(
        s.send(&[0x00]).await,
        Err(QuicError::StreamStop(c)) if c == code::H3_NO_ERROR
      ) {
        rejected += 1;
      }
    }
    assert!(
      rejected >= 8,
      "expected at least 8 excess unknown uni streams rejected with STOP_SENDING, got {rejected}"
    );

    // Calling stop() must immediately wake and terminate every remaining drain_stream task,
    // issuing STOP_SENDING(H3_NO_ERROR) on the remaining active streams.
    server.stop();
    sleep(Duration::from_millis(50)).await;
    for s in &uni_li {
      let res = timeout(Duration::from_millis(200), s.send(&[0x00]))
        .await
        .expect("stop_sending check timeout");
      assert!(
        matches!(res, Err(QuicError::StreamStop(_)) | Err(QuicError::Closed)),
        "drain_stream must stop on server.stop(): got {res:?}"
      );
    }

    let drained = timeout(Duration::from_secs(1), server.accept_request())
      .await
      .expect("accept_request stop timeout")
      .expect("accept_request result");
    assert!(drained.is_none());
    rig.stop();
  });
}
