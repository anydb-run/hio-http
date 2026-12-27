use core::{
  future::poll_fn,
  pin::pin,
  task::{Context, Poll, Waker},
};
use std::{cell::RefCell, rc::Rc, time::Duration};

use hio_buf::{LocalBuf, LocalBufMut};
use hio_exec::{Executor, timeout};
use hio_h2::hpack::HpackEncoder;
use hio_mock::MockDriver;
use hio_req::{H2Conn, ReqError};
use hio_trait::DriverCfg;

use super::common::{
  End, FLAG_END_HEADER, FLAG_END_STREAM, FRAME_DATA, FRAME_HEADER, FRAME_RST_STREAM,
  FRAME_WINDOW_UPDATE, Pipe, REQ_HEAD, handshake, pump, read_kind, read_peer_frame, response_block,
  run, send_peer_frame,
};

#[test]
fn drop_cancels_half_open_stream_without_leaking() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    // Three streams cancelled while they wait for a response head.
    let mut wait_li = Vec::new();
    for _ in 0..3 {
      wait_li.push(conn.start_request(&REQ_HEAD, true).await.expect("start"));
    }
    for _ in 0..3 {
      let frame = read_peer_frame(&mut peer).await;
      assert_eq!(frame.kind, FRAME_HEADER);
    }
    drop(wait_li);
    for _ in 0..3 {
      let frame = read_peer_frame(&mut peer).await;
      assert_eq!(frame.kind, FRAME_RST_STREAM);
      assert_eq!(frame.payload, 8u32.to_be_bytes());
    }
    assert_eq!(conn.active_cnt(), 0);

    // One stream cancelled while a pooled DATA chunk still waits in its queue.
    let mut stream = conn.start_request(&REQ_HEAD, true).await.expect("start");
    let id = stream.id();
    let frame = read_peer_frame(&mut peer).await;
    assert_eq!(frame.id, id);
    let mut encoder = HpackEncoder::new();
    let block = response_block(&mut encoder, "200");
    send_peer_frame(&mut peer, FRAME_HEADER, FLAG_END_HEADER, id, &block).await;
    let _head = stream.recv_head().await.expect("head");
    send_peer_frame(&mut peer, FRAME_DATA, 0, id, b"partial").await;
    for _ in 0..8 {
      pump().await;
    }
    drop(stream);
    let frame = read_peer_frame(&mut peer).await;
    assert_eq!(frame.kind, FRAME_RST_STREAM);
    assert_eq!(frame.payload, 8u32.to_be_bytes());
    assert_eq!(conn.active_cnt(), 0);

    // One stream cancelled while its sender waits on an exhausted window.
    let mut stream = conn.start_request(&REQ_HEAD, false).await.expect("start");
    let frame = read_kind(&mut peer, FRAME_HEADER).await;
    assert_eq!(frame.id, stream.id());
    let big = LocalBuf::copy_from_slice(&[0x5Au8; 70_000]);
    {
      let mut send = pin!(stream.send_data(big, true));
      let mut cx = Context::from_waker(Waker::noop());
      assert!(send.as_mut().poll(&mut cx).is_pending());
    }
    drop(stream);
    loop {
      let frame = read_peer_frame(&mut peer).await;
      if frame.kind == FRAME_RST_STREAM {
        assert_eq!(frame.payload, 8u32.to_be_bytes());
        break;
      }
    }
    assert_eq!(conn.active_cnt(), 0);

    conn.close();
    for _ in 0..8 {
      pump().await;
    }
  });
}

#[test]
fn rst_wakes_a_blocked_sender() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    let mut stream = conn.start_request(&REQ_HEAD, false).await.expect("start");
    let id = stream.id();
    let frame = read_peer_frame(&mut peer).await;
    assert_eq!(frame.kind, FRAME_HEADER);

    let big = LocalBuf::copy_from_slice(&[0x33u8; 70_000]);
    {
      let mut send = pin!(stream.send_data(big, true));
      let mut cx = Context::from_waker(Waker::noop());
      assert!(send.as_mut().poll(&mut cx).is_pending());

      send_peer_frame(&mut peer, FRAME_RST_STREAM, 0, id, &8u32.to_be_bytes()).await;
      for _ in 0..8 {
        pump().await;
      }
      match send.as_mut().poll(&mut cx) {
        Poll::Ready(Err(ReqError::H2 { code, .. })) => assert_eq!(code, 8),
        _ => panic!("blocked sender was not woken by RST_STREAM"),
      }
    }
    drop(stream);
    assert_eq!(conn.active_cnt(), 0);
    conn.close();
  });
}

