use super::*;

/// Encodes one GET request header block with the shared encoder.
pub(crate) fn encode_request(encoder: &mut HpackEncoder, path: &str) -> LocalBuf {
  let mut block = LocalBufMut::new();
  encoder.encode_header(&mut block, ":method", "GET");
  encoder.encode_header(&mut block, ":scheme", "http");
  encoder.encode_header(&mut block, ":path", path);
  encoder.encode_header(&mut block, ":authority", "localhost");
  block.freeze()
}

/// Encodes one request head with an extra `x-pad` field.
pub(crate) fn encode_request_pad(encoder: &mut HpackEncoder, path: &str, pad: &str) -> LocalBuf {
  let mut block = LocalBufMut::new();
  encoder.encode_header(&mut block, ":method", "GET");
  encoder.encode_header(&mut block, ":scheme", "http");
  encoder.encode_header(&mut block, ":path", path);
  encoder.encode_header(&mut block, ":authority", "localhost");
  encoder.encode_header(&mut block, "x-pad", pad);
  block.freeze()
}

/// Writes one frame over a plain transport.
pub(crate) async fn write_frame<S: AsyncWriteRent>(
  io: &mut S,
  kind: u8,
  flag: u8,
  id: u32,
  payload: &[u8],
) {
  let mut out = Vec::with_capacity(9 + payload.len());
  out.push((payload.len() >> 16) as u8);
  out.push((payload.len() >> 8) as u8);
  out.push(payload.len() as u8);
  out.push(kind);
  out.push(flag);
  out.extend_from_slice(&id.to_be_bytes());
  out.extend_from_slice(payload);
  let (res, _) = io.write_all(out).await;
  res.expect("frame write");
}

/// Reads one frame from a plain transport.
pub(crate) async fn recv_frame<S: AsyncReadRent>(
  io: &mut S,
  buf: &mut Vec<u8>,
) -> (u8, u8, u32, Vec<u8>) {
  loop {
    if buf.len() >= 9 {
      let len = (usize::from(buf[0]) << 16) | (usize::from(buf[1]) << 8) | usize::from(buf[2]);
      if buf.len() >= 9 + len {
        let kind = buf[3];
        let flag = buf[4];
        let id = u32::from_be_bytes([buf[5], buf[6], buf[7], buf[8]]) & 0x7fff_ffff;
        let payload = buf[9..9 + len].to_vec();
        buf.drain(..9 + len);
        return (kind, flag, id, payload);
      }
    }
    let chunk = LocalBufMut::with_cap(8192);
    let (res, back) = io.read(chunk).await;
    let cnt = res.expect("frame read");
    assert!(cnt > 0, "connection closed inside a frame");
    buf.extend_from_slice(&back.as_slice()[..cnt]);
  }
}

/// Builds one trusting client and the server configuration.
#[cfg(feature = "tls")]
#[expect(
  clippy::disallowed_types,
  reason = "rustls requires Arc for shared TLS config"
)]
pub(crate) fn tls_material() -> (Arc<ServerConfig>, ClientConfig, ClientConfig) {
  let cert_der = CertificateDer::from(hio_fixture::LOCALHOST_CERT_DER);
  let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(hio_fixture::KEY_DER));
  let mut server = ServerConfig::builder_with_provider(Arc::new(default_provider()))
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_no_client_auth()
    .with_single_cert(vec![cert_der.clone()], key)
    .expect("server configuration");
  server.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
  let client = |alpn: &[u8]| {
    let mut root = RootCertStore::empty();
    root.add(cert_der.clone()).expect("trust anchor");
    let mut cfg = ClientConfig::builder_with_provider(Arc::new(default_provider()))
      .with_safe_default_protocol_versions()
      .expect("safe protocol versions")
      .with_root_certificates(root)
      .with_no_client_auth();
    cfg.alpn_protocols = vec![alpn.to_vec(), b"http/1.1".to_vec()];
    cfg
  };
  (Arc::new(server), client(b"h2"), client(b"http/1.1"))
}

