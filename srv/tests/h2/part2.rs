use super::*;

#[test]
fn slow_handler_survives_read_timeout() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/slow", || async {
      sleep(Duration::from_millis(500)).await;
      Response::ok("slow")
    });
    let cfg = SrvCfg::new().with_read_timeout(Some(Duration::from_millis(50)));
    let _server =
      spawn_local(async move { Server::with_listener(listener).cfg(cfg).serve(app).await });

    let conn = h2_conn(&core, addr).await;
    let mut stream = conn
      .start_request(&req_head("GET", "/slow"), true)
      .await
      .expect("slow stream");
    // The request already ended, so the idle read timeout must not tear the
    // connection down while the handler is still working.
    assert_eq!(stream.recv_head().await.expect("slow head").status(), 200);
    assert_eq!(read_body(&mut stream).await, b"slow");
  });
}

#[test]
fn plain_h2c_fragmented_preface_multiplexes() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new()
      .get("/frag", || async { Response::ok("frag") })
      .get("/frag2", || async { Response::ok("frag2") });
    let _server = spawn_local(async move { Server::with_listener(listener).serve(app).await });

    let mut tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("h2c connect");
    for part in [&PREFACE[..4], &PREFACE[4..14], &PREFACE[14..]] {
      let (res, _) = tcp.write_all(part.to_vec()).await;
      res.expect("preface fragment");
      yield_now().await;
    }
    // RFC 9113 section 3.5: the client SETTINGS frame opens every connection.
    write_frame(&mut tcp, 0x4, 0x0, 0, &[]).await;

    let mut encoder = HpackEncoder::new();
    let first = encode_request(&mut encoder, "/frag");
    write_frame(&mut tcp, 0x1, 0x5, 1, &first).await;
    let second = encode_request(&mut encoder, "/frag2");
    write_frame(&mut tcp, 0x1, 0x5, 3, &second).await;

    let mut raw = Vec::new();
    let mut decoder = HpackDecoder::new();
    let mut body_one = Vec::new();
    let mut body_two = Vec::new();
    while body_one.is_empty() || body_two.is_empty() {
      let (kind, flag, id, payload) = recv_frame(&mut tcp, &mut raw).await;
      if kind == 0x1 {
        let decoded = decoder
          .decode(&payload, 64 * 1024, usize::MAX)
          .expect("response head");
        let field_li = decoded.field_li;
        assert!(
          field_li
            .iter()
            .any(|field| { field.name.as_slice() == b":status" && field.val.as_slice() == b"200" })
        );
      } else if kind == 0x0 && flag & 0x1 != 0 {
        match id {
          1 => body_one = payload,
          3 => body_two = payload,
          _ => {}
        }
      }
    }
    assert_eq!(body_one, b"frag");
    assert_eq!(body_two, b"frag2");
  });
}

#[test]
fn goaway_drains_existing_stream() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let started = Rc::new(Cell::new(false));
    let started_inner = Rc::clone(&started);
    let app = Router::new().get("/slow", move || {
      let started = Rc::clone(&started_inner);
      async move {
        started.set(true);
        for _ in 0..SLOW_TURN_CNT {
          yield_now().await;
        }
        Response::ok("drained")
      }
    });
    let flag = ShutdownFlag::new();
    let watch = flag.clone();
    let task = spawn_local(async move {
      Server::with_listener(listener)
        .with_shutdown_flag(flag)
        .serve(app)
        .await
    });

    let conn = h2_conn(&core, addr).await;
    let mut stream = conn
      .start_request(&req_head("GET", "/slow"), true)
      .await
      .expect("slow stream");
    assert!(wait_until(&started).await, "handler must start");
    driver.inject_signal(SignalKind::Terminate);
    for _ in 0..WAIT_TURN_CNT {
      if watch.hit() && conn.goaway_received() {
        break;
      }
      yield_now().await;
    }
    assert!(watch.hit(), "flag must be set");
    assert!(conn.goaway_received(), "server must announce GOAWAY");
    let head = stream.recv_head().await.expect("slow head");
    assert_eq!(head.status(), 200);
    assert_eq!(read_body(&mut stream).await, b"drained");
    drop(conn);
    task.await.expect("server task").expect("serve");
  });
}