#[test]
fn cancelled_send_resumes_without_duplicating_the_prefix() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    let mut stream = conn.start_request(&REQ_HEAD, false).await.expect("start");
    let id = stream.id();
    let frame = read_peer_frame(&mut peer).await;
    assert_eq!(frame.kind, FRAME_HEADER);

    let raw = vec![0x5Au8; 70_000];
    let data = LocalBuf::copy_from_slice(&raw);
    {
      // The first poll spends the whole window and then parks.
      let mut send = pin!(stream.send_data(data.clone(), true));
      let mut cx = Context::from_waker(Waker::noop());
      assert!(send.as_mut().poll(&mut cx).is_pending());
    }
    let mut body = Vec::new();
    for _ in 0..4 {
      let frame = read_peer_frame(&mut peer).await;
      assert_eq!(frame.kind, FRAME_DATA);
      body.extend_from_slice(&frame.payload);
    }
    assert_eq!(
      body.len(),
      65_535,
      "the first poll must spend the whole window"
    );

    // The queued prefix stays in the slot, so repeating the identical body
    // continues at the offset the cancelled future reached.
    send_peer_frame(
      &mut peer,
      FRAME_WINDOW_UPDATE,
      0,
      0,
      &16_384u32.to_be_bytes(),
    )
    .await;
    send_peer_frame(
      &mut peer,
      FRAME_WINDOW_UPDATE,
      0,
      id,
      &16_384u32.to_be_bytes(),
    )
    .await;
    // Let the reader task fold both window updates into the shared state.
    for _ in 0..8 {
      pump().await;
    }
    {
      let mut send = pin!(stream.send_data(data, true));
      let mut cx = Context::from_waker(Waker::noop());
      assert!(send.as_mut().poll(&mut cx).is_ready());
    }
    loop {
      let frame = read_peer_frame(&mut peer).await;
      if frame.kind != FRAME_DATA {
        continue;
      }
      body.extend_from_slice(&frame.payload);
      if frame.flag & FLAG_END_STREAM != 0 {
        break;
      }
    }
    assert_eq!(
      body.len(),
      raw.len(),
      "the resumed send duplicated or dropped bytes"
    );
    assert_eq!(body, raw, "the resumed send duplicated or dropped bytes");
    drop(stream);
    conn.close();
  });
}

#[test]
fn cancelled_send_rejects_a_body_that_does_not_repeat_the_prefix() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    let mut stream = conn.start_request(&REQ_HEAD, false).await.expect("start");
    let id = stream.id();
    let frame = read_peer_frame(&mut peer).await;
    assert_eq!(frame.kind, FRAME_HEADER);

    let raw = vec![0x5Au8; 70_000];
    let data = LocalBuf::copy_from_slice(&raw);
    {
      // The first poll spends the whole window and then parks.
      let mut send = pin!(stream.send_data(data.clone(), true));
      let mut cx = Context::from_waker(Waker::noop());
      assert!(send.as_mut().poll(&mut cx).is_pending());
    }
    for _ in 0..4 {
      let frame = read_peer_frame(&mut peer).await;
      assert_eq!(frame.kind, FRAME_DATA);
    }
    send_peer_frame(
      &mut peer,
      FRAME_WINDOW_UPDATE,
      0,
      0,
      &16_384u32.to_be_bytes(),
    )
    .await;
    send_peer_frame(
      &mut peer,
      FRAME_WINDOW_UPDATE,
      0,
      id,
      &16_384u32.to_be_bytes(),
    )
    .await;
    for _ in 0..8 {
      pump().await;
    }

    // A body of the same length but different bytes would splice two payloads,
    // so the queued prefix must be repeated byte for byte.
    let mut other = raw.clone();
    other[0] = 0x5B;
    let mut cx = Context::from_waker(Waker::noop());
    {
      let mut send = pin!(stream.send_data(LocalBuf::copy_from_slice(&other), true));
      match send.as_mut().poll(&mut cx) {
        Poll::Ready(Err(ReqError::H2 { code, .. })) => assert_eq!(code, 1),
        _ => panic!("a mismatched body must not resume"),
      }
    }
    // A shorter body carries no full prefix either.
    {
      let mut send = pin!(stream.send_data(LocalBuf::copy_from_slice(&raw[..100]), true));
      match send.as_mut().poll(&mut cx) {
        Poll::Ready(Err(ReqError::H2 { code, .. })) => assert_eq!(code, 1),
        _ => panic!("a shorter body must not resume"),
      }
    }

    // The identical body still resumes and completes the exchange.
    {
      let mut send = pin!(stream.send_data(data, true));
      assert!(send.as_mut().poll(&mut cx).is_ready());
    }
    drop(stream);
    conn.close();
  });
}

