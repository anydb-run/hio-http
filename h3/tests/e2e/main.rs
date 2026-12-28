//! HTTP/3 request, streaming, cancellation and GOAWAY over real loopback UDP.

#[path = "../common/mod.rs"]
pub(crate) mod common;

pub(crate) use std::{
  cell::Cell,
  rc::Rc,
  time::{Duration, Instant},
};

pub(crate) use common::{Rig, Runtime, SERVER_NAME};
pub(crate) use hio_buf::LocalBuf;
pub(crate) use hio_exec::{join, sleep, spawn_local, timeout, yield_now};
pub(crate) use hio_h3::{
  CANCEL_PUSH, DATA, Error as H3Error, GOAWAY, H3ClientConn, H3ConnCfg, H3ServerConn, HEADERS,
  HeaderField, MAX_PUSH_ID, PUSH_PROMISE, RequestHead, ResponseHead, SETTINGS, code,
};
pub(crate) use hio_quic::{Error as QuicError, varint};
pub(crate) use itoa::Buffer;

/// Builds a request head.
pub(crate) fn request_head(path: &str, extra: &[(&str, &str)]) -> RequestHead {
  RequestHead {
    method: LocalBuf::from_static(b"POST"),
    scheme: Some(LocalBuf::from_static(b"https")),
    authority: Some(LocalBuf::from_static(SERVER_NAME.as_bytes())),
    path: Some(LocalBuf::copy_from_slice(path.as_bytes())),
    field_li: extra
      .iter()
      .map(|(name, value)| HeaderField::new(name.as_bytes().to_vec(), value.as_bytes().to_vec()))
      .collect(),
    content_length: None,
  }
}

/// Longest a test waits for a connection to report its close reason.
pub(crate) const CLOSE_WAIT: Duration = Duration::from_secs(5);

/// Completes the HTTP/3 layer over a fresh QUIC pair.
pub(crate) async fn h3_pair(rig: &Rig) -> (H3ServerConn, H3ClientConn) {
  let (server_conn, client_conn) = rig.connect().await;
  let cfg = H3ConnCfg::default();
  let (server, client) = join(
    H3ServerConn::accept(server_conn, cfg),
    H3ClientConn::connect(client_conn, cfg),
  )
  .await;
  (server.expect("server h3"), client.expect("client h3"))
}

/// Waits for one decoded request.
pub(crate) async fn accept_one(server: &mut H3ServerConn) -> hio_h3::H3Request {
  timeout(Duration::from_secs(5), server.accept_request())
    .await
    .expect("accept timeout")
    .expect("accept")
    .expect("request")
}

/// Waits for the connection error `server` must report.
pub(crate) async fn expect_connection_error(server: &mut H3ServerConn) -> hio_h3::Error {
  timeout(Duration::from_secs(5), server.accept_request())
    .await
    .expect("connection-error timeout")
    .err()
    .expect("connection must fail")
}

/// Waits for the client connection to close and returns its close cause.
///
/// The wait yields to the executor instead of sleeping, so the control-stream
/// task that fails the connection runs on the next turn.
pub(crate) async fn wait_close_code(client: &H3ClientConn, wait: Duration) -> (bool, u64, String) {
  let start = Instant::now();
  loop {
    if let Some(reason) = client.conn().close_reason() {
      return reason;
    }
    assert!(
      start.elapsed() < wait,
      "connection did not close within {wait:?}"
    );
    yield_now().await;
  }
}

/// Waits for the client connection to close with `want`.
pub(crate) async fn expect_close_code(client: &H3ClientConn, want: u64) {
  let (_, err_code, reason) = wait_close_code(client, CLOSE_WAIT).await;
  assert_eq!(err_code, want, "{reason}");
}

/// Appends one QUIC variable-length integer.
pub(crate) fn put_varint(out: &mut Vec<u8>, val: u64) {
  if val < 1 << 6 {
    out.push(val as u8);
  } else if val < 1 << 14 {
    out.extend_from_slice(&((val as u16) | 0x4000).to_be_bytes());
  } else if val < 1 << 30 {
    out.extend_from_slice(&((val as u32) | 0x8000_0000).to_be_bytes());
  } else {
    out.extend_from_slice(&(val | 0xc000_0000_0000_0000).to_be_bytes());
  }
}

