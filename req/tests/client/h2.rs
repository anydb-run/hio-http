//! HTTP/2 multiplexing, GOAWAY replay, field filtering and file upload.

use std::{cell::Cell, net::Ipv4Addr, rc::Rc};

use hio_buf::LocalBuf;
use hio_exec::{Executor, spawn_local, yield_now};
use hio_fs::{File, OpenOpt, create_dir_all};
use hio_h2::frame::PREFACE;
use hio_http_base::vocab::StatusCode;
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_req::{AlpnPolicy, ClientBuilder, ReqError};
use hio_tcp::TcpListener;
use hio_trait::{AsyncReadRent, AsyncWriteRent, DriverCfg};

use super::{
  common::H2_STREAM_CNT,
  h2_common::{
    FLAG_ACK, FRAME_GOAWAY, FRAME_HEADER, FRAME_SETTING, accept_h2, accept_h2_route,
    build_h2_client, read_frame, read_raw, serve_h2, write_frame,
  },
};

/// Upload length of the HTTP/2 file test, below the initial stream window so an
/// echo fits on the way back without peer-side flow control.
#[cfg(miri)]
const H2_UPLOAD_LEN: usize = 8 * 1024;
/// Upload length of the HTTP/2 file test.
#[cfg(not(miri))]
const H2_UPLOAD_LEN: usize = 32 * 1024;

/// Peer that advertises one stream, then sends `GOAWAY` covering it.
async fn serve_h2_goaway<S: AsyncReadRent + AsyncWriteRent>(
  mut stream: S,
  saw_first: Rc<Cell<bool>>,
  release: Rc<Cell<bool>>,
) {
  let got = read_raw(&mut stream, PREFACE.len()).await;
  assert_eq!(got.as_slice(), PREFACE);
  // SETTINGS_MAX_CONCURRENT_STREAMS (0x3) = 1.
  let mut settings = [0u8; 6];
  settings[..2].copy_from_slice(&0x3u16.to_be_bytes());
  settings[2..].copy_from_slice(&1u32.to_be_bytes());
  write_frame(&mut stream, FRAME_SETTING, 0, 0, &settings).await;
  loop {
    let (kind, flag, _id, _payload) = read_frame(&mut stream).await;
    match kind {
      FRAME_SETTING if flag & FLAG_ACK == 0 => {
        write_frame(&mut stream, FRAME_SETTING, FLAG_ACK, 0, &[]).await;
      }
      FRAME_HEADER => {
        saw_first.set(true);
        break;
      }
      _ => {}
    }
  }
  while !release.get() {
    yield_now().await;
  }
  // `last` covers the in-flight stream, so no stream is failed; only the send
  // gate bump can wake the queued request.
  let mut goaway = [0u8; 8];
  goaway[..4].copy_from_slice(&1u32.to_be_bytes());
  write_frame(&mut stream, FRAME_GOAWAY, 0, 0, &goaway).await;
}

/// Accept loop whose first connection advertises one stream and then GOAWAYs.
async fn accept_h2_goaway(
  listener: TcpListener<MockDriver>,
  saw_first: Rc<Cell<bool>>,
  release: Rc<Cell<bool>>,
  conn_cnt: Rc<Cell<usize>>,
) {
  loop {
    let Ok((stream, _peer)) = listener.accept().await else {
      return;
    };
    let idx = conn_cnt.get();
    conn_cnt.set(idx + 1);
    if idx == 0 {
      drop(spawn_local(serve_h2_goaway(
        stream,
        Rc::clone(&saw_first),
        Rc::clone(&release),
      )));
    } else {
      drop(spawn_local(serve_h2(stream)));
    }
  }
}

#[test]
fn goaway_replays_a_queued_idempotent_request_on_a_new_connection() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind h2");
    let addr = listener.local_addr().expect("h2 address");
    let saw_first = Rc::new(Cell::new(false));
    let release = Rc::new(Cell::new(false));
    let conn_cnt = Rc::new(Cell::new(0usize));
    drop(spawn_local(accept_h2_goaway(
      listener,
      Rc::clone(&saw_first),
      Rc::clone(&release),
      Rc::clone(&conn_cnt),
    )));
    let client = Rc::new(
      ClientBuilder::new(Rc::clone(&driver))
        .with_clock(Rc::clone(&driver))
        .with_alpn(AlpnPolicy::H2PriorKnowledge)
        .build()
        .expect("h2 client"),
    );
    let base = format!("http://127.0.0.1:{}/", addr.port());

    // The first request never completes; it only holds the single stream slot.
    let hold_client = Rc::clone(&client);
    let hold_url = format!("{base}hold");
    let hold = spawn_local(async move { hold_client.get(hold_url).send().await });
    while !saw_first.get() {
      yield_now().await;
    }

    // The idempotent GET finds the slot taken and blocks on the send gate.
    let replay_client = Rc::clone(&client);
    let replay_url = format!("{base}replay");
    let replay = spawn_local(async move {
      let body = replay_client
        .get(replay_url)
        .send()
        .await?
        .into_buf()
        .await?;
      Ok::<LocalBuf, ReqError>(body)
    });
    for _ in 0..256 {
      yield_now().await;
    }
    release.set(true);

    let body = replay.await.expect("replay task").expect("replay request");
    assert_eq!(body.as_slice(), b"h2:/replay");
    assert_eq!(
      conn_cnt.get(),
      2,
      "the request must replay on a new connection"
    );
    drop(hold);
  });
}

