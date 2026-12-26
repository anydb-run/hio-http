//! Regression tests for panic-free HTTP/3 head/body APIs, non-duplicate
//! STOP_SENDING, and QPACK blocked-stream cancellation cleanup (`R5L2_25`, `AR113_01`).

mod common;

use core::time::Duration;

use common::{Rig, Runtime};
use hio_exec::{spawn_local, timeout};
use hio_h3::{
  DATA, H3ConnCfg, H3ServerConn, HEADERS, QpackEncoder, RequestHead, ResponseHead, SETTINGS, code,
};
use hio_quic::{Error as QuicError, QuicConn, QuicRecvStream, varint};

const STREAM_CONTROL: u64 = 0x00;
const STREAM_QPACK_ENCODER: u64 = 0x02;
const STREAM_QPACK_DECODER: u64 = 0x03;

fn put_frame(out: &mut Vec<u8>, ty: u64, payload: &[u8]) {
  varint::put(out, ty);
  varint::put(out, payload.len() as u64);
  out.extend_from_slice(payload);
}

fn static_post_frame(stream_id: u64) -> Vec<u8> {
  let mut enc = QpackEncoder::new(0, 0);
  let (block, _) = enc.encode(
    stream_id,
    [
      (&b":method"[..], &b"POST"[..]),
      (&b":scheme"[..], &b"https"[..]),
      (&b":authority"[..], &b"localhost"[..]),
      (&b":path"[..], &b"/reject"[..]),
    ],
  );
  let mut frame = Vec::with_capacity(block.len() + 8);
  put_frame(&mut frame, HEADERS, &block);
  frame
}

async fn accept_server_dec(conn: &QuicConn) -> QuicRecvStream {
  let mut dec = None;
  for _ in 0..3 {
    let stream = conn.accept_uni().await.expect("accept server uni");
    let mut ty = [0_u8; 1];
    let n = stream.recv(&mut ty).await.expect("read uni type");
    assert_eq!(n, 1);
    match u64::from(ty[0]) {
      STREAM_CONTROL | STREAM_QPACK_ENCODER => {}
      STREAM_QPACK_DECODER => dec = Some(stream),
      other => panic!("unexpected uni stream type {other}"),
    }
  }
  dec.expect("decoder uni")
}

async fn read_stream_cancel(dec: &QuicRecvStream) -> (u64, Vec<u8>) {
  let mut raw = Vec::with_capacity(4);
  let mut first = [0_u8; 1];
  let n = timeout(Duration::from_millis(500), dec.recv(&mut first))
    .await
    .expect("decoder cancellation timeout")
    .expect("decoder recv");
  assert_eq!(n, 1);
  assert_eq!(
    first[0] & 0xc0,
    0x40,
    "expected Stream Cancellation instruction"
  );
  raw.push(first[0]);
  let prefix = u64::from(first[0] & 0x3f);
  if prefix < 63 {
    return (prefix, raw);
  }
  let mut val = 63_u64;
  let mut shift = 0_u32;
  loop {
    let mut byte = [0_u8; 1];
    let n = timeout(Duration::from_millis(500), dec.recv(&mut byte))
      .await
      .expect("decoder varint timeout")
      .expect("decoder varint recv");
    assert_eq!(n, 1);
    raw.push(byte[0]);
    val += u64::from(byte[0] & 0x7f) << shift;
    if byte[0] & 0x80 == 0 {
      return (val, raw);
    }
    shift += 7;
  }
}

#[test]
fn request_head_non_utf8_method_returns_empty_without_panic() {
  let head = RequestHead {
    method: vec![0xff, 0xfe].into(),
    scheme: Some("https".into()),
    authority: Some("localhost".into()),
    path: Some("/".into()),
    field_li: Vec::new(),
    content_length: None,
  };
  assert_eq!(head.method_str(), "");
}