/// Appends one QPACK prefixed integer.
pub(crate) fn put_qpack_int(out: &mut Vec<u8>, val: u64, prefix: u8, first: u8) {
  let mask = (1_u16 << prefix) - 1;
  if val < u64::from(mask) {
    out.push(first | val as u8);
    return;
  }
  out.push(first | mask as u8);
  let mut rest = val - u64::from(mask);
  while rest >= 128 {
    out.push((rest as u8 & 0x7f) | 0x80);
    rest >>= 7;
  }
  out.push(rest as u8);
}

/// Appends one frame.
pub(crate) fn put_frame(out: &mut Vec<u8>, ty: u64, payload: &[u8]) {
  put_varint(out, ty);
  put_varint(out, payload.len() as u64);
  out.extend_from_slice(payload);
}

/// One literal name and value pair.
pub(crate) type FieldPair<'a> = (&'a [u8], &'a [u8]);

/// Builds a QPACK field section with literal names and no dynamic reference.
pub(crate) fn field_section(field_li: &[FieldPair<'_>]) -> Vec<u8> {
  let mut out = vec![0, 0];
  for (name, value) in field_li {
    put_qpack_int(&mut out, name.len() as u64, 3, 0x20);
    out.extend_from_slice(name);
    put_qpack_int(&mut out, value.len() as u64, 7, 0x00);
    out.extend_from_slice(value);
  }
  out
}

/// Builds a minimal GET request head for `path`.
pub(crate) fn request_section(path: &str) -> Vec<u8> {
  field_section(&[
    (b":method".as_slice(), b"GET".as_slice()),
    (b":scheme".as_slice(), b"https".as_slice()),
    (b":path".as_slice(), path.as_bytes()),
    (b":authority".as_slice(), SERVER_NAME.as_bytes()),
  ])
}

/// Builds decoded header fields from literal name and value pairs.
pub(crate) fn header_field_li(field_li: &[FieldPair<'_>]) -> Vec<HeaderField> {
  field_li
    .iter()
    .map(|(name, value)| HeaderField::new(name.to_vec(), value.to_vec()))
    .collect()
}

#[test]
fn informational_heads_are_capped() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    for (info_cnt, expect_ok) in [(8_usize, true), (9, false)] {
      let rig = Rig::with_cfg(None, None, None);
      let (mut server, client) = h3_pair(&rig).await;
      let client_task = spawn_local(async move {
        let mut reader = client
          .open_request(request_head("/info", &[]), b"")
          .await
          .expect("open request");
        reader.recv_head().await.map(|(status, _)| status)
      });
      let req = accept_one(&mut server).await;
      let (_, mut body, writer) = req.into_part();
      let _ = body.read_all(1024).await;
      for _ in 0..info_cnt {
        writer
          .write_head(ResponseHead::new(103), false)
          .await
          .expect("informational head");
      }
      writer
        .write_head(ResponseHead::new(200), true)
        .await
        .expect("final head");

      let res = client_task.await.expect("client task");
      if expect_ok {
        assert_eq!(res.expect("final response"), 200);
      } else {
        let err = res.expect_err("an info flood must fail");
        assert_eq!(err.code(), Some(code::H3_MESSAGE_ERROR));
        assert!(!err.is_connection(), "the stream alone must be reset");
      }

      rig.stop();
    }
  });
}