#[test]
fn goaway_does_not_replay_a_queued_non_idempotent_request() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind h2");
    let addr = listener.local_addr().expect("h2 address");
    let saw_first = Rc::new(Cell::new(false));
    let release = Rc::new(Cell::new(false));
    let conn_cnt = Rc::new(Cell::new(0usize));
    drop(spawn_local(accept_h2_goaway(
      listener,
      Rc::clone(&saw_first),
      Rc::clone(&release),
      Rc::clone(&conn_cnt),
    )));
    let client = Rc::new(
      ClientBuilder::new(Rc::clone(&driver))
        .with_clock(Rc::clone(&driver))
        .with_alpn(AlpnPolicy::H2PriorKnowledge)
        .build()
        .expect("h2 client"),
    );
    let base = format!("http://127.0.0.1:{}/", addr.port());

    let hold_client = Rc::clone(&client);
    let hold_url = format!("{base}hold");
    let hold = spawn_local(async move { hold_client.get(hold_url).send().await });
    while !saw_first.get() {
      yield_now().await;
    }

    let post_client = Rc::clone(&client);
    let post_url = format!("{base}post");
    let queued = spawn_local(async move { post_client.post(post_url).send().await });
    for _ in 0..256 {
      yield_now().await;
    }
    release.set(true);

    match queued.await.expect("post task") {
      Err(ReqError::H2 { code, .. }) => assert_eq!(code, 7, "REFUSED_STREAM"),
      Err(err) => panic!("unexpected error: {err:?}"),
      Ok(_) => panic!("a non-idempotent request must not replay"),
    }
    assert_eq!(
      conn_cnt.get(),
      1,
      "a non-idempotent request must not dial again"
    );
    drop(hold);
  });
}

#[test]
fn h2_prior_knowledge_multiplexes_concurrent_request() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind h2");
    let addr = listener.local_addr().expect("h2 address");
    drop(spawn_local(accept_h2(listener)));
    let client = Rc::new(
      ClientBuilder::new(Rc::clone(&driver))
        .with_clock(Rc::clone(&driver))
        .with_alpn(AlpnPolicy::H2PriorKnowledge)
        .build()
        .expect("h2 client"),
    );
    let base = format!("http://127.0.0.1:{}/", addr.port());
    let warm = client
      .get(format!("{base}warm"))
      .send()
      .await
      .expect("warm h2 request")
      .into_buf()
      .await
      .expect("warm body");
    assert_eq!(warm.as_slice(), b"h2:/warm");
    assert_eq!(client.h2_conn_cnt(), 1);

    let mut join_li = Vec::with_capacity(H2_STREAM_CNT);
    for idx in 0..H2_STREAM_CNT {
      let task_client = Rc::clone(&client);
      let url = format!("{base}s{idx}");
      join_li.push(spawn_local(async move {
        let body = task_client.get(url).send().await?.into_buf().await?;
        Ok::<LocalBuf, ReqError>(body)
      }));
    }
    for (idx, join) in join_li.into_iter().enumerate() {
      let body = join.await.expect("request task").expect("request");
      assert_eq!(body.as_slice(), format!("h2:/s{idx}").as_bytes());
    }
    assert_eq!(client.h2_conn_cnt(), 1);
    // The live connection keeps one read window leased while it waits for the
    // next frame header, so the pool holds at most that single block.
    assert!(client.buf_live_block_cnt() <= 1);
  });
}

#[test]
fn h2_forwards_te_trailers_and_drops_connection_fields() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind h2");
    let addr = listener.local_addr().expect("h2 address");
    drop(spawn_local(accept_h2(listener)));
    let client = build_h2_client(&driver);
    let base = format!("http://127.0.0.1:{}/", addr.port());

    // `te: trailers` is the one transfer coding HTTP/2 forwards.
    let body = client
      .get(format!("{base}te"))
      .header("te", "trailers")
      .header("connection", "close")
      .send()
      .await
      .expect("te request")
      .into_buf()
      .await
      .expect("te body");
    assert_eq!(body.as_slice(), b"te=trailers;connection=false");

    // The `trailers` token is case-insensitive.
    let body = client
      .get(format!("{base}te"))
      .header("te", "TRAILERS")
      .send()
      .await
      .expect("te TRAILERS request")
      .into_buf()
      .await
      .expect("te TRAILERS body");
    assert_eq!(body.as_slice(), b"te=TRAILERS;connection=false");

    // Any other `te` value is connection-specific and never reaches the wire.
    let body = client
      .get(format!("{base}te"))
      .header("te", "gzip")
      .send()
      .await
      .expect("te gzip request")
      .into_buf()
      .await
      .expect("te gzip body");
    assert_eq!(body.as_slice(), b"te=none;connection=false");
  });
}