#[test]
fn late_head_after_cancel_keeps_the_connection() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    let stale = conn.start_request(&REQ_HEAD, true).await.expect("start");
    let stale_id = stale.id();
    let frame = read_peer_frame(&mut peer).await;
    assert_eq!(frame.kind, FRAME_HEADER);
    drop(stale);
    let reset = read_peer_frame(&mut peer).await;
    assert_eq!(reset.kind, FRAME_RST_STREAM);

    // The stale head must still be decoded so the dynamic table stays in sync.
    let mut encoder = HpackEncoder::new();
    let stale_block = response_block(&mut encoder, "200");
    send_peer_frame(
      &mut peer,
      FRAME_HEADER,
      FLAG_END_HEADER | FLAG_END_STREAM,
      stale_id,
      &stale_block,
    )
    .await;
    for _ in 0..8 {
      pump().await;
    }
    assert!(conn.is_usable());

    // The live response references the dynamic entry inserted by the stale one.
    let mut stream = conn.start_request(&REQ_HEAD, true).await.expect("start");
    let id = stream.id();
    let _request = read_kind(&mut peer, FRAME_HEADER).await;
    let block = response_block(&mut encoder, "200");
    send_peer_frame(&mut peer, FRAME_HEADER, FLAG_END_HEADER, id, &block).await;
    send_peer_frame(&mut peer, FRAME_DATA, FLAG_END_STREAM, id, b"live").await;
    let head = stream.recv_head().await.expect("head");
    assert_eq!(head.status(), 200);
    assert_eq!(head.header_str("content-type"), Some("text/plain"));
    let chunk = stream.next_chunk().await.expect("chunk").expect("data");
    assert_eq!(chunk.as_slice(), b"live");
    assert!(stream.next_chunk().await.expect("end").is_none());
    assert_eq!(conn.active_cnt(), 0);

    // A connection-specific response field is a stream error, not a
    // connection error.
    let mut stream = conn.start_request(&REQ_HEAD, true).await.expect("start");
    let bad_id = stream.id();
    let _request = read_kind(&mut peer, FRAME_HEADER).await;
    let mut block = LocalBufMut::new();
    encoder.encode_header(&mut block, ":status", "200");
    encoder.encode_header(&mut block, "connection", "keep-alive");
    let block = block.freeze();
    send_peer_frame(
      &mut peer,
      FRAME_HEADER,
      FLAG_END_HEADER | FLAG_END_STREAM,
      bad_id,
      &block,
    )
    .await;
    assert!(matches!(
      stream.recv_head().await,
      Err(ReqError::H2 { code: 1, .. })
    ));
    assert!(conn.is_usable());
    assert_eq!(conn.active_cnt(), 0);
    drop(stream);
    conn.close();
  });
}
#[test]
fn sibling_send_keeps_its_wakeup_when_the_other_stream_is_cancelled() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    let mut stream_a = conn.start_request(&REQ_HEAD, false).await.expect("start a");
    let mut stream_b = conn.start_request(&REQ_HEAD, false).await.expect("start b");
    let id_a = stream_a.id();
    let id_b = stream_b.id();
    let mut head_cnt = 0usize;
    while head_cnt < 2 {
      let frame = read_peer_frame(&mut peer).await;
      if frame.kind == FRAME_HEADER {
        assert!(frame.id == id_a || frame.id == id_b);
        head_cnt += 1;
      }
    }

    // A drains the connection window, so B finds no credit and parks. Both
    // waits belong to the one task that drives them and therefore share one
    // waker.
    let big_a = LocalBuf::copy_from_slice(&[0x11u8; 70_000]);
    let big_b = LocalBuf::copy_from_slice(&[0x22u8; 60_000]);
    let mut send_a = Some(Box::pin(stream_a.send_data(big_a, true)));
    let mut send_b = Box::pin(stream_b.send_data(big_b, true));
    let peer_tx = peer.clone();
    let mut stage = 0u8;
    // Once the first round parked both waits, the peer reopens the connection
    // window while B is still parked. Only the wakeup B registered can bring
    // the parent future back, so a wakeup stolen by A's cancellation leaves B
    // asleep until the deadline fires.
    let start = driver.now_ns();
    let out = timeout(
      Duration::from_millis(500),
      poll_fn(|cx| {
        if stage == 0 {
          stage = 1;
          assert!(
            send_a
              .as_mut()
              .expect("live a")
              .as_mut()
              .poll(cx)
              .is_pending()
          );
          assert!(send_b.as_mut().poll(cx).is_pending());
          // Cancelling A must unlink only A: B keeps the wakeup it registered.
          drop(send_a.take());
          let mut peer_tx = peer_tx.clone();
          drop(hio_exec::spawn_local(async move {
            send_peer_frame(
              &mut peer_tx,
              FRAME_WINDOW_UPDATE,
              0,
              0,
              &65_535u32.to_be_bytes(),
            )
            .await;
          }));
          return Poll::Pending;
        }
        send_b.as_mut().poll(cx)
      }),
    )
    .await;
    let out = out.expect("B must be woken by its own WINDOW_UPDATE");
    out.expect("send b");
    let spent = driver.now_ns() - start;
    assert!(
      spent < Duration::from_millis(100).as_nanos() as u64,
      "B only resumed when the deadline fired, after {spent} ns"
    );

    let mut data_cnt = 0usize;
    while data_cnt < 4 {
      let frame = read_peer_frame(&mut peer).await;
      if frame.kind == FRAME_DATA && frame.id == id_a {
        data_cnt += 1;
      }
    }
    let mut body = Vec::new();
    loop {
      let frame = read_peer_frame(&mut peer).await;
      if frame.kind != FRAME_DATA || frame.id != id_b {
        continue;
      }
      body.extend_from_slice(&frame.payload);
      if frame.flag & FLAG_END_STREAM != 0 {
        break;
      }
    }
    assert_eq!(body.len(), 60_000);

    drop(send_a);
    drop(send_b);
    drop(stream_a);
    drop(stream_b);
    conn.close();
  });
}
