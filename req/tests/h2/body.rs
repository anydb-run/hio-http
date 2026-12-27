use std::{cell::RefCell, rc::Rc};

use hio_buf::{LocalBuf, LocalBufMut};
use hio_h2::{frame::CODE_PROTOCOL, hpack::HpackEncoder};
use hio_req::{H2Conn, HeaderRef, ReqError};

use super::common::{
  End, FLAG_END_HEADER, FLAG_END_STREAM, FLAG_PADDED, FRAME_DATA, FRAME_HEADER, FRAME_RST_STREAM,
  FRAME_WINDOW_UPDATE, Pipe, REQ_HEAD, handshake, read_be_u32, read_kind, read_peer_frame,
  response_block, run, send_peer_frame,
};

#[test]
fn data_before_the_response_head_is_a_stream_protocol_error() {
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

    // RFC 9113 section 8.1: a HEADERS frame must precede any DATA frame.
    send_peer_frame(&mut peer, FRAME_DATA, 0, id, b"body-before-head").await;
    let reset = read_kind(&mut peer, FRAME_RST_STREAM).await;
    assert_eq!(reset.id, id);
    assert_eq!(read_be_u32(&reset.payload), 1);
    assert!(matches!(stream.recv_head().await, Err(ReqError::H2 { .. })));
    assert!(conn.is_usable());
    drop(stream);
    conn.close();
  });
}

#[test]
fn trailer_without_end_stream_resets_the_stream() {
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
    let head = stream.recv_head().await.expect("head");
    assert_eq!(head.status(), 200);

    // A trailer section that does not end the stream is a protocol error.
    let mut trailer = LocalBufMut::new();
    encoder.encode_header(&mut trailer, "x-checksum", "0");
    let trailer = trailer.freeze();
    send_peer_frame(&mut peer, FRAME_HEADER, FLAG_END_HEADER, id, &trailer).await;
    let reset = read_kind(&mut peer, FRAME_RST_STREAM).await;
    assert_eq!(reset.id, id);
    assert_eq!(read_be_u32(&reset.payload), 1);
    assert!(conn.is_usable());
    assert_eq!(conn.active_cnt(), 0);
    drop(stream);
    conn.close();
  });
}

#[test]
fn trailer_with_end_stream_ends_the_body() {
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
    let head = stream.recv_head().await.expect("head");
    assert_eq!(head.status(), 200);

    // A trailer section that ends the stream closes the body cleanly.
    let mut trailer = LocalBufMut::new();
    encoder.encode_header(&mut trailer, "x-checksum", "0");
    let trailer = trailer.freeze();
    send_peer_frame(
      &mut peer,
      FRAME_HEADER,
      FLAG_END_HEADER | FLAG_END_STREAM,
      id,
      &trailer,
    )
    .await;
    assert!(stream.next_chunk().await.expect("end of body").is_none());
    assert!(stream.is_remote_end());
    assert!(conn.is_usable());
    drop(stream);
    assert_eq!(conn.active_cnt(), 0);
    conn.close();
  });
}
/// Encodes a response with the supplied content-length field lines.
fn length_block(encoder: &mut HpackEncoder, status: &str, len_li: &[&str]) -> LocalBuf {
  let mut block = LocalBufMut::new();
  encoder.encode_header(&mut block, ":status", status);
  for len in len_li {
    encoder.encode_header(&mut block, "content-length", len);
  }
  block.freeze()
}

/// The peer must see a protocol reset for this stream only.
async fn expect_protocol_reset(peer: &mut End, id: u32) {
  let rst = read_peer_frame(peer).await;
  assert_eq!((rst.kind, rst.id), (FRAME_RST_STREAM, id));
  assert_eq!(read_be_u32(&rst.payload), CODE_PROTOCOL);
}

