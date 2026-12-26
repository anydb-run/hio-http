//! Regression tests for HTTP/3 QPACK outbound buffer bounds, undecoded stream
//! rejection without cancellation noise, and ready-queue backpressure (`R5L2_24`).

mod common;

use core::time::Duration;

use common::{Rig, Runtime};
use hio_exec::{join, sleep, timeout};
use hio_h3::{
  Error as H3Error, H3ClientConn, H3ConnCfg, H3ServerConn, HEADERS, QpackEncoder, RequestHead,
  ResponseHead, SETTINGS, code,
};
use hio_quic::{Error as QuicError, QuicConn, QuicRecvStream, varint};

const STREAM_CONTROL: u64 = 0x00;
const STREAM_QPACK_ENCODER: u64 = 0x02;
const STREAM_QPACK_DECODER: u64 = 0x03;

fn static_get_head(path: &str) -> RequestHead {
  RequestHead {
    method: "GET".into(),
    scheme: Some("https".into()),
    authority: Some("localhost".into()),
    path: Some(path.as_bytes().to_vec().into()),
    field_li: Vec::new(),
    content_length: None,
  }
}

fn put_frame(out: &mut Vec<u8>, ty: u64, payload: &[u8]) {
  varint::put(out, ty);
  varint::put(out, payload.len() as u64);
  out.extend_from_slice(payload);
}

fn static_get_frame(stream_id: u64) -> Vec<u8> {
  let mut enc = QpackEncoder::new(0, 0);
  let (block, _) = enc.encode(
    stream_id,
    [
      (&b":method"[..], &b"GET"[..]),
      (&b":scheme"[..], &b"https"[..]),
      (&b":authority"[..], &b"localhost"[..]),
      (&b":path"[..], &b"/"[..]),
    ],
  );
  let mut frame = Vec::with_capacity(block.len() + 8);
  put_frame(&mut frame, HEADERS, &block);
  frame
}

async fn accept_server_uni(conn: &QuicConn) -> (QuicRecvStream, QuicRecvStream, QuicRecvStream) {
  let mut ctrl = None;
  let mut enc = None;
  let mut dec = None;
  for _ in 0..3 {
    let stream = conn.accept_uni().await.expect("accept server uni");
    let mut ty = [0_u8; 1];
    let n = stream.recv(&mut ty).await.expect("read uni type");
    assert_eq!(n, 1);
    match u64::from(ty[0]) {
      STREAM_CONTROL => ctrl = Some(stream),
      STREAM_QPACK_ENCODER => enc = Some(stream),
      STREAM_QPACK_DECODER => dec = Some(stream),
      other => panic!("unexpected uni stream type {other}"),
    }
  }
  (
    ctrl.expect("control uni"),
    enc.expect("encoder uni"),
    dec.expect("decoder uni"),
  )
}

async fn wait_until(cond: impl Fn() -> bool) {
  for _ in 0..400 {
    if cond() {
      return;
    }
    sleep(Duration::from_millis(5)).await;
  }
  assert!(cond(), "condition did not become true within timeout");
}