/// A `GOAWAY` already sent keeps its `last_stream_id` when the link fails.
#[test]
fn goaway_last_stream_id_never_increases() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let started = Rc::new(Cell::new(false));
    let release = Rc::new(Cell::new(false));
    let started_inner = Rc::clone(&started);
    let release_inner = Rc::clone(&release);
    let app = Router::new().get("/slow", move || {
      let started = Rc::clone(&started_inner);
      let release = Rc::clone(&release_inner);
      async move {
        started.set(true);
        // Hold the stream open so the drain keeps the connection alive while
        // the test sends the frames after the graceful `GOAWAY`.
        while !release.get() {
          yield_now().await;
        }
        Response::ok("slow")
      }
    });
    let flag = ShutdownFlag::new();
    let _server = spawn_local(async move {
      Server::with_listener(listener)
        .cfg(SrvCfg::new().with_drain_timeout(Duration::from_secs(30)))
        .with_shutdown_flag(flag)
        .serve(app)
        .await
    });

    let mut tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("h2c connect");
    let (res, _) = tcp.write_all(PREFACE.to_vec()).await;
    res.expect("preface");
    write_frame(&mut tcp, 0x4, 0x0, 0, &[]).await;

    let mut encoder = HpackEncoder::new();
    let mut raw = Vec::new();
    let block = encode_request(&mut encoder, "/slow");
    write_frame(&mut tcp, 0x1, 0x5, 1, block.as_slice()).await;
    assert!(wait_until(&started).await, "handler must start");

    // The graceful shutdown queues `GOAWAY` for the high-water mark of 1.
    driver.inject_signal(SignalKind::Terminate);
    loop {
      let (kind, _flag, _id, payload) = recv_frame(&mut tcp, &mut raw).await;
      if kind == 0x7 {
        assert_eq!(
          u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]),
          1,
          "the first GOAWAY reports the existing stream"
        );
        break;
      }
    }

    // Stream 3 arrives after the `GOAWAY`: it is accepted into the id space and
    // refused, which used to raise `last_stream_id` to 3.
    let block = encode_request(&mut encoder, "/ok");
    write_frame(&mut tcp, 0x1, 0x5, 3, block.as_slice()).await;
    loop {
      let (kind, _flag, id, payload) = recv_frame(&mut tcp, &mut raw).await;
      if kind == 0x3 && id == 3 {
        assert_eq!(
          u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]),
          CODE_REFUSED,
          "a stream after the GOAWAY is refused"
        );
        break;
      }
    }

    // A header block on an even stream is a connection error, so the server
    // fails the link. Its `GOAWAY` must repeat the latched id, not 3.
    let block = encode_request(&mut encoder, "/ok");
    write_frame(&mut tcp, 0x1, 0x5, 2, block.as_slice()).await;
    loop {
      let (kind, _flag, _id, payload) = recv_frame(&mut tcp, &mut raw).await;
      if kind == 0x7 {
        assert_eq!(
          u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]),
          1,
          "RFC 9113 section 6.8 forbids raising last_stream_id"
        );
        break;
      }
    }
    release.set(true);
  });
}

/// The advertised and enforced header list size use the same RFC 9113 unit.
#[test]
fn header_list_size_matches_advertised_limit() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let core = NetCore::new(Rc::clone(&driver));
    let (listener, addr) = bind(&core).await;
    let app = Router::new().get("/small", || async { Response::ok("small") });
    // The base head is 42 + 43 + 43 + 51 = 179 bytes plus 37 for `x-pad`, so a
    // 41-byte value sits one byte over this ceiling and a 40-byte value fits.
    let cfg = SrvCfg::new().with_max_head_len(256);
    let _server =
      spawn_local(async move { Server::with_listener(listener).cfg(cfg).serve(app).await });

    let mut tcp = TcpStream::connect(core.clone(), addr)
      .await
      .expect("h2c connect");
    let (res, _) = tcp.write_all(PREFACE.to_vec()).await;
    res.expect("preface");
    write_frame(&mut tcp, 0x4, 0x0, 0, &[]).await;

    let mut encoder = HpackEncoder::new();
    let over = encode_request_pad(&mut encoder, "/small", &"x".repeat(41));
    write_frame(&mut tcp, 0x1, 0x5, 1, &over).await;
    let mut raw = Vec::new();
    loop {
      let (kind, _flag, id, payload) = recv_frame(&mut tcp, &mut raw).await;
      if kind == 0x3 && id == 1 {
        assert_eq!(
          &payload,
          &0xbu32.to_be_bytes(),
          "ENHANCE_YOUR_CALM expected"
        );
        break;
      }
      assert_ne!(kind, 0x1, "the oversize head must never reach the wire");
    }

    let ok = encode_request_pad(&mut encoder, "/small", &"x".repeat(40));
    write_frame(&mut tcp, 0x1, 0x5, 3, &ok).await;
    let mut decoder = HpackDecoder::new();
    let body =
      loop {
        let (kind, flag, id, payload) = recv_frame(&mut tcp, &mut raw).await;
        if kind == 0x1 && id == 3 {
          let decoded = decoder
            .decode(&payload, 64 * 1024, usize::MAX)
            .expect("response head");
          assert!(decoded.field_li.iter().any(|field| {
            field.name.as_slice() == b":status" && field.val.as_slice() == b"200"
          }));
        } else if kind == 0x0 && flag & 0x1 != 0 && id == 3 {
          break payload;
        } else {
          assert_ne!(kind, 0x3, "the in-limit head must not be reset");
        }
      };
    assert_eq!(body, b"small");
  });
}
