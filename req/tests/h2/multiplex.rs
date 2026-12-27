use std::{cell::RefCell, rc::Rc};

use hio_h2::hpack::{HpackDecoder, HpackEncoder, MAX_DYNAMIC_TABLE_SIZE};
use hio_req::{H2Conn, HeaderRef};

use super::common::{
  End, FLAG_END_HEADER, FLAG_END_STREAM, FRAME_DATA, FRAME_HEADER, Pipe, handshake,
  read_peer_frame, response_block, run, send_peer_frame,
};

#[test]
fn multiplexes_hundred_stream_out_of_order() {
  run(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client = End::new(&pipe, 0);
    let mut peer = End::new(&pipe, 1);
    let conn = H2Conn::new(client).expect("connection");
    let setting_li = handshake(&mut peer).await;
    assert!(setting_li.contains(&(1, MAX_DYNAMIC_TABLE_SIZE as u32)));
    assert!(setting_li.contains(&(2, 0)));
    assert!(setting_li.contains(&(4, 65_535)));

    let mut stream_li = Vec::new();
    for idx in 0..100usize {
      let path = format!("/{idx}");
      let head = [
        HeaderRef {
          name: ":method",
          val: "GET",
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
          val: &path,
        },
      ];
      stream_li.push(conn.start_request(&head, true).await.expect("start"));
    }

    let mut decoder = HpackDecoder::new();
    let mut id_li = Vec::new();
    while id_li.len() < 100 {
      let frame = read_peer_frame(&mut peer).await;
      if frame.kind != FRAME_HEADER {
        continue;
      }
      assert_eq!(frame.flag & FLAG_END_HEADER, FLAG_END_HEADER);
      assert_eq!(frame.flag & FLAG_END_STREAM, FLAG_END_STREAM);
      let field_li = decoder
        .decode(&frame.payload, MAX_DYNAMIC_TABLE_SIZE, usize::MAX)
        .expect("request block")
        .field_li;
      assert!(
        field_li
          .iter()
          .any(|field| field.name.as_slice() == b":path")
      );
      id_li.push(frame.id);
    }
    id_li.sort_unstable();
    for (pos, id) in id_li.iter().enumerate() {
      assert_eq!(*id, 1 + 2 * pos as u32);
    }

    let task_li: Vec<_> = stream_li
      .into_iter()
      .enumerate()
      .map(|(idx, mut stream)| {
        hio_exec::spawn_local(async move {
          let head = stream.recv_head().await.expect("response head");
          assert_eq!(head.status(), 200);
          let mut body = Vec::new();
          while let Some(chunk) = stream.next_chunk().await.expect("body chunk") {
            body.extend_from_slice(chunk.as_slice());
          }
          (idx, body)
        })
      })
      .collect();

    let mut encoder = HpackEncoder::new();
    // Heads arrive in reverse order, then two DATA rounds interleave every
    // stream, so no stream's body is contiguous on the wire.
    for &id in id_li.iter().rev() {
      let block = response_block(&mut encoder, "200");
      send_peer_frame(&mut peer, FRAME_HEADER, FLAG_END_HEADER, id, &block).await;
    }
    for (idx, &id) in id_li.iter().enumerate() {
      let first = format!("body-{idx}-a");
      send_peer_frame(&mut peer, FRAME_DATA, 0, id, first.as_bytes()).await;
    }
    for (idx, &id) in id_li.iter().enumerate() {
      let second = format!("body-{idx}-b");
      send_peer_frame(
        &mut peer,
        FRAME_DATA,
        FLAG_END_STREAM,
        id,
        second.as_bytes(),
      )
      .await;
    }

    let mut seen = [false; 100];
    for handle in task_li {
      let (idx, body) = handle.await.expect("stream task");
      let head = format!("body-{idx}-a");
      let tail = format!("body-{idx}-b");
      assert_eq!(body.as_slice(), format!("{head}{tail}").as_bytes());
      assert!(!seen[idx], "duplicate result for stream {idx}");
      seen[idx] = true;
    }
    assert!(seen.iter().all(|&hit| hit));
    assert_eq!(conn.active_cnt(), 0);
    assert!(conn.is_usable());
    conn.close();
  });
}