#[test]
fn rejected_undecoded_streams_emit_no_qpack_cancellation() {
  let rt = Runtime::new().expect("runtime");
  rt.block_on(async {
    let rig = Rig::with_cfg(Some(128), Some(32), None);
    let (server_conn, client_conn) = rig.connect().await;

    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("h3 accept");
    let (_srv_ctrl, _srv_enc, srv_dec) = accept_server_uni(&client_conn).await;

    let ctrl = client_conn.open_uni().await.expect("ctrl uni");
    let mut settings = Vec::new();
    varint::put(&mut settings, STREAM_CONTROL);
    put_frame(&mut settings, SETTINGS, &[]);
    ctrl.send(&settings).await.expect("send settings");

    // Fill max_head_active (= 64) with stalled head tasks that never emit HEADERS.
    let mut held = Vec::with_capacity(64);
    for _ in 0..64 {
      let s = client_conn.open_bidi().await.expect("open stalled bidi");
      s.send(&[0x21, 0x00]).await.expect("send grease frame");
      held.push(s);
    }
    sleep(Duration::from_millis(50)).await;

    // Streams rejected at Take::Reject never entered the QPACK decoder.
    let mut buf = [0_u8; 16];
    for _ in 0..4 {
      let excess = client_conn.open_bidi().await.expect("open excess bidi");
      excess.send(&[0x21, 0x00]).await.expect("send grease");
      let err = timeout(Duration::from_millis(500), excess.recv(&mut buf))
        .await
        .expect("rejection timeout")
        .expect_err("excess stream must be rejected");
      assert!(matches!(err, QuicError::StreamReset(c) if c == code::H3_REQUEST_REJECTED));
    }

    // Also verify GOAWAY refusal before decoding emits no Stream Cancellation.
    server.goaway_with(0).await.expect("send goaway");
    let after_goaway = client_conn.open_bidi().await.expect("open post-goaway");
    after_goaway
      .send(&[0x21, 0x00])
      .await
      .expect("send grease after goaway");
    let err = timeout(Duration::from_millis(500), after_goaway.recv(&mut buf))
      .await
      .expect("goaway rejection timeout")
      .expect_err("post-goaway stream must be rejected");
    assert!(matches!(err, QuicError::StreamReset(c) if c == code::H3_REQUEST_REJECTED));

    // No decoder-stream instructions (especially Stream Cancellation) may appear.
    let dec_read = timeout(Duration::from_millis(80), srv_dec.recv(&mut buf)).await;
    assert!(
      dec_read.is_err(),
      "rejected undecoded streams must emit zero bytes on QPACK decoder stream"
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
fn req_li_is_bounded_by_max_head_active_under_paused_accept() {
  let rt = Runtime::new().expect("runtime");
  rt.block_on(async {
    let rig = Rig::with_cfg(Some(128), Some(32), None);
    let (server_conn, client_conn) = rig.connect().await;

    let cfg = H3ConnCfg::default();
    let (server_h3, client_h3) = join(
      H3ServerConn::accept(server_conn, cfg),
      H3ClientConn::connect(client_conn, cfg),
    )
    .await;
    let mut server = server_h3.expect("server h3");
    let client = client_h3.expect("client h3");

    // Pause calling server.accept_request() while filling req_li up to max_head_active (= 64).
    let mut readers = Vec::with_capacity(64);
    for idx in 0..64 {
      let reader = client
        .open_request(static_get_head(&format!("/queued/{idx}")), b"")
        .await
        .expect("open queued request");
      readers.push(reader);
    }
    wait_until(|| server.accepted_max() == Some(63 * 4)).await;

    // Stream #65 must be rejected while req_li holds 64 unaccepted requests.
    let mut excess = client
      .open_request(static_get_head("/excess"), b"")
      .await
      .expect("open excess stream");
    let err = timeout(Duration::from_millis(500), excess.recv_head())
      .await
      .expect("excess recv_head timeout")
      .expect_err("65th queued request must be rejected");
    assert!(
      matches!(err, H3Error::Quic(QuicError::StreamReset(c)) if c == code::H3_REQUEST_REJECTED),
      "expected H3_REQUEST_REJECTED, got {err:?}"
    );

    // Accepting one request frees a slot so a fresh request succeeds.
    let first = timeout(Duration::from_secs(1), server.accept_request())
      .await
      .expect("accept first timeout")
      .expect("accept first")
      .expect("first request");
    let (_, _, writer) = first.into_part();
    writer
      .write_head(ResponseHead::new(200), true)
      .await
      .expect("reply first");

    let admitted = client
      .open_request(static_get_head("/after-drain"), b"")
      .await
      .expect("open post-drain request");
    readers.push(admitted);

    for _ in 1..65 {
      let req = timeout(Duration::from_secs(1), server.accept_request())
        .await
        .expect("accept queued timeout")
        .expect("accept queued")
        .expect("queued request");
      let (_, _, writer) = req.into_part();
      writer
        .write_head(ResponseHead::new(200), true)
        .await
        .expect("reply queued");
    }
    for reader in &mut readers {
      let (st, _) = reader.recv_head().await.expect("queued response");
      assert_eq!(st, 200);
    }

    server.stop();
    assert!(
      timeout(Duration::from_secs(1), server.accept_request())
        .await
        .expect("stop timeout")
        .expect("stop result")
        .is_none()
    );
    rig.stop();
  });
}

fn put_section_ack(out: &mut Vec<u8>, mut stream_id: u64) {
  if stream_id < 127 {
    out.push(0x80 | (stream_id as u8));
    return;
  }
  out.push(0xff);
  stream_id -= 127;
  while stream_id >= 128 {
    out.push(((stream_id & 0x7f) as u8) | 0x80);
    stream_id >>= 7;
  }
  out.push(stream_id as u8);
}

#[test]
fn qpack_output_buffer_overflow_closes_connection_with_excessive_load() {
  let rt = Runtime::new().expect("runtime");
  rt.block_on(async {
    // 64-byte initial stream flow-control window stalls the server's QPACK
    // encoder writer once QUIC's 1 MiB stream send buffer fills.
    let rig = Rig::with_cfg(Some(64), Some(32), Some(64));
    let (server_conn, client_conn) = rig.connect().await;

    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("h3 accept");
    let (_srv_ctrl, _srv_enc, _srv_dec) = accept_server_uni(&client_conn).await;

    // Advertise a 64 KiB QPACK dynamic table so the server encoder writes into enc_out.
    let ctrl = client_conn.open_uni().await.expect("ctrl uni");
    let mut settings_payload = Vec::new();
    varint::put(&mut settings_payload, 0x01); // SETTINGS_QPACK_MAX_TABLE_CAPACITY
    varint::put(&mut settings_payload, 64 * 1024);
    varint::put(&mut settings_payload, 0x07); // SETTINGS_QPACK_BLOCKED_STREAMS
    varint::put(&mut settings_payload, 64);
    let mut settings = Vec::new();
    varint::put(&mut settings, STREAM_CONTROL);
    put_frame(&mut settings, SETTINGS, &settings_payload);
    ctrl.send(&settings).await.expect("send settings");

    let dec_uni = client_conn.open_uni().await.expect("client decoder uni");
    let mut dec_hdr = Vec::new();
    varint::put(&mut dec_hdr, STREAM_QPACK_DECODER);
    dec_uni.send(&dec_hdr).await.expect("send dec uni type");

    // Emit ~60 KiB of uncompressible (`~`) encoder instructions per round until
    // QUIC's 1 MiB stream send buffer fills and `enc_out` exceeds 64 KiB.
    let val = vec![b'~'; 3000];
    let mut closed_err = None;
    for round in 0..64_usize {
      let Ok(stream) = client_conn.open_bidi().await else {
        break;
      };
      if stream.send(&static_get_frame(stream.id())).await.is_err() {
        break;
      }
      let _ = stream.finish();
      let req = match timeout(Duration::from_secs(1), server.accept_request())
        .await
        .expect("accept timeout")
      {
        Ok(Some(req)) => req,
        Ok(None) => panic!("connection closed cleanly instead of failing"),
        Err(err) => {
          closed_err = Some(err);
          break;
        }
      };
      let (_, _, writer) = req.into_part();
      let mut head = ResponseHead::new(200);
      for idx in 0..20 {
        head = head.header(format!("x-r{round:02}-{idx:02}").into_bytes(), val.clone());
      }
      let _ = writer.write_head(head, true).await;

      let mut ack = Vec::new();
      put_section_ack(&mut ack, stream.id());
      if dec_uni.send(&ack).await.is_err() {
        break;
      }
      sleep(Duration::from_millis(1)).await;
    }

    let err = match closed_err {
      Some(err) => err,
      None => {
        let Err(err) = timeout(Duration::from_secs(1), server.accept_request())
          .await
          .expect("accept_request overflow timeout")
        else {
          panic!("overflow must close connection");
        };
        err
      }
    };
    assert!(
      matches!(
        err,
        H3Error::H3 {
          code: code::H3_EXCESSIVE_LOAD,
          ..
        }
      ),
      "expected H3_EXCESSIVE_LOAD, got {err:?}"
    );
    rig.stop();
  });
}