#[test]
fn content_length_error_is_local_to_one_stream() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let conn = H2Conn::new(End::new(&pipe, 0)).expect("connection");
    let mut peer = End::new(&pipe, 1);
    handshake(&mut peer).await;
    let mut encoder = HpackEncoder::new();

    let mut good = conn.start_request(&REQ_HEAD, true).await.expect("start");
    assert_eq!(read_peer_frame(&mut peer).await.id, good.id());
    let block = length_block(&mut encoder, "200", &["5"]);
    send_peer_frame(&mut peer, FRAME_HEADER, FLAG_END_HEADER, good.id(), &block).await;
    assert_eq!(good.recv_head().await.expect("head").status(), 200);

    for (len, end, trailer) in [
      ("5", FLAG_END_STREAM, false),
      ("2", 0, false),
      ("5", 0, true),
    ] {
      let mut bad = conn.start_request(&REQ_HEAD, true).await.expect("start");
      let id = bad.id();
      assert_eq!(read_peer_frame(&mut peer).await.id, id);
      let block = length_block(&mut encoder, "200", &[len]);
      send_peer_frame(&mut peer, FRAME_HEADER, FLAG_END_HEADER, id, &block).await;
      assert_eq!(bad.recv_head().await.expect("head").status(), 200);
      // The frame spends five window bytes but carries only three body bytes.
      let payload = b"\x01abc\0";
      send_peer_frame(&mut peer, FRAME_DATA, FLAG_PADDED | end, id, payload).await;
      if trailer {
        let part = bad.next_chunk().await.unwrap().unwrap();
        assert_eq!(part.as_slice(), b"abc");
        send_peer_frame(
          &mut peer,
          FRAME_HEADER,
          FLAG_END_HEADER | FLAG_END_STREAM,
          id,
          &[],
        )
        .await;
      }
      assert!(matches!(
        bad.next_chunk().await,
        Err(ReqError::H2 {
          code: CODE_PROTOCOL,
          ..
        })
      ));
      let credit = read_peer_frame(&mut peer).await;
      assert_eq!((credit.kind, credit.id), (FRAME_WINDOW_UPDATE, 0));
      assert_eq!(read_be_u32(&credit.payload), payload.len() as u32);
      expect_protocol_reset(&mut peer, id).await;
      assert_eq!(conn.active_cnt(), 1);
    }

    for (len_li, end) in [
      (&["5"][..], FLAG_END_STREAM),
      (&[""], 0),
      (&["5x"], 0),
      (&["18446744073709551616"], 0),
      (&["5", "4"], 0),
      (&["5", "5"], 0),
    ] {
      let mut bad = conn.start_request(&REQ_HEAD, true).await.expect("start");
      let id = bad.id();
      assert_eq!(read_peer_frame(&mut peer).await.id, id);
      let block = length_block(&mut encoder, "200", len_li);
      send_peer_frame(&mut peer, FRAME_HEADER, FLAG_END_HEADER | end, id, &block).await;
      assert!(matches!(
        bad.recv_head().await,
        Err(ReqError::H2 {
          code: CODE_PROTOCOL,
          ..
        })
      ));
      expect_protocol_reset(&mut peer, id).await;
      assert_eq!(conn.active_cnt(), 1);
    }

    // Padding on both frames must not count towards the declared length.
    send_peer_frame(&mut peer, FRAME_DATA, FLAG_PADDED, good.id(), b"\x01ab\0").await;
    send_peer_frame(
      &mut peer,
      FRAME_DATA,
      FLAG_PADDED | FLAG_END_STREAM,
      good.id(),
      b"\x02cde\0\0",
    )
    .await;
    assert_eq!(good.next_chunk().await.unwrap().unwrap().as_slice(), b"ab");
    assert_eq!(good.next_chunk().await.unwrap().unwrap().as_slice(), b"cde");
    assert!(good.next_chunk().await.unwrap().is_none());
    assert_eq!(conn.active_cnt(), 0);
    assert!(conn.is_usable());
    conn.close();
  });
}

#[test]
fn content_length_on_head_or_not_modified_describes_the_representation() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let conn = H2Conn::new(End::new(&pipe, 0)).expect("connection");
    let mut peer = End::new(&pipe, 1);
    handshake(&mut peer).await;
    let mut encoder = HpackEncoder::new();
    for (request, status, len) in [
      (&HEAD_REQ_HEAD, "200", "9"),
      (&REQ_HEAD, "304", "9"),
      (&REQ_HEAD, "200", "0"),
    ] {
      let mut stream = conn.start_request(request, true).await.expect("start");
      let id = stream.id();
      assert_eq!(read_peer_frame(&mut peer).await.id, id);
      let block = length_block(&mut encoder, status, &[len]);
      send_peer_frame(
        &mut peer,
        FRAME_HEADER,
        FLAG_END_HEADER | FLAG_END_STREAM,
        id,
        &block,
      )
      .await;
      assert_eq!(
        stream
          .recv_head()
          .await
          .expect("head")
          .header_str("content-length"),
        Some(len)
      );
      assert!(stream.next_chunk().await.unwrap().is_none());
    }
    assert_eq!(conn.active_cnt(), 0);
    conn.close();
  });
}

