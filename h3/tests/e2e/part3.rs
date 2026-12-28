use super::*;

#[test]
fn not_modified_with_data_is_rejected() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (mut server, client) = h3_pair(&rig).await;

    let client_task = spawn_local(async move {
      client
        .request(request_head("/cached", &[]), b"")
        .await
        .expect_err("bodyless response must fail")
    });
    let req = accept_one(&mut server).await;
    let (_, mut body, writer) = req.into_part();
    let _ = body.read_all(1024).await;
    writer
      .write_head(ResponseHead::new(304), false)
      .await
      .expect("response head");
    writer.write_data(b"forbidden").await.expect("DATA frame");
    writer.finish().expect("finish");

    let err = client_task.await.expect("client task");
    assert_eq!(err.code(), Some(code::H3_MESSAGE_ERROR));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn stopped_response_head_releases_the_encoder() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    // A single blocked stream makes the dynamic-table budget observable: the
    // failed head has to release its reference before the sibling may use it.
    let (server_conn, client_conn) = rig.connect().await;
    let client_cfg = H3ConnCfg {
      qpack_blocked_stream: 1,
      ..H3ConnCfg::default()
    };
    let (server, client) = join(
      H3ServerConn::accept(server_conn, H3ConnCfg::default()),
      H3ClientConn::connect(client_conn, client_cfg),
    )
    .await;
    let mut server = server.expect("server h3");
    let client = client.expect("client h3");

    let reader = client
      .open_request(request_head("/stop", &[]), b"")
      .await
      .expect("open request");
    let req = accept_one(&mut server).await;
    let (_, mut body, writer) = req.into_part();
    let _ = body.read_all(1024).await;
    reader.cancel(code::H3_REQUEST_CANCELLED).expect("cancel");
    let stop = timeout(Duration::from_secs(5), writer.stopped())
      .await
      .expect("stop timeout");
    assert!(stop.is_ok(), "server writer did not observe STOP_SENDING");
    // A field outside the static table reserves a dynamic reference, so the
    // failed head exercises the `RefGuard` release path.
    let err = writer
      .write_head(
        ResponseHead::new(200).header("x-test", b"dynamic-value".to_vec()),
        true,
      )
      .await
      .expect_err("a head on a stopped stream must fail");
    assert!(!err.is_connection());

    // The encoder references released by the failed head leave the dynamic
    // table usable for the sibling request.
    let client_task = spawn_local(async move {
      client
        .request(request_head("/after", &[]), b"")
        .await
        .expect("sibling response")
    });
    let req = accept_one(&mut server).await;
    let (_, mut body, writer) = req.into_part();
    let _ = body.read_all(1024).await;
    writer
      .write_head(
        ResponseHead::new(200).header("x-test", b"dynamic-value".to_vec()),
        true,
      )
      .await
      .expect("response head");
    let resp = client_task.await.expect("client task");
    assert_eq!(resp.status, 200);

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn client_rejects_an_unaligned_goaway_identifier() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_conn, client_conn) = rig.connect().await;
    let ctrl = server_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    put_frame(&mut out, GOAWAY, &[5]);
    ctrl.send(&out).await.expect("control bytes");
    ctrl.finish().expect("finish");

    let client = H3ClientConn::connect(client_conn, H3ConnCfg::default())
      .await
      .expect("client h3");
    // A GOAWAY identifier that is not a multiple of four is an H3_ID_ERROR
    // close, not an ordinary shutdown, so the exact code is asserted.
    expect_close_code(&client, code::H3_ID_ERROR).await;

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn client_rejects_a_server_push_stream() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_conn, client_conn) = rig.connect().await;
    let ctrl = server_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    ctrl.send(&out).await.expect("control bytes");

    let client = H3ClientConn::connect(client_conn, H3ConnCfg::default())
      .await
      .expect("client h3");
    // No MAX_PUSH_ID was sent, so any push stream is an H3_ID_ERROR.
    let push = server_conn.open_uni().await.expect("push stream");
    push.send(&[1]).await.expect("push type");
    expect_close_code(&client, code::H3_ID_ERROR).await;

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn server_rejects_cancel_push_without_a_promise() {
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
    put_frame(&mut out, CANCEL_PUSH, &[0]);
    ctrl.send(&out).await.expect("control bytes");

    let err = expect_connection_error(&mut server).await;
    assert_eq!(err.code(), Some(code::H3_ID_ERROR));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn server_rejects_a_decreasing_max_push_id() {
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
    put_frame(&mut out, MAX_PUSH_ID, &[4]);
    put_frame(&mut out, MAX_PUSH_ID, &[1]);
    ctrl.send(&out).await.expect("control bytes");

    let err = expect_connection_error(&mut server).await;
    assert_eq!(err.code(), Some(code::H3_ID_ERROR));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn server_accepts_an_equal_max_push_id() {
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
    put_frame(&mut out, MAX_PUSH_ID, &[4]);
    // RFC 9114 7.2.7 forbids a reduction, not a repeat, so this must survive.
    put_frame(&mut out, MAX_PUSH_ID, &[4]);
    ctrl.send(&out).await.expect("control bytes");

    let stream = client_conn.open_bidi().await.expect("request stream");
    let mut request = Vec::new();
    put_frame(&mut request, HEADERS, &request_section("/equal-push"));
    stream.send(&request).await.expect("request head");
    stream.finish().expect("finish");

    let req = accept_one(&mut server).await;
    assert_eq!(req.head.path_str(), "/equal-push");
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
fn client_rejects_cancel_push_without_a_promise() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_conn, client_conn) = rig.connect().await;
    let ctrl = server_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    put_frame(&mut out, CANCEL_PUSH, &[0]);
    ctrl.send(&out).await.expect("control bytes");

    let client = H3ClientConn::connect(client_conn, H3ConnCfg::default())
      .await
      .expect("client h3");
    expect_close_code(&client, code::H3_ID_ERROR).await;

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn head_budget_bounds_a_lazy_response_head_read() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_conn, client_conn) = rig.connect().await;
    // The client only opens a request once the server SETTINGS arrived.
    let ctrl = server_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    ctrl.send(&out).await.expect("settings");

    let client = H3ClientConn::connect(
      client_conn,
      H3ConnCfg {
        read_timeout: Some(Duration::from_secs(2)),
        head_timeout: Duration::from_millis(100),
        ..H3ConnCfg::default()
      },
    )
    .await
    .expect("client h3");
    let mut reader = client
      .open_request(request_head("/slow", &[]), b"")
      .await
      .expect("open request");

    let stream = server_conn.accept_bidi().await.expect("request stream");
    let (send, _recv) = stream.split();
    let mut block = Vec::new();
    put_qpack_int(&mut block, 0, 8, 0x00);
    put_qpack_int(&mut block, 0, 7, 0x00);
    // Static index 25 is `:status: 200`.
    put_qpack_int(&mut block, 25, 6, 0xc0);
    let mut head = Vec::new();
    put_frame(&mut head, HEADERS, &block);

    // Five head bytes at 40 ms each spend 200 ms, twice the budget and far
    // inside `read_timeout`, so only the total head budget can stop the read.
    let drip = spawn_local(async move {
      for byte in &head {
        if send.send(&[*byte]).await.is_err() {
          return;
        }
        sleep(Duration::from_millis(40)).await;
      }
      send.finish().expect("finish");
    });
    let start = Instant::now();
    let err = reader
      .next_chunk(4096)
      .await
      .expect_err("the lazy head read must honor the head budget");
    assert_eq!(err.code(), Some(code::H3_INTERNAL_ERROR));
    assert!(
      start.elapsed() < Duration::from_secs(1),
      "the budget must fire before the drip completes: {:?}",
      start.elapsed()
    );
    drip.await.expect("drip task");
    assert!(client.conn().close_reason().is_some());

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn writer_fail_stream_level_only_resets_its_stream() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (mut server, client) = h3_pair(&rig).await;

    let server_task = spawn_local(async move {
      let req = accept_one(&mut server).await;
      let (_, mut body, writer) = req.into_part();
      let _ = body.read_all(1 << 20).await;
      writer.fail(H3Error::Head("rejected"));
      let req = accept_one(&mut server).await;
      let (_, mut body, writer) = req.into_part();
      let _ = body.read_all(1 << 20).await;
      writer
        .write_head(ResponseHead::new(200), true)
        .await
        .expect("sibling response head");
    });

    let mut reader = client
      .open_request(request_head("/fail", &[]), b"")
      .await
      .expect("open request");
    let err = reader.recv_head().await.expect_err("reset response");
    assert!(
      matches!(err, H3Error::Quic(QuicError::StreamReset(code)) if code == code::H3_MESSAGE_ERROR),
      "unexpected error {err:?}"
    );
    drop(reader);

    let resp = client
      .request(request_head("/sibling", &[]), b"")
      .await
      .expect("sibling response");
    assert_eq!(resp.status, 200);
    server_task.await.expect("server task");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn writer_fail_connection_error_closes_the_connection() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (mut server, client) = h3_pair(&rig).await;

    let server_task = spawn_local(async move {
      let req = accept_one(&mut server).await;
      let (_, mut body, writer) = req.into_part();
      let _ = body.read_all(1 << 20).await;
      writer.fail(H3Error::h3(code::H3_FRAME_UNEXPECTED, "test"));
    });

    let mut reader = client
      .open_request(request_head("/boom", &[]), b"")
      .await
      .expect("open request");
    let err = reader.recv_head().await.expect_err("closed response");
    assert!(err.is_connection(), "unexpected error {err:?}");
    drop(reader);
    assert!(
      client
        .request(request_head("/after", &[]), b"")
        .await
        .is_err(),
      "connection must stay closed"
    );
    server_task.await.expect("server task");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn push_promise_before_the_head_is_an_id_error() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_conn, client_conn) = rig.connect().await;
    // The client opens a request only after the server SETTINGS arrived.
    let ctrl = server_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    ctrl.send(&out).await.expect("settings");

    let client = H3ClientConn::connect(client_conn, H3ConnCfg::default())
      .await
      .expect("client h3");
    let mut reader = client
      .open_request(request_head("/pp-head", &[]), b"")
      .await
      .expect("open request");
    let stream = server_conn.accept_bidi().await.expect("request stream");
    let (send, _recv) = stream.split();
    let mut frames = Vec::new();
    // Push id 0 against the unset maximum, with the smallest QPACK section.
    put_frame(&mut frames, PUSH_PROMISE, &[0x00, 0x00, 0x00, 0xc0]);
    send.send(&frames).await.expect("push promise");
    send.finish().expect("finish");

    let err = reader
      .recv_head()
      .await
      .expect_err("a push promise before the head must fail");
    assert_eq!(err.code(), Some(code::H3_ID_ERROR));
    assert!(err.is_connection(), "unexpected error {err:?}");
    expect_close_code(&client, code::H3_ID_ERROR).await;

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn push_promise_after_the_head_is_an_id_error() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (server_conn, client_conn) = rig.connect().await;
    let ctrl = server_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    ctrl.send(&out).await.expect("settings");

    let client = H3ClientConn::connect(client_conn, H3ConnCfg::default())
      .await
      .expect("client h3");
    let mut reader = client
      .open_request(request_head("/pp-body", &[]), b"")
      .await
      .expect("open request");
    let stream = server_conn.accept_bidi().await.expect("request stream");
    let (send, _recv) = stream.split();
    let mut frames = Vec::new();
    put_frame(
      &mut frames,
      HEADERS,
      &field_section(&[(b":status".as_slice(), b"200".as_slice())]),
    );
    put_frame(&mut frames, PUSH_PROMISE, &[0x00, 0x00, 0x00, 0xc0]);
    send.send(&frames).await.expect("response frames");
    send.finish().expect("finish");

    let (status, _) = reader.recv_head().await.expect("head");
    assert_eq!(status, 200);
    let err = reader
      .read_all(1024)
      .await
      .expect_err("a push promise after the head must fail");
    assert_eq!(err.code(), Some(code::H3_ID_ERROR));
    assert!(err.is_connection(), "unexpected error {err:?}");
    expect_close_code(&client, code::H3_ID_ERROR).await;

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn server_rejects_push_promise_on_a_request_stream() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::with_cfg(None, None, None);
    let (mut server, client) = h3_pair(&rig).await;
    let stream = client.conn().open_bidi().await.expect("open bidi");
    let mut out = Vec::new();
    put_frame(&mut out, HEADERS, &request_section("/pp-server"));
    put_frame(&mut out, PUSH_PROMISE, &[0x00, 0x00, 0x00, 0xc0]);
    stream.send(&out).await.expect("request frames");
    stream.finish().expect("finish");

    let req = accept_one(&mut server).await;
    let (_, mut body, _writer) = req.into_part();
    let err = body
      .read_all(1024)
      .await
      .expect_err("a client push promise must fail the server");
    assert_eq!(err.code(), Some(code::H3_FRAME_UNEXPECTED));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}
