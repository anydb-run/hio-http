use core::pin::pin;
use std::{cell::RefCell, iter::repeat_n, rc::Rc, time::Duration};

use hio_buf::LocalBufMut;
use hio_exec::timeout;
use hio_h2::hpack::HpackEncoder;
use hio_req::{H2Conn, ReqError};

use super::common::{
  End, FLAG_END_HEADER, FLAG_END_STREAM, FRAME_CONTINUATION, FRAME_DATA, FRAME_GOAWAY,
  FRAME_HEADER, FRAME_RST_STREAM, Pipe, REQ_HEAD, handshake, read_be_u32, read_kind,
  read_peer_frame, response_block, run, send_peer_frame,
};

#[test]
fn continuation_assembles_a_split_head() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    let mut stream = conn.start_request(&REQ_HEAD, true).await.expect("start");
    let id = stream.id();
    let frame = read_peer_frame(&mut peer).await;
    assert_eq!(frame.kind, FRAME_HEADER);

    let mut encoder = HpackEncoder::new();
    let block = response_block(&mut encoder, "200");
    let split = block.len() / 2;
    send_peer_frame(&mut peer, FRAME_HEADER, 0, id, &block.as_slice()[..split]).await;
    send_peer_frame(
      &mut peer,
      FRAME_CONTINUATION,
      FLAG_END_HEADER,
      id,
      &block.as_slice()[split..],
    )
    .await;
    send_peer_frame(&mut peer, FRAME_DATA, FLAG_END_STREAM, id, b"split").await;

    let head = stream.recv_head().await.expect("head");
    assert_eq!(head.status(), 200);
    let chunk = stream.next_chunk().await.expect("chunk").expect("data");
    assert_eq!(chunk.as_slice(), b"split");
    assert!(stream.next_chunk().await.expect("end").is_none());
    assert_eq!(conn.active_cnt(), 0);
    conn.close();
  });
}

#[test]
fn response_connection_field_is_rejected() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    let mut stream = conn.start_request(&REQ_HEAD, true).await.expect("start");
    let id = stream.id();
    let frame = read_peer_frame(&mut peer).await;
    assert_eq!(frame.kind, FRAME_HEADER);

    let mut encoder = HpackEncoder::new();
    let mut block = LocalBufMut::new();
    encoder.encode_header(&mut block, ":status", "200");
    // `te: trailers` is a request-only exception; a response may not carry it.
    encoder.encode_header(&mut block, "te", "trailers");
    let block = block.freeze();
    send_peer_frame(
      &mut peer,
      FRAME_HEADER,
      FLAG_END_HEADER | FLAG_END_STREAM,
      id,
      &block,
    )
    .await;

    let Err(ReqError::H2 { .. }) = stream.recv_head().await else {
      panic!("a connection-specific response field must fail the head");
    };
    assert!(conn.is_usable());
    conn.close();
  });
}

#[test]
fn response_trailer_framing_fields_are_rejected() {
  for name in ["content-length", "host", "te"] {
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
      stream.recv_head().await.expect("head");

      let mut trailer = LocalBufMut::new();
      encoder.encode_header(&mut trailer, name, "1");
      let trailer = trailer.freeze();
      send_peer_frame(
        &mut peer,
        FRAME_HEADER,
        FLAG_END_HEADER | FLAG_END_STREAM,
        id,
        &trailer,
      )
      .await;
      assert!(
        stream.next_chunk().await.is_err(),
        "{name} must be rejected in a trailer"
      );
      conn.close();
    });
  }
}

#[test]
fn non_utf8_response_value_is_rejected() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    let mut stream = conn.start_request(&REQ_HEAD, true).await.expect("start");
    let id = stream.id();
    let frame = read_peer_frame(&mut peer).await;
    assert_eq!(frame.kind, FRAME_HEADER);

    // `:status: 200` (static index 8) followed by literal `x-bad: 0x80`, which
    // is a legal HTTP/2 byte string but not UTF-8.
    let block = [0x88u8, 0x00, 0x05, b'x', b'-', b'b', b'a', b'd', 0x01, 0x80];
    send_peer_frame(
      &mut peer,
      FRAME_HEADER,
      FLAG_END_HEADER | FLAG_END_STREAM,
      id,
      &block,
    )
    .await;

    let Err(ReqError::H2 { .. }) = stream.recv_head().await else {
      panic!("a non-UTF-8 field value must fail the head");
    };
    assert!(conn.is_usable());
    conn.close();
  });
}

#[test]
fn interleaved_frame_during_header_block_is_rejected() {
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

    let mut encoder = HpackEncoder::new();
    let block = response_block(&mut encoder, "200");
    let split = block.len() / 2;
    send_peer_frame(&mut peer, FRAME_HEADER, 0, id, &block.as_slice()[..split]).await;
    send_peer_frame(&mut peer, FRAME_DATA, 0, id, b"x").await;

    let goaway = read_kind(&mut peer, FRAME_GOAWAY).await;
    assert_eq!(read_be_u32(&goaway.payload[4..8]), 1);
    assert!(!conn.is_usable());
    drop(stream);
  });
}