#[test]
fn h2_rejects_invalid_regular_field_before_encoding() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind h2");
    let addr = listener.local_addr().expect("h2 address");
    drop(spawn_local(accept_h2(listener)));
    let client = build_h2_client(&driver);
    let base = format!("http://127.0.0.1:{}/", addr.port());

    // A non-token name and a control byte in the value are both rejected while
    // the head is filtered, before any byte reaches the HPACK encoder.
    for (name, val) in [("bad name", "v"), ("x-ok", "a\u{0}b")] {
      let err = client
        .get(format!("{base}bad"))
        .header(name, val)
        .send()
        .await
        .expect_err("the invalid field must be rejected");
      assert!(matches!(err, ReqError::InvalidHeader(_)), "{name}: {err:?}");
    }

    // The connection stays usable for a valid request.
    let body = client
      .get(format!("{base}ok"))
      .send()
      .await
      .expect("valid request")
      .into_buf()
      .await
      .expect("valid body");
    assert_eq!(body.as_slice(), b"h2:/ok");
  });
}

#[test]
fn h2_drops_caller_content_length_and_keeps_body() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind h2");
    let addr = listener.local_addr().expect("h2 address");
    let frag = Rc::new(Cell::new(false));
    drop(spawn_local(accept_h2_route(listener, Rc::clone(&frag))));
    let client = build_h2_client(&driver);
    let base = format!("http://127.0.0.1:{}/", addr.port());

    // A caller `content-length` is stale framing; the actual body is five bytes.
    let body = client
      .post(format!("{base}cl"))
      .header("content-length", "1")
      .header("transfer-encoding", "chunked")
      .body_buf(b"hello".as_slice())
      .send()
      .await
      .expect("content-length request")
      .into_buf()
      .await
      .expect("content-length body");
    assert_eq!(body.as_slice(), b"cl=false;len=5");
  });
}

#[test]
fn h2_prior_knowledge_uploads_a_file_and_follows_redirect() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind h2");
    let addr = listener.local_addr().expect("h2 address");
    let frag = Rc::new(Cell::new(false));
    drop(spawn_local(accept_h2_route(listener, Rc::clone(&frag))));
    let client = build_h2_client(&driver);
    let base = format!("http://127.0.0.1:{}/", addr.port());

    // A file body is streamed in chunks and echoed back by the peer.
    create_dir_all(&*driver, "/w")
      .await
      .expect("create mock root");
    let path = "/w/h2-upload.bin";
    let payload: Vec<u8> = (0..H2_UPLOAD_LEN).map(|idx| (idx % 251) as u8).collect();
    let file = OpenOpt::new(Rc::clone(&driver))
      .read(true)
      .write(true)
      .create(true)
      .truncate(true)
      .open(path)
      .await
      .expect("open upload file");
    let (res, _) = file
      .write_all_at(LocalBuf::copy_from_slice(&payload), 0)
      .await;
    res.expect("write upload file");
    let file = File::open(Rc::clone(&driver), path)
      .await
      .expect("reopen upload file");
    let resp = client
      .post(format!("{base}echo"))
      .body_file(file, 0, H2_UPLOAD_LEN as u64)
      .send()
      .await
      .expect("h2 file upload");
    assert_eq!(resp.status(), StatusCode::from_u16(200));
    let body = resp.into_buf().await.expect("h2 echo");
    assert_eq!(body.as_slice(), payload.as_slice());

    // A path redirect is followed on the same multiplexed connection.
    let resp = client
      .get(format!("{base}redir"))
      .send()
      .await
      .expect("h2 redirect");
    assert_eq!(resp.status(), StatusCode::from_u16(200));
    let _ = resp.into_buf().await.expect("redirect body");

    // A fragment-only `Location` keeps the current path and query.
    let resp = client
      .get(format!("{base}frag?x=1"))
      .send()
      .await
      .expect("fragment redirect");
    assert_eq!(resp.status(), StatusCode::from_u16(200));
    let body = resp.into_buf().await.expect("fragment body");
    assert_eq!(body.as_slice(), b"GET /frag?x=1");

    // A chain longer than the configured limit reports the dedicated error.
    let strict = ClientBuilder::new(Rc::clone(&driver))
      .with_clock(Rc::clone(&driver))
      .with_alpn(AlpnPolicy::H2PriorKnowledge)
      .with_max_redirect(2)
      .build()
      .expect("strict h2 client");
    let err = strict
      .get(format!("{base}loop"))
      .send()
      .await
      .expect_err("redirect loop must stop");
    assert!(matches!(err, ReqError::TooManyRedirect), "{err:?}");
    assert!(client.buf_live_block_cnt() <= 1);
  });
}