/// Builds a client that resolves `localhost` and trusts the test anchor.
#[cfg(feature = "tls")]
pub(crate) fn tls_client(
  driver: &Rc<MockDriver>,
  core: &NetCore<MockDriver>,
  cfg: ClientConfig,
  alpn: AlpnPolicy,
) -> Rc<Client<MockDriver, MockDriver>> {
  let mut map = HashMap::new();
  map.insert(
    SERVER_NAME.to_owned(),
    vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
  );
  let resolver = Resolver::new(core.clone(), DnsCfg::new().with_host_map(map));
  Rc::new(
    ClientBuilder::new(Rc::clone(driver))
      .with_clock(Rc::clone(driver))
      .with_resolver(resolver)
      .with_tls_cfg(cfg)
      .with_alpn(alpn)
      .build()
      .expect("TLS client"),
  )
}

#[test]
fn informational_status_becomes_internal_error() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new()
      .get("/early", || async {
        Response::new(StatusCode::from_u16(103))
      })
      .get("/ok", || async { Response::ok("ok") });
    let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

    let conn = h2_conn(&core, addr).await;
    let mut early = conn
      .start_request(&req_head("GET", "/early"), true)
      .await
      .expect("early stream");
    assert_eq!(early.recv_head().await.expect("early head").status(), 500);
    assert_eq!(read_body(&mut early).await, b"");

    let mut ok = conn
      .start_request(&req_head("GET", "/ok"), true)
      .await
      .expect("ok stream");
    assert_eq!(ok.recv_head().await.expect("ok head").status(), 200);
    assert_eq!(read_body(&mut ok).await, b"ok");
  });
}

/// A HEADERS frame dripped past the total budget closes the connection.
#[test]
fn head_timeout_bounds_a_dripped_headers_frame() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/ok", || async { Response::ok("ok") });
    let cfg = SrvCfg::new().with_head_timeout(Duration::from_millis(100));
    let _server =
      spawn_local(async move { Server::with_listener(listener).cfg(cfg).serve(app).await });

    let mut tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("h2c connect");
    let (res, _) = tcp.write_all(PREFACE.to_vec()).await;
    res.expect("preface");
    write_frame(&mut tcp, 0x4, 0x0, 0, &[]).await;

    let mut encoder = HpackEncoder::new();
    let block = encode_request(&mut encoder, "/ok");
    let mut frame = Vec::with_capacity(9 + block.len());
    frame.push((block.len() >> 16) as u8);
    frame.push((block.len() >> 8) as u8);
    frame.push(block.len() as u8);
    frame.push(0x1);
    frame.push(0x5);
    frame.extend_from_slice(&1u32.to_be_bytes());
    frame.extend_from_slice(block.as_slice());
    // Drip four header bytes over 90 ms, then stop; the 100 ms budget must fire
    // before the frame header is even complete.
    for byte in &frame[..4] {
      let (res, _) = tcp.write_all(vec![*byte]).await;
      res.expect("drip");
      sleep(Duration::from_millis(30)).await;
    }

    let mut closed = false;
    for _ in 0..16 {
      let buf = LocalBufMut::with_cap(256);
      let Ok((res, _)) = timeout(Duration::from_millis(300), tcp.read(buf)).await else {
        break;
      };
      match res {
        Ok(0) | Err(_) => {
          closed = true;
          break;
        }
        Ok(_) => {}
      }
    }
    assert!(closed, "the server must close a head past its budget");
  });
}