#[test]
fn head_after_end_stream_resets_the_stream() {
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
    send_peer_frame(
      &mut peer,
      FRAME_HEADER,
      FLAG_END_HEADER | FLAG_END_STREAM,
      id,
      &block,
    )
    .await;
    let head = stream.recv_head().await.expect("head");
    assert_eq!(head.status(), 200);

    // A second header block after END_STREAM is a stream error, and the block
    // is still decoded so the connection-scoped table stays in sync.
    let mut late = LocalBufMut::new();
    encoder.encode_header(&mut late, "x-late", "1");
    let late = late.freeze();
    send_peer_frame(
      &mut peer,
      FRAME_HEADER,
      FLAG_END_HEADER | FLAG_END_STREAM,
      id,
      &late,
    )
    .await;
    let reset = read_kind(&mut peer, FRAME_RST_STREAM).await;
    assert_eq!(reset.id, id);
    assert_eq!(read_be_u32(&reset.payload), 5);
    assert!(conn.is_usable());
    assert_eq!(conn.active_cnt(), 0);
    drop(stream);
    conn.close();
  });
}

#[test]
fn a_header_block_above_the_field_budget_resets_only_its_stream() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;
    let mut encoder = HpackEncoder::new();

    // 128 fields are accepted. The last one seeds a one-byte dynamic entry so
    // the flood below can reference it without spending the block-size budget.
    let mut stream = conn.start_request(&REQ_HEAD, false).await.expect("start");
    let id = stream.id();
    let frame = read_peer_frame(&mut peer).await;
    assert_eq!(frame.kind, FRAME_HEADER);
    let mut block = LocalBufMut::new();
    encoder.encode_header(&mut block, ":status", "200");
    for idx in 1..127 {
      encoder.encode_header(&mut block, &format!("x-{idx}"), "v");
    }
    encoder.encode_header(&mut block, "a", "");
    let block = block.freeze();
    send_peer_frame(
      &mut peer,
      FRAME_HEADER,
      FLAG_END_HEADER | FLAG_END_STREAM,
      id,
      &block,
    )
    .await;
    let head = stream.recv_head().await.expect("head at the budget");
    assert_eq!(head.status(), 200);

    // `0x88` is `:status 200`; every `0xBE` is a one-byte reference to the
    // newest dynamic entry `a: ""`, so 65 527 fields decode within the 64 KiB
    // block limit. Only a field-count budget can stop them, and only this
    // stream is reset.
    let mut flood = vec![0x88u8];
    flood.extend(repeat_n(0xBEu8, 65_526));
    let mut second = conn.start_request(&REQ_HEAD, false).await.expect("start");
    let second_id = second.id();
    let frame = read_peer_frame(&mut peer).await;
    assert_eq!(frame.kind, FRAME_HEADER);
    let (first, rest) = flood.split_at(16 * 1024);
    send_peer_frame(&mut peer, FRAME_HEADER, 0, second_id, first).await;
    let mut left = rest;
    while left.len() > 16 * 1024 {
      let (part, tail) = left.split_at(16 * 1024);
      send_peer_frame(&mut peer, FRAME_CONTINUATION, 0, second_id, part).await;
      left = tail;
    }
    send_peer_frame(
      &mut peer,
      FRAME_CONTINUATION,
      FLAG_END_HEADER,
      second_id,
      left,
    )
    .await;
    let reset = timeout(
      Duration::from_millis(500),
      pin!(read_kind(&mut peer, FRAME_RST_STREAM)),
    )
    .await
    .expect("the field budget must reset the stream");
    assert_eq!(reset.id, second_id);
    assert_eq!(read_be_u32(&reset.payload), 0xb);
    assert!(matches!(
      second.recv_head().await,
      Err(ReqError::H2 {
        detail: "too many header fields",
        ..
      })
    ));
    assert!(conn.is_usable());
    drop((stream, second));
    conn.close();
  });
}

