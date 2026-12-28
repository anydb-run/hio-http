use super::*;

#[test]
fn grease_frame_before_headers_is_skipped() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (mut server, client) = h3_pair(&rig).await;
    let stream = client.conn().open_bidi().await.expect("open bidi");
    let mut out = Vec::new();
    put_frame(&mut out, 0x21, b"grease");
    put_frame(&mut out, HEADERS, &request_section("/grease"));
    stream.send(&out).await.expect("request frames");
    stream.finish().expect("finish");

    let req = accept_one(&mut server).await;
    assert_eq!(req.head.path_str(), "/grease");
    let (_, mut body, writer) = req.into_part();
    let _ = body.read_all(1024).await;
    writer
      .write_head(ResponseHead::new(200), true)
      .await
      .expect("response head");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn data_before_headers_is_a_connection_error() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (mut server, client) = h3_pair(&rig).await;
    let stream = client.conn().open_bidi().await.expect("open bidi");
    let mut out = Vec::new();
    put_frame(&mut out, DATA, b"x");
    put_frame(&mut out, HEADERS, &request_section("/late"));
    stream.send(&out).await.expect("request frames");
    stream.finish().expect("finish");

    let err = expect_connection_error(&mut server).await;
    assert_eq!(err.code(), Some(code::H3_FRAME_UNEXPECTED));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn first_control_frame_must_be_setting() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_conn, client_conn) = rig.connect().await;
    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("server h3");
    let ctrl = client_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, DATA, b"");
    ctrl.send(&out).await.expect("control bytes");
    ctrl.finish().expect("finish");

    let err = expect_connection_error(&mut server).await;
    assert_eq!(err.code(), Some(code::H3_MISSING_SETTINGS));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn duplicate_control_stream_is_rejected() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_conn, client_conn) = rig.connect().await;
    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("server h3");
    for _ in 0..2 {
      let ctrl = client_conn.open_uni().await.expect("control stream");
      let mut out = vec![0];
      put_frame(&mut out, SETTINGS, b"");
      ctrl.send(&out).await.expect("control bytes");
      // Keep both streams open so the duplicate detection, not an early end of
      // the critical stream, must fail the connection.
    }

    let err = expect_connection_error(&mut server).await;
    assert_eq!(err.code(), Some(code::H3_STREAM_CREATION_ERROR));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn request_trailer_follows_the_body() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (mut server, client) = h3_pair(&rig).await;
    let stream = client.conn().open_bidi().await.expect("open bidi");
    let mut out = Vec::new();
    put_frame(&mut out, HEADERS, &request_section("/trailer"));
    put_frame(&mut out, DATA, b"abc");
    put_frame(
      &mut out,
      HEADERS,
      &field_section(&[(b"x-trailer".as_slice(), b"value".as_slice())]),
    );
    stream.send(&out).await.expect("request frames");
    stream.finish().expect("finish");

    let req = accept_one(&mut server).await;
    let (_, mut body, writer) = req.into_part();
    let data = body.read_all(1024).await.expect("request body");
    assert_eq!(data, b"abc");
    assert_eq!(body.trailer_li()[0].name.as_slice(), b"x-trailer");
    assert_eq!(body.trailer_li()[0].value.as_slice(), b"value");
    writer
      .write_head(ResponseHead::new(200), true)
      .await
      .expect("response head");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn body_shorter_than_content_length_is_a_message_error() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (mut server, client) = h3_pair(&rig).await;
    let stream = client.conn().open_bidi().await.expect("open bidi");
    let mut out = Vec::new();
    put_frame(
      &mut out,
      HEADERS,
      &field_section(&[
        (b":method".as_slice(), b"POST".as_slice()),
        (b":scheme".as_slice(), b"https".as_slice()),
        (b":path".as_slice(), b"/short".as_slice()),
        (b":authority".as_slice(), SERVER_NAME.as_bytes()),
        (b"content-length".as_slice(), b"10".as_slice()),
      ]),
    );
    put_frame(&mut out, DATA, b"12345");
    stream.send(&out).await.expect("request frames");
    stream.finish().expect("finish");

    let req = accept_one(&mut server).await;
    let (_, mut body, writer) = req.into_part();
    let err = body.read_all(1024).await.expect_err("short body");
    assert_eq!(err.code(), Some(code::H3_MESSAGE_ERROR));
    let _ = writer.reset(code::H3_MESSAGE_ERROR);

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn goaway_payload_must_encode_exactly_one_identifier() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_conn, client_conn) = rig.connect().await;
    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("server h3");
    let ctrl = client_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    put_frame(&mut out, GOAWAY, &[0, 0]);
    ctrl.send(&out).await.expect("control bytes");
    ctrl.finish().expect("finish");

    let err = expect_connection_error(&mut server).await;
    assert_eq!(err.code(), Some(code::H3_FRAME_ERROR));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn goaway_identifier_must_not_increase() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_conn, client_conn) = rig.connect().await;
    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("server h3");
    let ctrl = client_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    put_frame(&mut out, GOAWAY, &[4]);
    put_frame(&mut out, GOAWAY, &[8]);
    ctrl.send(&out).await.expect("control bytes");
    ctrl.finish().expect("finish");

    let err = expect_connection_error(&mut server).await;
    assert_eq!(err.code(), Some(code::H3_ID_ERROR));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn stream_reset_does_not_close_the_connection() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (mut server, client) = h3_pair(&rig).await;

    // A request that the client abandons must only end its own stream.
    let doomed = client.conn().open_bidi().await.expect("doomed stream");
    doomed.send(&[HEADERS as u8]).await.expect("partial frame");
    doomed
      .reset(code::H3_REQUEST_CANCELLED)
      .expect("stream reset");

    let client_task = spawn_local(async move {
      client
        .request(request_head("/after-reset", &[]), b"")
        .await
        .expect("response")
    });
    let req = accept_one(&mut server).await;
    assert_eq!(req.head.path_str(), "/after-reset");
    let (_, mut body, writer) = req.into_part();
    let _ = body.read_all(1024).await;
    writer
      .write_head(ResponseHead::new(200), true)
      .await
      .expect("response head");

    let resp = client_task.await.expect("client task");
    assert_eq!(resp.status, 200);

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn critical_encoder_stream_reset_fails_the_connection() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_conn, client_conn) = rig.connect().await;
    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("server h3");

    // Peer SETTINGS on the control stream, so a request head can decode.
    let ctrl = client_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    ctrl.send(&out).await.expect("control bytes");
    for _ in 0..200 {
      if server.peer_setting().is_some() {
        break;
      }
      sleep(Duration::from_millis(5)).await;
    }
    assert!(
      server.peer_setting().is_some(),
      "peer SETTINGS never arrived"
    );

    // A head that references an insert the encoder stream has not sent blocks
    // in `decode_block` until the critical stream fails.
    let stream = client_conn.open_bidi().await.expect("request stream");
    let mut block = Vec::new();
    put_qpack_int(&mut block, 2, 8, 0x00);
    put_qpack_int(&mut block, 0, 7, 0x00);
    let mut request = Vec::new();
    put_frame(&mut request, HEADERS, &block);
    stream.send(&request).await.expect("blocked request");

    let encoder = client_conn.open_uni().await.expect("encoder stream");
    encoder.send(&[2]).await.expect("encoder stream type");
    sleep(Duration::from_millis(50)).await;
    encoder
      .reset(code::H3_REQUEST_CANCELLED)
      .expect("stream reset");

    let err = expect_connection_error(&mut server).await;
    assert_eq!(err.code(), Some(code::H3_CLOSED_CRITICAL_STREAM));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn not_modified_with_content_length_has_no_body() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (mut server, client) = h3_pair(&rig).await;

    let client_task = spawn_local(async move {
      client
        .request(request_head("/cached", &[]), b"")
        .await
        .expect("response")
    });
    let req = accept_one(&mut server).await;
    let (_, mut body, writer) = req.into_part();
    let _ = body.read_all(1024).await;
    writer
      .write_head(
        ResponseHead::new(304).header("content-length", b"100".to_vec()),
        true,
      )
      .await
      .expect("response head");

    let resp = client_task.await.expect("client task");
    assert_eq!(resp.status, 304);
    assert!(resp.body.is_empty());
    let content_length = resp
      .header_li
      .iter()
      .find(|field| field.name.as_slice() == b"content-length")
      .map(|field| field.value.as_slice());
    assert_eq!(content_length, Some(b"100".as_slice()));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn scheme_case_and_connect_authority_are_validated() {
  // An upper-case HTTP scheme names the same scheme, so it still needs an
  // authority.
  let head = RequestHead::from_field(
    header_field_li(&[
      (b":method".as_slice(), b"GET".as_slice()),
      (b":scheme".as_slice(), b"HTTPS".as_slice()),
      (b":path".as_slice(), b"/".as_slice()),
      (b":authority".as_slice(), SERVER_NAME.as_bytes()),
    ]),
    16,
  )
  .expect("upper-case https scheme");
  assert_eq!(head.scheme.as_deref(), Some(b"HTTPS".as_slice()));

  let err = RequestHead::from_field(
    header_field_li(&[
      (b":method".as_slice(), b"GET".as_slice()),
      (b":scheme".as_slice(), b"HTTPS".as_slice()),
      (b":path".as_slice(), b"/".as_slice()),
    ]),
    16,
  )
  .expect_err("upper-case http scheme still needs an authority");
  assert!(matches!(err, H3Error::Head(_)));

  let err = RequestHead::from_field(
    header_field_li(&[
      (b":method".as_slice(), b"CONNECT".as_slice()),
      (b":authority".as_slice(), b"".as_slice()),
    ]),
    16,
  )
  .expect_err("CONNECT needs a non-empty authority");
  assert!(matches!(err, H3Error::Head(_)));

  let head = RequestHead {
    method: LocalBuf::from_static(b"CONNECT"),
    scheme: None,
    authority: Some(LocalBuf::new()),
    path: None,
    field_li: Vec::new(),
    content_length: None,
  };
  assert!(
    head.validate().is_err(),
    "empty CONNECT authority reached the wire"
  );

  let head = RequestHead {
    method: LocalBuf::from_static(b"GET"),
    scheme: Some(LocalBuf::from_static(b"HTTPS")),
    authority: None,
    path: Some(LocalBuf::from_static(b"/")),
    field_li: Vec::new(),
    content_length: None,
  };
  assert!(
    head.validate().is_err(),
    "upper-case http scheme reached the wire without an authority"
  );
}