#[test]
fn explicit_stop_sending_prevents_duplicate_drop_stop_and_cancellation() {
  let rt = Runtime::new().expect("runtime");
  rt.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_conn, client_conn) = rig.connect().await;

    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("h3 accept");
    let srv_dec = accept_server_dec(&client_conn).await;

    let ctrl = client_conn.open_uni().await.expect("ctrl uni");
    let mut settings = Vec::new();
    varint::put(&mut settings, STREAM_CONTROL);
    put_frame(&mut settings, SETTINGS, &[]);
    ctrl.send(&settings).await.expect("send settings");

    let stream = client_conn.open_bidi().await.expect("open bidi");
    stream
      .send(&static_post_frame(stream.id()))
      .await
      .expect("send headers");

    let req = timeout(Duration::from_secs(1), server.accept_request())
      .await
      .expect("accept timeout")
      .expect("accept")
      .expect("request");

    // Mimic `hio_srv::h3::reject`: explicit stop_sending(H3_MESSAGE_ERROR)
    // followed by dropping `req` (and thus `RequestBody` / `BodyReader`).
    req
      .body
      .stop_sending(code::H3_MESSAGE_ERROR)
      .expect("stop_sending");
    let _ = req.send.reset(code::H3_MESSAGE_ERROR);
    drop(req);

    // Peer must observe H3_MESSAGE_ERROR (never overwritten by H3_REQUEST_CANCELLED).
    let stopped_code = timeout(Duration::from_millis(500), stream.stopped())
      .await
      .expect("stopped timeout")
      .expect("stopped result");
    assert_eq!(stopped_code, code::H3_MESSAGE_ERROR);

    let mut buf = [0_u8; 16];
    let reset_err = timeout(Duration::from_millis(500), stream.recv(&mut buf))
      .await
      .expect("recv timeout")
      .expect_err("stream must be reset");
    assert!(matches!(reset_err, QuicError::StreamReset(c) if c == code::H3_MESSAGE_ERROR));

    // Drop must not emit a QPACK Stream Cancellation instruction either.
    assert!(
      timeout(Duration::from_millis(80), srv_dec.recv(&mut buf))
        .await
        .is_err(),
      "BodyReader::drop after explicit stop_sending must not emit QPACK cancellation"
    );

    server.stop();
    let drained = timeout(Duration::from_secs(1), server.accept_request())
      .await
      .expect("stop timeout")
      .expect("stop result");
    assert!(drained.is_none());
    rig.stop();
  });
}

