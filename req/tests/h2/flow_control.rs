use core::pin::pin;
use std::{cell::RefCell, rc::Rc, time::Duration};

use hio_buf::LocalBuf;
use hio_exec::timeout;
use hio_h2::hpack::HpackEncoder;
use hio_req::H2Conn;

use super::common::{
  End, FLAG_END_HEADER, FLAG_END_STREAM, FLAG_PADDED, FRAME_DATA, FRAME_HEADER, FRAME_PING,
  FRAME_RST_STREAM, FRAME_WINDOW_UPDATE, Pipe, REQ_HEAD, handshake, pump, read_be_u32,
  read_peer_frame, response_block, run, send_peer_frame,
};

#[test]
fn send_blocks_until_window_update() {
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
    assert_eq!(frame.id, id);

    let raw = vec![0xABu8; 70_000];
    let data = LocalBuf::copy_from_slice(&raw);
    let send = hio_exec::spawn_local(async move { stream.send_data(data, true).await });

    let mut body = Vec::new();
    for _ in 0..4 {
      let frame = read_peer_frame(&mut peer).await;
      assert_eq!(frame.kind, FRAME_DATA);
      body.extend_from_slice(&frame.payload);
    }
    assert_eq!(body.len(), 65_535);
    for _ in 0..8 {
      pump().await;
    }
    assert!(!send.is_finished(), "send must wait for a window update");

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
    send.await.expect("send task").expect("send result");
    assert_eq!(body, raw);
    assert!(conn.is_usable());
    conn.close();
  });
}

#[test]
fn peer_reset_returns_connection_window() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    let stream = conn.start_request(&REQ_HEAD, false).await.expect("start");
    let id = stream.id();
    let frame = read_peer_frame(&mut peer).await;
    assert_eq!(frame.kind, FRAME_HEADER);

    // The response head must land first so the stream accepts the DATA and the
    // peer `RST_STREAM` below owns the credit the half-window batch withheld.
    let mut encoder = HpackEncoder::new();
    let block = response_block(&mut encoder, "200");
    send_peer_frame(&mut peer, FRAME_HEADER, FLAG_END_HEADER, id, &block).await;
    for _ in 0..2 {
      pump().await;
    }

    let total = 40_000usize;
    send_peer_frame(&mut peer, FRAME_DATA, 0, id, &[0x44u8; 16_384]).await;
    send_peer_frame(&mut peer, FRAME_DATA, 0, id, &[0x44u8; 16_384]).await;
    send_peer_frame(&mut peer, FRAME_DATA, 0, id, &[0x44u8; 7_232]).await;
    for _ in 0..8 {
      pump().await;
    }
    send_peer_frame(&mut peer, FRAME_RST_STREAM, 0, id, &8u32.to_be_bytes()).await;

    // The connection window is self-managing: received bytes are acknowledged
    // in batches as they arrive, and the RST_STREAM flushes the remainder, so
    // the peer observes the whole 40 KB across the `WINDOW_UPDATE` frames.
    let mut restored = 0u32;
    for _ in 0..8 {
      let frame = read_peer_frame(&mut peer).await;
      if frame.kind == FRAME_WINDOW_UPDATE && frame.id == 0 {
        restored += read_be_u32(&frame.payload);
        if restored >= total as u32 {
          break;
        }
      }
    }
    assert_eq!(
      restored, total as u32,
      "connection window was not restored after RST_STREAM"
    );
    assert_eq!(conn.active_cnt(), 0);
    drop(stream);
    conn.close();
  });
}

#[test]
fn padded_data_counts_full_payload_in_flow_control() {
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
    let mut encoder = HpackEncoder::new();
    let block = response_block(&mut encoder, "200");
    send_peer_frame(&mut peer, FRAME_HEADER, FLAG_END_HEADER, id, &block).await;

    // One padded `DATA` frame: a pad length byte, five visible bytes and three
    // bytes of padding. RFC 9113 section 6.1 counts the whole nine-byte payload
    // against the connection window, not just the visible five.
    let mut payload = Vec::new();
    payload.push(3u8);
    payload.extend_from_slice(b"hello");
    payload.extend_from_slice(&[0u8; 3]);
    send_peer_frame(&mut peer, FRAME_DATA, FLAG_PADDED, id, &payload).await;

    // Only the depadded bytes reach the application.
    let chunk = stream.next_chunk().await.expect("chunk").expect("data");
    assert_eq!(chunk.as_slice(), b"hello");

    // Dropping the stream flushes the outstanding connection credit, which must
    // equal the whole frame payload, padding included.
    drop(stream);
    let mut restored = 0u32;
    let drain = async {
      loop {
        let frame = read_peer_frame(&mut peer).await;
        if frame.kind == FRAME_WINDOW_UPDATE && frame.id == 0 {
          restored += read_be_u32(&frame.payload);
          if restored >= payload.len() as u32 {
            return;
          }
        }
      }
    };
    timeout(Duration::from_millis(500), pin!(drain))
      .await
      .expect("connection window credit within timeout");
    assert_eq!(
      restored, 9,
      "padded DATA must spend its full payload length of connection window"
    );
    assert!(conn.is_usable());
    conn.close();
  });
}

