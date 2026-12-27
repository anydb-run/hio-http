use core::pin::pin;
use std::{cell::RefCell, rc::Rc, time::Duration};

use hio_buf::LocalBufMut;
use hio_exec::timeout;
use hio_h2::hpack::{HpackEncoder, MAX_DYNAMIC_TABLE_SIZE};
use hio_req::{H2Conn, ReqError};

use super::common::{
  End, FLAG_ACK, FLAG_END_HEADER, FLAG_END_STREAM, FRAME_DATA, FRAME_GOAWAY, FRAME_HEADER,
  FRAME_PING, FRAME_PRIORITY, FRAME_PUSH_PROMISE, FRAME_RST_STREAM, FRAME_SETTING,
  FRAME_WINDOW_UPDATE, Pipe, REQ_HEAD, SETTING_ENABLE_PUSH, SETTING_MAX_HEAD, handshake,
  read_be_u32, read_kind, read_peer_frame, response_block, run, send_peer_frame, setting_pair,
  write_raw,
};

#[test]
fn ping_setting_and_goaway() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    let setting_li = handshake(&mut peer).await;
    assert!(setting_li.contains(&(1, MAX_DYNAMIC_TABLE_SIZE as u32)));
    assert!(setting_li.contains(&(2, 0)));

    let ping = [1u8, 2, 3, 4, 5, 6, 7, 8];
    send_peer_frame(&mut peer, FRAME_PING, 0, 0, &ping).await;
    let ack = read_peer_frame(&mut peer).await;
    assert_eq!(ack.kind, FRAME_PING);
    assert_eq!(ack.flag & FLAG_ACK, FLAG_ACK);
    assert_eq!(ack.payload, ping);

    let mut stream = conn.start_request(&REQ_HEAD, true).await.expect("start");
    let id = stream.id();
    let head_frame = read_peer_frame(&mut peer).await;
    assert_eq!(head_frame.kind, FRAME_HEADER);
    assert_eq!(head_frame.id, id);

    let mut goaway = [0u8; 8];
    goaway[..4].copy_from_slice(&id.to_be_bytes());
    send_peer_frame(&mut peer, FRAME_GOAWAY, 0, 0, &goaway).await;

    let mut encoder = HpackEncoder::new();
    let block = response_block(&mut encoder, "200");
    send_peer_frame(&mut peer, FRAME_HEADER, FLAG_END_HEADER, id, &block).await;
    send_peer_frame(&mut peer, FRAME_DATA, FLAG_END_STREAM, id, b"done").await;

    let head = stream.recv_head().await.expect("head");
    assert_eq!(head.status(), 200);
    assert_eq!(head.header_str("content-type"), Some("text/plain"));
    let chunk = stream.next_chunk().await.expect("chunk").expect("data");
    assert_eq!(chunk.as_slice(), b"done");
    assert!(stream.next_chunk().await.expect("end").is_none());

    assert!(conn.goaway_received());
    assert!(!conn.is_usable());
    assert!(conn.start_request(&REQ_HEAD, true).await.is_err());
    drop(stream);
    assert_eq!(conn.active_cnt(), 0);
    conn.close();
  });
}

#[test]
fn oversized_frame_sends_goaway() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    // A frame header above the advertised maximum is rejected before its
    // payload is read, and the client still owes the peer a `GOAWAY`.
    let mut head = LocalBufMut::with_cap(9);
    head.put_u8(0x00);
    head.put_u8(0x40);
    head.put_u8(0x01);
    head.put_u8(FRAME_DATA);
    head.put_u8(0);
    head.put_slice(&1u32.to_be_bytes());
    write_raw(&mut peer, head.freeze()).await;
    let goaway = read_kind(&mut peer, FRAME_GOAWAY).await;
    assert_eq!(read_be_u32(&goaway.payload[4..8]), 6);
    assert!(!conn.is_usable());
    conn.close();
  });
}