#[test]
fn request_response_and_dynamic_compression() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_conn, client_conn) = rig.connect().await;
    let cfg = H3ConnCfg::default();
    let (server_h3, client_h3) = join(
      H3ServerConn::accept(server_conn, cfg),
      H3ClientConn::connect(client_conn, cfg),
    )
    .await;
    let mut server_h3 = server_h3.expect("server h3");
    let client_h3 = client_h3.expect("client h3");

    let server_task = spawn_local(async move {
      for _ in 0..3 {
        let Ok(Some(req)) = server_h3.accept_request().await else {
          break;
        };
        let (head, mut body, writer) = req.into_part();
        let path = head.path_str().to_string();
        let data = body.read_all(1 << 20).await.expect("request body");
        let mut num = Buffer::new();
        let resp = ResponseHead::new(200)
          .header("x-path", path.into_bytes())
          .header("x-len", num.format(data.len()).as_bytes().to_vec());
        writer.write_head(resp, false).await.expect("response head");
        writer
          .write_chunk(&data, true)
          .await
          .expect("response body");
      }
    });

    for idx in 0..3_u8 {
      let body = vec![b'a' + idx; 128 * 1024];
      let resp = client_h3
        .request(
          request_head("/echo", &[("x-trace", "repeated-value")]),
          &body,
        )
        .await
        .expect("response");
      assert_eq!(resp.status, 200);
      assert_eq!(resp.body, body);
      let path = resp
        .header_li
        .iter()
        .find(|field| field.name.as_slice() == b"x-path")
        .map(|field| field.value.as_slice());
      assert_eq!(path, Some(b"/echo".as_slice()));
    }
    server_task.await.expect("server task");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn zero_chunk_size_returns_none_without_panicking() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (mut server, client) = h3_pair(&rig).await;
    let server_task = spawn_local(async move {
      let req = accept_one(&mut server).await;
      let (_, mut body, writer) = req.into_part();
      let _ = body.read_all(1024).await;
      writer
        .write_head(ResponseHead::new(200), false)
        .await
        .expect("head");
      writer.write_chunk(b"abc", true).await.expect("body");
    });
    let mut reader = client
      .open_request(request_head("/zero", &[]), b"")
      .await
      .expect("open request");
    let (status, _) = reader.recv_head().await.expect("head");
    assert_eq!(status, 200);
    assert!(
      reader
        .next_chunk(0)
        .await
        .expect("zero chunk size must not error")
        .is_none()
    );
    assert_eq!(
      reader
        .next_chunk(1024)
        .await
        .expect("body after zero-size read")
        .as_deref(),
      Some(b"abc".as_slice())
    );
    server_task.await.expect("server task");
  });
}