#[test]
fn empty_data_on_a_retired_stream_sends_no_zero_window_update() {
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
    drop(stream);
    for _ in 0..2 {
      pump().await;
    }
    let rst = read_peer_frame(&mut peer).await;
    assert_eq!(rst.kind, FRAME_RST_STREAM);

    // An empty DATA frame on the retired stream carries no credit, so it must
    // neither acknowledge a zero increment nor fail the connection.
    send_peer_frame(&mut peer, FRAME_DATA, 0, id, b"").await;
    send_peer_frame(&mut peer, FRAME_PING, 0, 0, b"12345678").await;
    for _ in 0..4 {
      pump().await;
    }
    loop {
      let frame = read_peer_frame(&mut peer).await;
      assert!(
        !(frame.kind == FRAME_WINDOW_UPDATE && frame.id == 0 && read_be_u32(&frame.payload) == 0),
        "zero WINDOW_UPDATE increment on a retired stream"
      );
      if frame.kind == FRAME_PING {
        break;
      }
    }
    conn.close();
  });
}

#[test]
fn data_on_a_closed_stream_batches_connection_credit() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    let closed = conn.start_request(&REQ_HEAD, true).await.expect("start");
    let closed_id = closed.id();
    let mut live = conn.start_request(&REQ_HEAD, true).await.expect("start");
    let live_id = live.id();
    let mut head_cnt = 0;
    while head_cnt < 2 {
      if read_peer_frame(&mut peer).await.kind == FRAME_HEADER {
        head_cnt += 1;
      }
    }
    drop(closed);
    for _ in 0..2 {
      pump().await;
    }
    let rst = read_peer_frame(&mut peer).await;
    assert_eq!(rst.kind, FRAME_RST_STREAM);
    assert_eq!(rst.id, closed_id);

    // A burst of tiny DATA frames on the retired stream must not queue one
    // WINDOW_UPDATE each: the credit waits for the half-window batch.
    for _ in 0..1025 {
      send_peer_frame(&mut peer, FRAME_DATA, 0, closed_id, b"x").await;
      pump().await;
    }
    send_peer_frame(&mut peer, FRAME_PING, 0, 0, b"credit01").await;
    loop {
      let frame = read_peer_frame(&mut peer).await;
      assert!(
        !(frame.kind == FRAME_WINDOW_UPDATE && frame.id == 0),
        "a sub-window burst must not emit a connection WINDOW_UPDATE"
      );
      if frame.kind == FRAME_PING {
        break;
      }
    }

    // Crossing half a window flushes exactly one WINDOW_UPDATE that covers the
    // whole burst.
    for len in [16_384usize, 15_359] {
      send_peer_frame(&mut peer, FRAME_DATA, 0, closed_id, &vec![b'x'; len]).await;
      pump().await;
    }
    send_peer_frame(&mut peer, FRAME_PING, 0, 0, b"credit02").await;
    let mut window_cnt = 0;
    loop {
      let frame = read_peer_frame(&mut peer).await;
      if frame.kind == FRAME_WINDOW_UPDATE && frame.id == 0 {
        assert_eq!(read_be_u32(&frame.payload), 32_768);
        window_cnt += 1;
      }
      if frame.kind == FRAME_PING {
        break;
      }
    }
    assert_eq!(
      window_cnt, 1,
      "the connection credit must flush as one batch"
    );

    // The retirements must not disturb a live response on the same connection.
    let mut encoder = HpackEncoder::new();
    let block = response_block(&mut encoder, "200");
    send_peer_frame(&mut peer, FRAME_HEADER, FLAG_END_HEADER, live_id, &block).await;
    send_peer_frame(&mut peer, FRAME_DATA, FLAG_END_STREAM, live_id, b"live").await;
    let head = live.recv_head().await.expect("live head");
    assert_eq!(head.status(), 200);
    let chunk = live.next_chunk().await.expect("chunk").expect("data");
    assert_eq!(chunk.as_slice(), b"live");
    assert!(live.next_chunk().await.expect("end").is_none());
    assert!(conn.is_usable());
    assert_eq!(conn.active_cnt(), 0);
    conn.close();
  });
}