#[test]
fn informational_heads_are_skipped_bounded_and_never_end_the_stream() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;
    let mut encoder = HpackEncoder::new();

    // An informational head precedes the final response and is dropped.
    let mut stream = conn.start_request(&REQ_HEAD, false).await.expect("start");
    let id = stream.id();
    let frame = read_peer_frame(&mut peer).await;
    assert_eq!(frame.kind, FRAME_HEADER);
    let early = response_block(&mut encoder, "103");
    send_peer_frame(&mut peer, FRAME_HEADER, FLAG_END_HEADER, id, &early).await;
    let block = response_block(&mut encoder, "200");
    send_peer_frame(
      &mut peer,
      FRAME_HEADER,
      FLAG_END_HEADER | FLAG_END_STREAM,
      id,
      &block,
    )
    .await;
    let head = stream.recv_head().await.expect("final head");
    assert_eq!(head.status(), 200);

    // `END_STREAM` on an informational head is a stream protocol error.
    let second = conn.start_request(&REQ_HEAD, false).await.expect("start");
    let second_id = second.id();
    let frame = read_peer_frame(&mut peer).await;
    assert_eq!(frame.kind, FRAME_HEADER);
    let early = response_block(&mut encoder, "103");
    send_peer_frame(
      &mut peer,
      FRAME_HEADER,
      FLAG_END_HEADER | FLAG_END_STREAM,
      second_id,
      &early,
    )
    .await;
    let reset = read_kind(&mut peer, FRAME_RST_STREAM).await;
    assert_eq!(reset.id, second_id);
    assert_eq!(read_be_u32(&reset.payload), 1);

    // A peer cannot spend the connection on informational heads forever.
    let third = conn.start_request(&REQ_HEAD, false).await.expect("start");
    let third_id = third.id();
    let frame = read_peer_frame(&mut peer).await;
    assert_eq!(frame.kind, FRAME_HEADER);
    for _ in 0..9 {
      let early = response_block(&mut encoder, "103");
      send_peer_frame(&mut peer, FRAME_HEADER, FLAG_END_HEADER, third_id, &early).await;
    }
    let reset = read_kind(&mut peer, FRAME_RST_STREAM).await;
    assert_eq!(reset.id, third_id);
    assert_eq!(read_be_u32(&reset.payload), 0xb);
    assert!(conn.is_usable());
    drop((stream, second, third));
    conn.close();
  });
}

#[test]
fn continuation_flood_is_capped_by_fragment_count() {
  // Mirrors the crate-internal `MAX_EMPTY_FRAG`: only zero-length fragments
  // can spin without consuming the byte budget, and each costs a nine-byte
  // frame head, so the wire budget bounds them.
  const MAX_EMPTY_FRAG: usize = (64 * 1024 / 9) + 4;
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

    let mut encoder = HpackEncoder::new();
    let block = response_block(&mut encoder, "200");
    send_peer_frame(&mut peer, FRAME_HEADER, 0, id, &block.as_slice()[..1]).await;
    // Zero-length fragments count toward the cap, and the byte total stays far
    // below the assembly limit, so only the fragment count can end this
    // connection.
    for _ in 0..=MAX_EMPTY_FRAG {
      send_peer_frame(&mut peer, FRAME_CONTINUATION, 0, id, &[]).await;
    }
    let goaway = read_kind(&mut peer, FRAME_GOAWAY).await;
    assert_eq!(read_be_u32(&goaway.payload[4..8]), 6);
    assert!(!conn.is_usable());
    drop(stream);
    conn.close();
  });
}

#[test]
fn small_continuation_fragments_decode_a_large_head() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    let mut stream = conn.start_request(&REQ_HEAD, true).await.expect("start");
    let id = stream.id();
    let frame = read_peer_frame(&mut peer).await;
    assert_eq!(frame.kind, FRAME_HEADER);

    // A 55 KiB high-entropy value Huffman-encodes to more than eight 4 KiB
    // fragments, all of which are legal even though the default frame size is
    // 16 KiB.
    let mut x = 0x1234_5678u32;
    let big: String = (0..55 * 1024)
      .map(|_| {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        char::from(b'!' + ((x >> 24) % 90) as u8)
      })
      .collect();
    let mut encoder = HpackEncoder::new();
    let mut block = LocalBufMut::new();
    encoder.encode_header(&mut block, ":status", "200");
    encoder.encode_header(&mut block, "x-big", &big);
    let block = block.freeze();
    assert!(
      block.len() > 36 * 1024,
      "block must span more than 8 fragments"
    );

    let mut off = 0usize;
    let mut first = true;
    while off < block.len() {
      let take = 4096.min(block.len() - off);
      let last = off + take == block.len();
      let flag = if last { FLAG_END_HEADER } else { 0 };
      let kind = if first {
        FRAME_HEADER
      } else {
        FRAME_CONTINUATION
      };
      send_peer_frame(
        &mut peer,
        kind,
        flag,
        id,
        &block.as_slice()[off..off + take],
      )
      .await;
      off += take;
      first = false;
    }
    send_peer_frame(&mut peer, FRAME_DATA, FLAG_END_STREAM, id, b"").await;

    let head = stream.recv_head().await.expect("head");
    assert_eq!(head.status(), 200);
    assert_eq!(head.header_str("x-big").map(str::len), Some(big.len()));
    assert!(conn.is_usable());
    conn.close();
  });
}