#[test]
fn connection_specific_response_fields_are_rejected() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_conn, client_conn) = rig.connect().await;
    let cfg = H3ConnCfg::default();
    let (server_h3, client_h3) = join(
      H3ServerConn::accept(server_conn, cfg),
      H3ClientConn::connect(client_conn, cfg),
    )
    .await;
    let mut server_h3 = server_h3.expect("server h3");
    let client_h3 = client_h3.expect("client h3");

    let server_task = spawn_local(async move {
      let mut rejected_li = Vec::new();
      for _ in 0..5 {
        let Ok(Some(req)) = server_h3.accept_request().await else {
          break;
        };
        let (head, mut body, writer) = req.into_part();
        let _ = body.read_all(1 << 20).await;
        let resp = match head.path_str() {
          "/conn" => ResponseHead::new(200).header("connection", b"close".to_vec()),
          "/te" => ResponseHead::new(200).header("te", b"trailers".to_vec()),
          "/upper" => ResponseHead::new(200).header("X-Upper", b"1".to_vec()),
          "/status" => ResponseHead::new(700),
          _ => ResponseHead::new(200)
            .header("set-cookie", b"a=b".to_vec())
            .header("content-type", b"text/plain".to_vec())
            .header("x-ok", b"1".to_vec()),
        };
        rejected_li.push(writer.write_head(resp, true).await.is_err());
      }
      rejected_li
    });

    for path in ["/conn", "/te", "/upper", "/status"] {
      assert!(
        client_h3
          .request(request_head(path, &[]), b"")
          .await
          .is_err(),
        "{path} must be rejected before the field reaches the wire"
      );
    }
    let ok = client_h3
      .request(request_head("/ok", &[]), b"")
      .await
      .expect("ordinary response field");
    assert_eq!(ok.status, 200);
    let set_cookie = ok
      .header_li
      .iter()
      .find(|field| field.name.as_slice() == b"set-cookie")
      .map(|field| field.value.as_slice());
    assert_eq!(set_cookie, Some(b"a=b".as_slice()));
    assert_eq!(
      server_task.await.expect("server task"),
      [true, true, true, true, false]
    );

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn response_oversized_for_peer_is_rejected() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_conn, client_conn) = rig.connect().await;
    let client_cfg = H3ConnCfg {
      max_head_len: 64,
      ..H3ConnCfg::default()
    };
    let (server_h3, client_h3) = join(
      H3ServerConn::accept(server_conn, H3ConnCfg::default()),
      H3ClientConn::connect(client_conn, client_cfg),
    )
    .await;
    let mut server_h3 = server_h3.expect("server h3");
    let client_h3 = client_h3.expect("client h3");

    let server_task = spawn_local(async move {
      let Ok(Some(req)) = server_h3.accept_request().await else {
        return;
      };
      let (_head, mut body, writer) = req.into_part();
      let _ = body.read_all(1 << 20).await;
      let resp = ResponseHead::new(200).header("x-test", vec![b'v'; 64]);
      assert!(
        writer.write_head(resp, true).await.is_err(),
        "a field section above the peer limit must not be encoded"
      );
    });
    let result = client_h3.request(request_head("/big", &[]), b"").await;
    assert!(
      result.is_err(),
      "the peer must observe the reset, got {result:?}"
    );
    server_task.await.expect("server task");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn client_stop_sending_wakes_the_server_writer() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_conn, client_conn) = rig.connect().await;
    let cfg = H3ConnCfg::default();
    let (server_h3, client_h3) = join(
      H3ServerConn::accept(server_conn, cfg),
      H3ClientConn::connect(client_conn, cfg),
    )
    .await;
    let mut server_h3 = server_h3.expect("server h3");
    let client_h3 = client_h3.expect("client h3");
    let cancelled = Rc::new(Cell::new(false));

    let server_cancel = Rc::clone(&cancelled);
    let server_task = spawn_local(async move {
      let Ok(Some(req)) = server_h3.accept_request().await else {
        return;
      };
      let (_, mut body, writer) = req.into_part();
      let _ = body.read_all(1 << 20).await;
      writer
        .write_head(ResponseHead::new(200), false)
        .await
        .expect("response head");
      writer.write_data(b"first").await.expect("first chunk");
      let stop = writer.stopped();
      let result = timeout(Duration::from_secs(5), stop).await;
      if let Ok(Ok(_)) = result {
        server_cancel.set(true);
      }
    });

    let mut reader = client_h3
      .open_request(request_head("/stream", &[]), b"")
      .await
      .expect("open request");
    let (status, _) = reader.recv_head().await.expect("response head");
    assert_eq!(status, 200);
    let chunk = reader
      .next_chunk(1024)
      .await
      .expect("first chunk")
      .expect("chunk present");
    assert_eq!(chunk, b"first");
    reader
      .cancel(code::H3_REQUEST_CANCELLED)
      .expect("cancel response");
    server_task.await.expect("server task");
    assert!(
      cancelled.get(),
      "server writer did not observe STOP_SENDING"
    );

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn dropped_response_reader_stops_the_server_writer() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_h3, client_h3) = h3_pair(&rig).await;
    let mut server_h3 = server_h3;
    let stopped = Rc::new(Cell::new(false));

    let server_stopped = Rc::clone(&stopped);
    let server_task = spawn_local(async move {
      let req = accept_one(&mut server_h3).await;
      let (_, _body, writer) = req.into_part();
      writer
        .write_head(ResponseHead::new(200), false)
        .await
        .expect("response head");
      writer.write_data(b"first").await.expect("first chunk");
      let observed = timeout(Duration::from_secs(5), writer.stopped()).await;
      server_stopped.set(matches!(
        observed,
        Ok(Ok(code)) if code == code::H3_REQUEST_CANCELLED
      ));

      // The same connection must stay usable after the abandoned stream.
      let req = accept_one(&mut server_h3).await;
      let (_, mut body, writer) = req.into_part();
      let _ = body.read_all(1 << 20).await;
      writer
        .write_head(ResponseHead::new(200), true)
        .await
        .expect("second response head");
    });

    let mut reader = client_h3
      .open_request(request_head("/stream", &[]), b"")
      .await
      .expect("open request");
    let (status, _) = reader.recv_head().await.expect("response head");
    assert_eq!(status, 200);
    assert_eq!(
      reader.next_chunk(1024).await.expect("chunk").as_deref(),
      Some(&b"first"[..])
    );
    // Dropping the reader without `cancel` must send STOP_SENDING itself.
    drop(reader);

    // The same connection must stay usable after the abandoned stream.
    let resp = client_h3
      .request(request_head("/again", &[]), b"")
      .await
      .expect("second request");
    assert_eq!(resp.status, 200);

    server_task.await.expect("server task");
    assert!(
      stopped.get(),
      "the server writer did not observe STOP_SENDING after the drop"
    );

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn dropped_request_body_stops_the_client_sender() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (mut server_h3, client_h3) = h3_pair(&rig).await;

    let server_task = spawn_local(async move {
      let req = accept_one(&mut server_h3).await;
      let (_, body, _writer) = req.into_part();
      // Abandoning the body must stop the peer before it fills the windows.
      drop(body);
      sleep(Duration::from_secs(2)).await;
    });

    let body = vec![7_u8; 2 * 1024 * 1024];
    let result = timeout(
      Duration::from_secs(5),
      client_h3.request(request_head("/big", &[]), &body),
    )
    .await
    .expect("request must not hang");
    assert!(
      matches!(
        result,
        Err(H3Error::Quic(QuicError::StreamStop(code))) if code == code::H3_REQUEST_CANCELLED
      ),
      "expected a STOP_SENDING failure, got {result:?}"
    );

    server_task.await.expect("server task");
    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn invalid_goaway_preserves_the_next_send() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    for limit in [4, varint::MAX - 3] {
      let rig = Rig::with_cfg(None, None, None);
      let (mut server, client) = h3_pair(&rig).await;
      for id in [1, 2, 3, 1_u64 << 62] {
        let err = server.goaway_with(id).await.expect_err("invalid stream id");
        assert_eq!(err.code(), Some(code::H3_ID_ERROR));
      }
      // Complete a round trip before checking that the peer saw no GOAWAY.
      let mut reader = client
        .open_request(request_head("/", &[]), b"")
        .await
        .expect("request");
      let (_, _body, writer) = accept_one(&mut server).await.into_part();
      writer
        .write_head(ResponseHead::new(200), true)
        .await
        .expect("response");
      assert_eq!(reader.recv_head().await.expect("head").0, 200);
      assert_eq!(client.goaway_id(), None);

      server.goaway_with(limit).await.expect("valid GOAWAY");
      timeout(Duration::from_secs(5), async {
        while client.goaway_id().is_none() {
          sleep(Duration::from_millis(5)).await;
        }
      })
      .await
      .expect("GOAWAY timeout");
      assert_eq!(client.goaway_id(), Some(limit));
      rig.client_flag.set();
      rig.server_flag.set();
    }
  });
}