#[test]
fn data_on_a_bodyless_response_resets_the_stream() {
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
    let block = response_block(&mut encoder, "204");
    send_peer_frame(&mut peer, FRAME_HEADER, FLAG_END_HEADER, id, &block).await;
    assert_eq!(stream.recv_head().await.expect("head").status(), 204);

    // RFC 9113 section 8.1: a 204 response never carries content, so a
    // non-empty DATA frame is a stream protocol error.
    send_peer_frame(&mut peer, FRAME_DATA, 0, id, b"bad").await;
    let reset = read_kind(&mut peer, FRAME_RST_STREAM).await;
    assert_eq!(reset.id, id);
    assert_eq!(read_be_u32(&reset.payload), 1);
    assert!(matches!(
      stream.next_chunk().await,
      Err(ReqError::H2 { code: 1, .. })
    ));
    assert!(conn.is_usable());
    drop(stream);
    conn.close();
  });
}

/// Request pseudo-headers of a `HEAD` request.
const HEAD_REQ_HEAD: [HeaderRef<'static>; 4] = [
  HeaderRef {
    name: ":method",
    val: "HEAD",
  },
  HeaderRef {
    name: ":scheme",
    val: "https",
  },
  HeaderRef {
    name: ":authority",
    val: "example.com",
  },
  HeaderRef {
    name: ":path",
    val: "/",
  },
];

#[test]
fn data_on_a_205_response_resets_the_stream() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    let mut stream = conn.start_request(&REQ_HEAD, false).await.expect("start");
    let id = stream.id();
    assert_eq!(read_peer_frame(&mut peer).await.kind, FRAME_HEADER);
    let mut encoder = HpackEncoder::new();
    let block = response_block(&mut encoder, "205");
    send_peer_frame(&mut peer, FRAME_HEADER, FLAG_END_HEADER, id, &block).await;
    assert_eq!(stream.recv_head().await.expect("head").status(), 205);

    // RFC 9110 section 15.3.6: a 205 response never carries content.
    send_peer_frame(&mut peer, FRAME_DATA, 0, id, b"bad").await;
    let reset = read_kind(&mut peer, FRAME_RST_STREAM).await;
    assert_eq!(reset.id, id);
    assert_eq!(read_be_u32(&reset.payload), 1);
    assert!(matches!(
      stream.next_chunk().await,
      Err(ReqError::H2 { code: 1, .. })
    ));
    assert!(conn.is_usable());
    drop(stream);
    conn.close();
  });
}

#[test]
fn data_on_a_head_response_resets_the_stream() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    handshake(&mut peer).await;

    let mut stream = conn
      .start_request(&HEAD_REQ_HEAD, true)
      .await
      .expect("start");
    let id = stream.id();
    assert_eq!(read_peer_frame(&mut peer).await.kind, FRAME_HEADER);
    let mut encoder = HpackEncoder::new();
    let block = response_block(&mut encoder, "200");
    send_peer_frame(&mut peer, FRAME_HEADER, FLAG_END_HEADER, id, &block).await;
    assert_eq!(stream.recv_head().await.expect("head").status(), 200);

    // RFC 9110 section 9.3.2: a response to HEAD never carries content.
    send_peer_frame(&mut peer, FRAME_DATA, 0, id, b"bad").await;
    let reset = read_kind(&mut peer, FRAME_RST_STREAM).await;
    assert_eq!(reset.id, id);
    assert_eq!(read_be_u32(&reset.payload), 1);
    assert!(matches!(
      stream.next_chunk().await,
      Err(ReqError::H2 { code: 1, .. })
    ));
    drop(stream);
    conn.close();
  });
}

#[test]
fn empty_data_on_a_bodyless_response_keeps_the_stream() {
  for status in ["204", "205", "304"] {
    run(async {
      let pipe = Rc::new(RefCell::new(Pipe::new()));
      let client = End::new(&pipe, 0);
      let mut peer = End::new(&pipe, 1);
      let conn = H2Conn::new(client).expect("connection");
      handshake(&mut peer).await;

      let mut stream = conn.start_request(&REQ_HEAD, false).await.expect("start");
      let id = stream.id();
      assert_eq!(read_peer_frame(&mut peer).await.kind, FRAME_HEADER);
      let mut encoder = HpackEncoder::new();
      let block = response_block(&mut encoder, status);
      send_peer_frame(&mut peer, FRAME_HEADER, FLAG_END_HEADER, id, &block).await;
      let expected: u16 = status.parse().expect("status literal");
      assert_eq!(stream.recv_head().await.expect("head").status(), expected);

      // RFC 9113 section 8.1: an empty DATA frame is legal.
      send_peer_frame(&mut peer, FRAME_DATA, FLAG_END_STREAM, id, b"").await;
      let chunk = stream
        .next_chunk()
        .await
        .expect("empty chunk")
        .expect("chunk");
      assert!(chunk.as_slice().is_empty());
      assert!(stream.next_chunk().await.expect("end of body").is_none());
      assert!(stream.is_remote_end());
      assert!(conn.is_usable());
      drop(stream);
      conn.close();
    });
  }
}