#[test]
fn buffered_payload_does_not_block_the_body_read() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (mut server, client) = h3_pair(&rig).await;
    let stream = client.conn().open_bidi().await.expect("open bidi");
    let mut out = Vec::new();
    put_frame(&mut out, HEADERS, &request_section("/buffered"));
    // The DATA frame announces 32 bytes but only 14 arrive. The payload cached
    // right after the frame head must reach the caller instead of waiting for
    // the rest of the frame.
    put_varint(&mut out, DATA);
    put_varint(&mut out, 32);
    out.extend_from_slice(b"0123456789abcd");
    stream.send(&out).await.expect("partial DATA frame");
    // The stream stays open, so an extra receive would park forever.
    let req = accept_one(&mut server).await;
    let (_, mut body, writer) = req.into_part();
    let chunk = timeout(Duration::from_secs(5), body.next_chunk(1024))
      .await
      .expect("buffered payload must not wait for more bytes")
      .expect("body chunk")
      .expect("chunk present");
    assert_eq!(chunk, b"0123456789abcd");
    writer
      .write_head(ResponseHead::new(200), true)
      .await
      .expect("response head");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn malformed_request_only_resets_its_stream() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (mut server, client) = h3_pair(&rig).await;

    // A field section without `:method` fails the head with `Error::Head`.
    let stream = client.conn().open_bidi().await.expect("malformed stream");
    let (send, recv) = stream.split();
    let mut out = Vec::new();
    put_frame(
      &mut out,
      HEADERS,
      &field_section(&[(b":path".as_slice(), b"/bad".as_slice())]),
    );
    send.send(&out).await.expect("malformed request");
    send.finish().expect("finish");
    let mut buf = [0_u8; 64];
    let reset = timeout(Duration::from_secs(5), recv.recv(&mut buf))
      .await
      .expect("reset timeout")
      .expect_err("malformed request must be reset");
    assert!(
      matches!(reset, QuicError::StreamReset(reset_code) if reset_code == code::H3_MESSAGE_ERROR),
      "unexpected reset {reset:?}"
    );

    // The sibling stream on the same connection still completes.
    let client_task = spawn_local(async move {
      client
        .request(request_head("/sibling", &[]), b"")
        .await
        .expect("sibling response")
    });
    let req = accept_one(&mut server).await;
    assert_eq!(req.head.path_str(), "/sibling");
    let (_, mut body, writer) = req.into_part();
    let _ = body.read_all(1024).await;
    writer
      .write_head(ResponseHead::new(200), true)
      .await
      .expect("response head");
    let resp = client_task.await.expect("client task");
    assert_eq!(resp.status, 200);

    rig.client_flag.set();
    rig.server_flag.set();
  });
}