#[test]
fn frames_on_idle_streams_fail_the_connection() {
  run(async {
    // Every offending frame ends its own connection with
    // `GOAWAY(PROTOCOL_ERROR)`, so each case builds a fresh one.
    for (kind, id, payload) in [
      (FRAME_DATA, 2u32, &b"x"[..]),
      (FRAME_DATA, 99u32, &b"x"[..]),
      (FRAME_HEADER, 2u32, &b""[..]),
      (FRAME_HEADER, 99u32, &b""[..]),
      (FRAME_WINDOW_UPDATE, 2u32, &1u32.to_be_bytes()[..]),
      (FRAME_RST_STREAM, 2u32, &8u32.to_be_bytes()[..]),
    ] {
      let pipe = Rc::new(RefCell::new(Pipe::new()));
      let client = End::new(&pipe, 0);
      let mut peer = End::new(&pipe, 1);
      let conn = H2Conn::new(client).expect("connection");
      handshake(&mut peer).await;
      send_peer_frame(&mut peer, kind, 0, id, payload).await;
      let goaway = read_kind(&mut peer, FRAME_GOAWAY).await;
      assert_eq!(
        read_be_u32(&goaway.payload[4..8]),
        1,
        "kind {kind} toward idle stream {id}"
      );
      assert!(!conn.is_usable());
      conn.close();
    }
  });
}

#[test]
fn priority_frame_size_error_on_an_unknown_stream_is_ignored() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    // A wrong `PRIORITY` payload length on a stream this client does not track
    // must neither emit a `RST_STREAM` toward an idle stream nor fail the
    // connection.
    send_peer_frame(&mut peer, FRAME_PRIORITY, 0, 7, &[0u8; 4]).await;
    let quiet = timeout(Duration::from_millis(100), pin!(read_peer_frame(&mut peer))).await;
    assert!(
      quiet.is_err(),
      "no frame may be emitted for an unknown-stream PRIORITY"
    );
    assert!(conn.is_usable());
    conn.close();
  });
}

#[test]
fn peer_enable_push_zero_is_accepted() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    // RFC 9113 section 6.5.2: a server may announce push as disabled with a
    // value of zero.
    send_peer_frame(
      &mut peer,
      FRAME_SETTING,
      0,
      0,
      &setting_pair(SETTING_ENABLE_PUSH, 0),
    )
    .await;
    let ack = read_kind(&mut peer, FRAME_SETTING).await;
    assert_eq!(ack.flag & FLAG_ACK, FLAG_ACK);
    assert!(conn.is_usable());
    conn.close();
  });
}

#[test]
fn peer_enable_push_setting_fails_the_connection() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    // RFC 9113 section 6.5.2: a server must not announce push as enabled.
    send_peer_frame(
      &mut peer,
      FRAME_SETTING,
      0,
      0,
      &setting_pair(SETTING_ENABLE_PUSH, 1),
    )
    .await;
    let goaway = read_kind(&mut peer, FRAME_GOAWAY).await;
    assert_eq!(read_be_u32(&goaway.payload[4..8]), 1);
    assert!(!conn.is_usable());
    conn.close();
  });
}

#[test]
fn push_promise_fails_the_connection() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    let stream = conn.start_request(&REQ_HEAD, true).await.expect("start");
    let id = stream.id();
    let frame = read_peer_frame(&mut peer).await;
    assert_eq!(frame.kind, FRAME_HEADER);
    send_peer_frame(&mut peer, FRAME_PUSH_PROMISE, 0, id, &id.to_be_bytes()).await;
    let goaway = read_kind(&mut peer, FRAME_GOAWAY).await;
    assert_eq!(read_be_u32(&goaway.payload[4..8]), 1);
    assert!(!conn.is_usable());
    drop(stream);
    conn.close();
  });
}

#[test]
fn peer_header_list_limit_rejects_the_request_head() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    // The standard head accounts 177 bytes (name + value + 32 per field), so a
    // limit of 100 must reject it before any frame is encoded.
    send_peer_frame(
      &mut peer,
      FRAME_SETTING,
      0,
      0,
      &setting_pair(SETTING_MAX_HEAD, 100),
    )
    .await;
    let ack = read_peer_frame(&mut peer).await;
    assert_eq!(ack.kind, FRAME_SETTING);
    assert_eq!(ack.flag & FLAG_ACK, FLAG_ACK);

    let Err(err) = conn.start_request(&REQ_HEAD, true).await else {
      panic!("the header list limit must reject the head");
    };
    match err {
      ReqError::H2 { code, .. } => assert_eq!(code, 8),
      other => panic!("expected the header list limit error, got {other:?}"),
    }
    assert!(conn.is_usable());
    let quiet = timeout(Duration::from_millis(100), pin!(read_peer_frame(&mut peer))).await;
    assert!(quiet.is_err(), "a rejected head must not reach the wire");
    conn.close();
  });
}