/// A DATA frame dripped past the head budget stays bounded by the read timeout.
#[test]
fn head_timeout_does_not_bound_a_dripped_data_frame() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().post("/echo", |ctx: hio_srv::Ctx<()>| async move {
      Response::from_vec(StatusCode::OK, ctx.body().to_vec())
    });
    let cfg = SrvCfg::new()
      .with_head_timeout(Duration::from_millis(100))
      .with_read_timeout(Some(Duration::from_millis(200)));
    let _server =
      spawn_local(async move { Server::with_listener(listener).cfg(cfg).serve(app).await });

    let mut tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("h2c connect");
    let (res, _) = tcp.write_all(PREFACE.to_vec()).await;
    res.expect("preface");
    write_frame(&mut tcp, 0x4, 0x0, 0, &[]).await;

    let mut encoder = HpackEncoder::new();
    let mut block = LocalBufMut::new();
    encoder.encode_header(&mut block, ":method", "POST");
    encoder.encode_header(&mut block, ":scheme", "http");
    encoder.encode_header(&mut block, ":path", "/echo");
    encoder.encode_header(&mut block, ":authority", "localhost");
    write_frame(&mut tcp, 0x1, 0x4, 1, block.as_slice()).await;

    let payload = b"abcde";
    let mut data_head = vec![0, 0, payload.len() as u8, 0x0, 0x1];
    data_head.extend_from_slice(&1u32.to_be_bytes());
    let (res, _) = tcp.write_all(data_head).await;
    res.expect("data head");
    for byte in payload {
      let (res, _) = tcp.write_all(vec![*byte]).await;
      res.expect("data drip");
      sleep(Duration::from_millis(30)).await;
    }

    let mut raw = Vec::new();
    let mut decoder = HpackDecoder::new();
    let body =
      loop {
        let (kind, flag, id, payload) = recv_frame(&mut tcp, &mut raw).await;
        if kind == 0x1 && id == 1 {
          let decoded = decoder
            .decode(&payload, 64 * 1024, usize::MAX)
            .expect("response head");
          assert!(decoded.field_li.iter().any(|field| {
            field.name.as_slice() == b":status" && field.val.as_slice() == b"200"
          }));
        } else if kind == 0x0 && flag & 0x1 != 0 && id == 1 {
          break payload;
        }
      };
    assert_eq!(body, payload);
  });
}

/// A `Duration::MAX` head budget saturates instead of overflowing the deadline.
#[test]
fn max_head_timeout_serves_a_request() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/ok", || async { Response::ok("ok") });
    let cfg = SrvCfg::new().with_head_timeout(Duration::MAX);
    let _server =
      spawn_local(async move { Server::with_listener(listener).cfg(cfg).serve(app).await });

    let conn = h2_conn(&core, addr).await;
    let mut stream = conn
      .start_request(&req_head("GET", "/ok"), true)
      .await
      .expect("stream");
    // The outer bound turns a regression panic in the server task into a test
    // failure instead of a hang.
    let head = timeout(Duration::from_secs(5), stream.recv_head())
      .await
      .expect("head before the outer bound")
      .expect("head");
    assert_eq!(head.status(), 200);
    assert_eq!(read_body(&mut stream).await, b"ok");
  });
}

/// The HTTP/2 head budget runs on the executor clock.
#[test]
fn head_timeout_expires_on_the_virtual_clock() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/ok", || async { Response::ok("ok") });
    let cfg = SrvCfg::new().with_head_timeout(Duration::from_millis(60));
    let _server =
      spawn_local(async move { Server::with_listener(listener).cfg(cfg).serve(app).await });

    let mut tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("h2c connect");
    let (res, _) = tcp.write_all(PREFACE.to_vec()).await;
    res.expect("preface");
    write_frame(&mut tcp, 0x4, 0x0, 0, &[]).await;

    // Three frame-header bytes, 30 virtual milliseconds apart, outlast the
    // 60 ms budget before the frame header is even complete.
    let mut closed = false;
    for byte in &[0u8, 0, 4] {
      let (res, _) = tcp.write_all(vec![*byte]).await;
      if res.is_err() {
        closed = true;
        break;
      }
      sleep(Duration::from_millis(30)).await;
    }
    if !closed {
      for _ in 0..16 {
        let buf = LocalBufMut::with_cap(256);
        let Ok((res, _)) = timeout(Duration::from_millis(300), tcp.read(buf)).await else {
          break;
        };
        match res {
          Ok(0) | Err(_) => {
            closed = true;
            break;
          }
          Ok(_) => {}
        }
      }
    }
    assert!(
      closed,
      "the server must close a head past its virtual budget"
    );
  });
}