#[test]
fn goaway_keeps_an_accepted_stream_running() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_conn, client_conn) = rig.connect().await;
    let cfg = H3ConnCfg::default();
    let (server_h3, client_h3) = join(
      H3ServerConn::accept(server_conn, cfg),
      H3ClientConn::connect(client_conn, cfg),
    )
    .await;
    let mut server_h3 = server_h3.expect("server h3");
    let client_h3 = client_h3.expect("client h3");
    let accepted = Rc::new(Cell::new(None));
    let accepted_task = Rc::clone(&accepted);

    let server_task = spawn_local(async move {
      let Ok(Some(req)) = server_h3.accept_request().await else {
        return;
      };
      let (_, mut body, writer) = req.into_part();
      let _ = body.read_all(1 << 20).await;
      accepted_task.set(server_h3.accepted_max());
      server_h3.goaway().await.expect("goaway");
      writer
        .write_head(ResponseHead::new(200), false)
        .await
        .expect("head");
      for _ in 0..4 {
        writer.write_data(b"chunk").await.expect("chunk");
        sleep(Duration::from_millis(10)).await;
      }
      writer.finish().expect("finish");
    });

    let mut reader = client_h3
      .open_request(request_head("/long", &[]), b"")
      .await
      .expect("open request");
    let (status, _) = reader.recv_head().await.expect("head");
    assert_eq!(status, 200);
    let body = reader.read_all(1 << 20).await.expect("body");
    assert_eq!(body, b"chunkchunkchunkchunk");
    assert_eq!(accepted.get(), Some(0), "server accepted no stream");
    for _ in 0..50 {
      if client_h3.goaway_id().is_some() {
        break;
      }
      sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(
      client_h3.goaway_id(),
      Some(4),
      "GOAWAY must name the first refused stream"
    );
    server_task.await.expect("server task");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

mod part2;
mod part3;