#[test]
fn blocked_trailer_timeout_and_stop_sending_still_cancels_qpack_slot() {
  let rt = Runtime::new().expect("runtime");
  rt.block_on(async {
    let rig = Rig::with_cfg(Some(64), Some(16), None);
    let (server_conn, client_conn) = rig.connect().await;

    let cfg = H3ConnCfg::default();
    let blocked_max = cfg.qpack_blocked_stream as usize;
    let mut server = H3ServerConn::accept(server_conn, cfg)
      .await
      .expect("h3 accept");
    let srv_dec = accept_server_dec(&client_conn).await;

    let ctrl = client_conn.open_uni().await.expect("ctrl uni");
    let mut settings = Vec::new();
    varint::put(&mut settings, STREAM_CONTROL);
    put_frame(&mut settings, SETTINGS, &[]);
    ctrl.send(&settings).await.expect("send settings");

    let enc_uni = client_conn.open_uni().await.expect("client encoder uni");
    let mut enc_hdr = Vec::new();
    varint::put(&mut enc_hdr, STREAM_QPACK_ENCODER);
    enc_uni.send(&enc_hdr).await.expect("send enc uni type");

    // Set dynamic table capacity on the server decoder while holding back all
    // insert instructions so every trailer referencing the dynamic table blocks.
    let mut enc = QpackEncoder::new(4096, blocked_max as u64);
    let cap_instr = enc.take_pending();
    enc_uni.send(&cap_instr).await.expect("send set capacity");

    let mut deferred_inserts = Vec::new();
    for round in 0..blocked_max {
      let stream = client_conn.open_bidi().await.expect("open blocked bidi");
      stream
        .send(&static_post_frame(stream.id()))
        .await
        .expect("send head");

      let val = format!("v{round}");
      let (trailer_block, _) = enc.encode(stream.id(), [(&b"x-trailer"[..], val.as_bytes())]);
      deferred_inserts.extend_from_slice(&enc.take_pending());

      let mut payload = Vec::new();
      put_frame(&mut payload, DATA, b"hi");
      put_frame(&mut payload, HEADERS, &trailer_block);
      stream.send(&payload).await.expect("send body+trailer");
      stream.finish().expect("finish blocked stream");

      let req = timeout(Duration::from_secs(1), server.accept_request())
        .await
        .expect("accept blocked request timeout")
        .expect("accept blocked request")
        .expect("blocked request");
      let (_, mut body, _writer) = req.into_part();

      // Cancelling `read_all` on timeout while `decode_block` is awaiting
      // `table_notify`, then calling `body.stop_sending` + dropping `body`,
      // must still emit Stream Cancellation and release `blocked_li`.
      let read_res = timeout(Duration::from_millis(50), body.read_all(1024)).await;
      assert!(read_res.is_err(), "blocked trailer must wait for inserts");
      let _ = body.stop_sending(code::H3_REQUEST_CANCELLED);
      drop(body);

      let (cancelled_id, raw_cancel) = read_stream_cancel(&srv_dec).await;
      assert_eq!(cancelled_id, stream.id());
      enc
        .feed_decoder(&raw_cancel)
        .expect("feed decoder cancellation");
    }

    // A 17th stream with a blocked trailer must still be accepted into the
    // blocked queue and decode cleanly once deferred inserts arrive.
    let ok_stream = client_conn.open_bidi().await.expect("open 17th bidi");
    ok_stream
      .send(&static_post_frame(ok_stream.id()))
      .await
      .expect("send 17th head");
    let (ok_trailer, _) = enc.encode(ok_stream.id(), [(&b"x-trailer"[..], &b"v16"[..])]);
    deferred_inserts.extend_from_slice(&enc.take_pending());
    let mut ok_payload = Vec::new();
    put_frame(&mut ok_payload, DATA, b"hi");
    put_frame(&mut ok_payload, HEADERS, &ok_trailer);
    ok_stream
      .send(&ok_payload)
      .await
      .expect("send 17th body+trailer");
    ok_stream.finish().expect("finish 17th stream");

    let req_ok = timeout(Duration::from_secs(1), server.accept_request())
      .await
      .expect("accept 17th timeout")
      .expect("accept 17th")
      .expect("17th request");
    let (_, mut body_ok, writer_ok) = req_ok.into_part();
    let read_task = spawn_local(async move {
      let data = timeout(Duration::from_secs(2), body_ok.read_all(1024))
        .await
        .expect("unblocked trailer timeout")
        .expect("unblocked trailer must decode cleanly");
      let trailers = body_ok.trailer_li().to_vec();
      writer_ok
        .write_head(ResponseHead::new(200), true)
        .await
        .expect("reply ok");
      (data, trailers)
    });
    enc_uni
      .send(&deferred_inserts)
      .await
      .expect("send deferred inserts");

    let (data, trailers) = read_task.await.expect("read_task");
    assert_eq!(data, b"hi");
    assert_eq!(trailers.len(), 1);
    assert_eq!(trailers[0].name.as_slice(), b"x-trailer");
    assert_eq!(trailers[0].value.as_slice(), b"v16");

    server.stop();
    let drained = timeout(Duration::from_secs(1), server.accept_request())
      .await
      .expect("stop timeout")
      .expect("stop result");
    assert!(drained.is_none());
    rig.stop();
  });
}