#[test]
fn body_timeout_resets_only_the_expired_stream() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(driver);
    let (listener, addr) = bind(&core).await;
    let app = Router::new().post("/", || async { Response::ok("ok") });
    let cfg = SrvCfg::new()
      .with_body_timeout(Duration::from_millis(100))
      .with_read_timeout(None);
    let _server = spawn_local(Server::with_listener(listener).cfg(cfg).serve(app));
    let conn = h2_conn(&core, addr).await;
    let head = req_head("POST", "/");
    let mut slow = conn.start_request(&head, false).await.expect("slow stream");
    sleep(Duration::from_millis(60)).await;
    slow
      .send_data(LocalBuf::from_static(b"x"), false)
      .await
      .expect("partial body");
    let mut other = conn
      .start_request(&head, false)
      .await
      .expect("second stream");
    let result = timeout(Duration::from_millis(70), slow.recv_head())
      .await
      .expect("body deadline");
    assert!(matches!(
      result,
      Err(ReqError::H2 {
        code: CODE_CANCEL,
        ..
      })
    ));
    other
      .send_data(LocalBuf::from_static(b"y"), true)
      .await
      .expect("complete body");
    assert_eq!(other.recv_head().await.expect("response").status(), 200);
  });
}

#[test]
fn reset_drops_the_route_future_and_releases_its_permit() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(driver);
    let (listener, addr) = bind(&core).await;
    let started = Rc::new(Cell::new(false));
    let app = Router::new()
      .get("/hold", {
        let started = Rc::clone(&started);
        move || {
          let running = Rc::clone(&started);
          async move {
            running.set(true);
            pending::<Response>().await
          }
        }
      })
      .get("/", || async { Response::ok("ok") });
    let cfg = SrvCfg::new().with_max_stream_limit(1);
    let _server = spawn_local(Server::with_listener(listener).cfg(cfg).serve(app));
    let conn = h2_conn(&core, addr).await;
    let stream = conn
      .start_request(&req_head("GET", "/hold"), true)
      .await
      .expect("stream");
    assert!(wait_until(&started).await);
    drop(stream);
    for _ in 0..WAIT_TURN_CNT {
      if Rc::strong_count(&started) == 2 {
        break;
      }
      yield_now().await;
    }
    assert_eq!(Rc::strong_count(&started), 2);
    let mut next = conn
      .start_request(&req_head("GET", "/"), true)
      .await
      .expect("next");
    assert_eq!(next.recv_head().await.expect("response").status(), 200);
  });
}

#[test]
fn expiring_last_body_disarms_idle_timeout_during_another_route() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(driver);
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/slow", || async {
      sleep(Duration::from_millis(300)).await;
      Response::ok("done")
    });
    let cfg = SrvCfg::new()
      .with_body_timeout(Duration::from_millis(50))
      .with_read_timeout(Some(Duration::from_millis(100)));
    let _server = spawn_local(Server::with_listener(listener).cfg(cfg).serve(app));
    let conn = h2_conn(&core, addr).await;
    let mut route = conn
      .start_request(&req_head("GET", "/slow"), true)
      .await
      .expect("route");
    let mut partial = conn
      .start_request(&req_head("POST", "/"), false)
      .await
      .expect("partial");
    assert!(matches!(
      partial.recv_head().await,
      Err(ReqError::H2 {
        code: CODE_CANCEL,
        ..
      })
    ));
    assert_eq!(
      route.recv_head().await.expect("slow response").status(),
      200
    );
    assert_eq!(read_body(&mut route).await, b"done");
  });
}
