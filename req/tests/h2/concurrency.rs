use core::pin::pin;
use std::{cell::RefCell, rc::Rc, time::Duration};

use hio_exec::timeout;
use hio_req::{H2Conn, ReqError};

use super::common::{
  End, FLAG_ACK, FRAME_GOAWAY, FRAME_HEADER, FRAME_SETTING, Pipe, REQ_HEAD, SETTING_MAX_STREAM,
  handshake, read_peer_frame, run, send_peer_frame, setting_pair,
};

#[test]
fn half_closed_streams_hold_a_concurrency_slot() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    // The peer allows a single concurrent stream.
    send_peer_frame(
      &mut peer,
      FRAME_SETTING,
      0,
      0,
      &setting_pair(SETTING_MAX_STREAM, 1),
    )
    .await;
    let ack = read_peer_frame(&mut peer).await;
    assert_eq!(ack.kind, FRAME_SETTING);
    assert_eq!(ack.flag & FLAG_ACK, FLAG_ACK);

    // RFC 9113 section 5.1.2 counts open and half-closed streams alike, so a
    // head-only request that already sent `END_STREAM` still holds the slot
    // while its response side stays open.
    let first = conn
      .start_request(&REQ_HEAD, true)
      .await
      .expect("first request");
    assert_eq!(conn.active_cnt(), 1);

    // A second request waits for a slot instead of failing.
    let mut second = pin!(conn.start_request(&REQ_HEAD, true));
    assert!(
      timeout(Duration::from_millis(50), second.as_mut())
        .await
        .is_err(),
      "a half-closed stream must keep its concurrency slot"
    );
    assert_eq!(conn.active_cnt(), 1);

    // Retiring the stream from the map frees the slot and wakes the waiter.
    drop(first);
    assert_eq!(conn.active_cnt(), 0);
    let second = second.await.expect("freed slot reopens");
    assert_eq!(conn.active_cnt(), 1);
    drop(second);
    conn.close();
  });
}

#[test]
fn concurrency_limit_queues_until_a_slot_frees() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    send_peer_frame(
      &mut peer,
      FRAME_SETTING,
      0,
      0,
      &setting_pair(SETTING_MAX_STREAM, 1),
    )
    .await;
    let ack = read_peer_frame(&mut peer).await;
    assert_eq!(ack.kind, FRAME_SETTING);
    assert_eq!(ack.flag & FLAG_ACK, FLAG_ACK);

    let first = conn.start_request(&REQ_HEAD, true).await.expect("first");
    let first_id = first.id();
    let head = read_peer_frame(&mut peer).await;
    assert_eq!(head.kind, FRAME_HEADER);
    assert_eq!(head.id, first_id);

    // The second request waits silently and sends no HEADERS.
    let mut second = pin!(conn.start_request(&REQ_HEAD, true));
    assert!(
      timeout(Duration::from_millis(50), second.as_mut())
        .await
        .is_err(),
      "the concurrency limit must queue the second request"
    );
    assert_eq!(conn.active_cnt(), 1);

    drop(first);
    let second = second.await.expect("second");
    assert_eq!(conn.active_cnt(), 1);
    // Dropping the first stream also resets it toward the peer, so skip to the
    // queued HEADERS frame.
    let head = loop {
      let frame = read_peer_frame(&mut peer).await;
      if frame.kind == FRAME_HEADER {
        break frame;
      }
    };
    assert_eq!(head.id, first_id + 2);
    drop(second);
    conn.close();
  });
}

#[test]
fn goaway_wakes_a_queued_request() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    send_peer_frame(
      &mut peer,
      FRAME_SETTING,
      0,
      0,
      &setting_pair(SETTING_MAX_STREAM, 1),
    )
    .await;
    let ack = read_peer_frame(&mut peer).await;
    assert_eq!(ack.kind, FRAME_SETTING);
    assert_eq!(ack.flag & FLAG_ACK, FLAG_ACK);

    let first = conn.start_request(&REQ_HEAD, true).await.expect("first");
    let first_id = first.id();
    let head = read_peer_frame(&mut peer).await;
    assert_eq!(head.kind, FRAME_HEADER);
    assert_eq!(head.id, first_id);

    let mut second = pin!(conn.start_request(&REQ_HEAD, true));
    assert!(
      timeout(Duration::from_millis(50), second.as_mut())
        .await
        .is_err(),
      "the concurrency limit must queue the second request"
    );

    // `last` covers the in-flight stream, so no stream is failed; only the send
    // gate bump can wake the waiting request.
    let mut goaway = [0u8; 8];
    goaway[..4].copy_from_slice(&first_id.to_be_bytes());
    send_peer_frame(&mut peer, FRAME_GOAWAY, 0, 0, &goaway).await;

    match second.await {
      Err(ReqError::H2 { code, .. }) => assert_eq!(code, 7, "REFUSED_STREAM"),
      Err(err) => panic!("unexpected error: {err:?}"),
      Ok(_) => panic!("a GOAWAY must refuse the queued request"),
    }
    assert!(conn.goaway_received());
    drop(first);
    conn.close();
  });
}

#[test]
fn a_zero_stream_limit_fails_immediately() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    send_peer_frame(
      &mut peer,
      FRAME_SETTING,
      0,
      0,
      &setting_pair(SETTING_MAX_STREAM, 0),
    )
    .await;
    let ack = read_peer_frame(&mut peer).await;
    assert_eq!(ack.kind, FRAME_SETTING);

    match conn.start_request(&REQ_HEAD, true).await {
      Err(ReqError::H2 { code, .. }) => assert_eq!(code, 7, "REFUSED_STREAM"),
      Err(err) => panic!("unexpected error: {err:?}"),
      Ok(_) => panic!("a zero stream limit must refuse the request"),
    }
    conn.close();
  });
}

#[test]
fn raising_the_stream_limit_wakes_a_queued_request() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    send_peer_frame(
      &mut peer,
      FRAME_SETTING,
      0,
      0,
      &setting_pair(SETTING_MAX_STREAM, 1),
    )
    .await;
    assert_eq!(read_peer_frame(&mut peer).await.kind, FRAME_SETTING);

    let first = conn.start_request(&REQ_HEAD, true).await.expect("first");
    let first_id = first.id();
    assert_eq!(read_peer_frame(&mut peer).await.id, first_id);

    let mut second = pin!(conn.start_request(&REQ_HEAD, true));
    assert!(
      timeout(Duration::from_millis(50), second.as_mut())
        .await
        .is_err(),
      "the second request must wait for a slot"
    );

    send_peer_frame(
      &mut peer,
      FRAME_SETTING,
      0,
      0,
      &setting_pair(SETTING_MAX_STREAM, 2),
    )
    .await;
    let second = second.await.expect("second");
    let head = loop {
      let frame = read_peer_frame(&mut peer).await;
      if frame.kind == FRAME_HEADER {
        break frame;
      }
    };
    assert_eq!(head.id, second.id());
    drop(first);
    drop(second);
    conn.close();
  });
}
