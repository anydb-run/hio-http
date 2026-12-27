//! Shared HTTP/2 wire helpers and routing peers.

use std::{cell::Cell, rc::Rc, str::from_utf8};

use hio_buf::{LocalBuf, LocalBufMut, ReadRentExt, WriteRentExt};
use hio_exec::spawn_local;
use hio_h2::{
  frame::PREFACE,
  hpack::{HpackDecoder, HpackEncoder},
};
use hio_mock::MockDriver;
use hio_req::{AlpnPolicy, Client, ClientBuilder};
use hio_tcp::TcpListener;
use hio_trait::{AsyncReadRent, AsyncWriteRent, IoResult};
use ihash::{HashMap, HashMapExt};

use super::common::coded_route;

/// Frame type constants used by the test peer.
pub(super) const FRAME_DATA: u8 = 0x0;
pub(super) const FRAME_HEADER: u8 = 0x1;
pub(super) const FRAME_SETTING: u8 = 0x4;
pub(super) const FRAME_PING: u8 = 0x6;
pub(super) const FRAME_CONTINUATION: u8 = 0x9;
pub(super) const FLAG_END_STREAM: u8 = 0x1;
pub(super) const FLAG_ACK: u8 = 0x1;
pub(super) const FLAG_END_HEADER: u8 = 0x4;

/// Reads exactly `len` bytes from one stream.
pub(super) async fn read_raw<S: AsyncReadRent>(stream: &mut S, len: usize) -> Vec<u8> {
  let buf = LocalBufMut::with_cap(len);
  let (res, buf) = stream.read_exact(buf).await;
  res.expect("peer read");
  buf.as_slice()[..len].to_vec()
}

/// Writes one buffer in full.
pub(super) async fn write_raw<S: AsyncWriteRent>(stream: &mut S, data: &[u8]) {
  let (res, _) = stream.write_all(LocalBuf::copy_from_slice(data)).await;
  res.expect("peer write");
}

/// Reads one HTTP/2 frame.
pub(super) async fn read_frame<S: AsyncReadRent>(stream: &mut S) -> (u8, u8, u32, Vec<u8>) {
  let head = read_raw(stream, 9).await;
  let len = (usize::from(head[0]) << 16) | (usize::from(head[1]) << 8) | usize::from(head[2]);
  let kind = head[3];
  let flag = head[4];
  let id = u32::from_be_bytes([head[5], head[6], head[7], head[8]]) & 0x7fff_ffff;
  let payload = read_raw(stream, len).await;
  (kind, flag, id, payload)
}

/// Sends one HTTP/2 frame.
pub(super) async fn write_frame<S: AsyncWriteRent>(
  stream: &mut S,
  kind: u8,
  flag: u8,
  id: u32,
  payload: &[u8],
) {
  let mut dst = LocalBufMut::with_cap(9 + payload.len());
  let len = payload.len();
  dst.put_u8((len >> 16) as u8);
  dst.put_u8((len >> 8) as u8);
  dst.put_u8(len as u8);
  dst.put_u8(kind);
  dst.put_u8(flag);
  dst.put_slice(&(id & 0x7fff_ffff).to_be_bytes());
  dst.put_slice(payload);
  write_raw(stream, dst.as_slice()).await;
}

/// Minimal HTTP/2 server: answers every request head with a small body.
pub(super) async fn serve_h2<S: AsyncReadRent + AsyncWriteRent>(mut stream: S) {
  let got = read_raw(&mut stream, PREFACE.len()).await;
  assert_eq!(got.as_slice(), PREFACE);
  let mut decoder = HpackDecoder::new();
  let mut encoder = HpackEncoder::new();
  loop {
    let Ok((kind, flag, id, payload)) = read_ok(&mut stream).await else {
      return;
    };
    match kind {
      FRAME_SETTING => {
        if flag & FLAG_ACK == 0 {
          write_frame(&mut stream, FRAME_SETTING, FLAG_ACK, 0, &[]).await;
        }
      }
      FRAME_PING => {
        if flag & FLAG_ACK == 0 {
          write_frame(&mut stream, FRAME_PING, FLAG_ACK, 0, &payload).await;
        }
      }
      FRAME_HEADER => {
        let mut block = payload;
        let mut end_head = flag & FLAG_END_HEADER != 0;
        while !end_head {
          let (next_kind, next_flag, next_id, next) = read_frame(&mut stream).await;
          assert_eq!(next_kind, FRAME_CONTINUATION);
          assert_eq!(next_id, id);
          block.extend_from_slice(&next);
          end_head = next_flag & FLAG_END_HEADER != 0;
        }
        let field_li = decoder
          .decode(&block, 1 << 20, usize::MAX)
          .expect("decode request head")
          .field_li;
        let path = field_li
          .iter()
          .find(|field| field.name.as_slice() == b":path")
          .map_or("/", |field| from_utf8(field.val.as_slice()).unwrap_or("/"));
        // `/te` echoes the `te` field so a test can see what reached the wire.
        // `/accept` echoes `accept-encoding`; the compression routes return
        // the same plaintext under their declared coding fields.
        let (body, enc_li): (Vec<u8>, &[&str]) = if path == "/te" {
          let te = field_li
            .iter()
            .find(|field| field.name.as_slice() == b"te")
            .map_or("none".to_owned(), |field| {
              from_utf8(field.val.as_slice()).unwrap_or("bad").to_owned()
            });
          let conn = field_li
            .iter()
            .any(|field| field.name.as_slice() == b"connection");
          (format!("te={te};connection={conn}").into_bytes(), &[][..])
        } else if path == "/accept" {
          let accept = field_li
            .iter()
            .find(|field| field.name.as_slice() == b"accept-encoding")
            .map_or("none".to_owned(), |field| {
              from_utf8(field.val.as_slice()).unwrap_or("bad").to_owned()
            });
          (accept.into_bytes(), &[][..])
        } else if let Some(hit) = coded_route("GET", path) {
          hit
        } else {
          (format!("h2:{path}").into_bytes(), &[][..])
        };
        let mut resp = LocalBufMut::new();
        encoder.encode_header(&mut resp, ":status", "200");
        encoder.encode_header(&mut resp, "content-type", "text/plain");
        for coding in enc_li {
          encoder.encode_header(&mut resp, "content-encoding", coding);
        }
        let flag = if body.is_empty() {
          FLAG_END_HEADER | FLAG_END_STREAM
        } else {
          FLAG_END_HEADER
        };
        write_frame(&mut stream, FRAME_HEADER, flag, id, resp.as_slice()).await;
        if !body.is_empty() {
          write_frame(&mut stream, FRAME_DATA, FLAG_END_STREAM, id, &body).await;
        }
      }
      _ => {}
    }
  }
}

/// Reads one frame, reporting a clean end of input as an error.
pub(super) async fn read_ok<S: AsyncReadRent>(stream: &mut S) -> IoResult<(u8, u8, u32, Vec<u8>)> {
  let head = LocalBufMut::with_cap(9);
  let (res, head) = stream.read_exact(head).await;
  res?;
  let raw = head.as_slice();
  let len = (usize::from(raw[0]) << 16) | (usize::from(raw[1]) << 8) | usize::from(raw[2]);
  let kind = raw[3];
  let flag = raw[4];
  let id = u32::from_be_bytes([raw[5], raw[6], raw[7], raw[8]]) & 0x7fff_ffff;
  let payload = read_raw(stream, len).await;
  Ok((kind, flag, id, payload))
}

/// Accept loop of the HTTP/2 test peer.
pub(super) async fn accept_h2(listener: TcpListener<MockDriver>) {
  loop {
    let Ok((stream, _peer)) = listener.accept().await else {
      return;
    };
    drop(spawn_local(serve_h2(stream)));
  }
}

/// Frame type of a `GOAWAY`.
pub(super) const FRAME_GOAWAY: u8 = 0x7;

/// Frame type of a flow-control update, used by the routing peer.
pub(super) const FRAME_WINDOW_UPDATE: u8 = 0x8;

/// Largest frame the routing peer sends, matching the client default.
pub(super) const PEER_FRAME_SIZE: usize = 16_384;

/// One request the routing peer is still collecting: path, whether the caller
/// sent `content-length`, and the accumulated body.
pub(super) type PendingReq = (String, bool, Vec<u8>);

/// Response body of the `/cl` probe, which reports the framing the peer saw.
pub(super) fn cl_body(path: &str, has_cl: bool, body: &[u8]) -> Vec<u8> {
  if path.split('?').next() == Some("/cl") {
    format!("cl={has_cl};len={}", body.len()).into_bytes()
  } else {
    body.to_vec()
  }
}

/// Writes one HTTP/2 response head and body.
pub(super) async fn h2_respond<S: AsyncWriteRent>(
  stream: &mut S,
  encoder: &mut HpackEncoder,
  id: u32,
  path: &str,
  body: &[u8],
  frag: &Cell<bool>,
) {
  // A fragment-only `Location` would send the client back to the same target,
  // so the second visit answers instead of redirecting again.
  let (status, location) = match path.split('?').next().unwrap_or(path) {
    "/redir" => ("302", Some("/final")),
    "/loop" => ("302", Some("/loop")),
    "/frag" if !frag.replace(true) => ("302", Some("#frag")),
    _ => ("200", None),
  };
  let mut head = LocalBufMut::new();
  encoder.encode_header(&mut head, ":status", status);
  if let Some(location) = location {
    encoder.encode_header(&mut head, "location", location);
  }
  encoder.encode_header(&mut head, "content-type", "text/plain");
  let body: Vec<u8> = if status == "200" {
    match path.split('?').next().unwrap_or(path) {
      "/frag" => format!("GET {path}").into_bytes(),
      _ => body.to_vec(),
    }
  } else {
    Vec::new()
  };
  let flag = if body.is_empty() {
    FLAG_END_HEADER | FLAG_END_STREAM
  } else {
    FLAG_END_HEADER
  };
  write_frame(stream, FRAME_HEADER, flag, id, head.as_slice()).await;
  let mut off = 0usize;
  while off < body.len() {
    let take = PEER_FRAME_SIZE.min(body.len() - off);
    let last = off + take == body.len();
    let flag = if last { FLAG_END_STREAM } else { 0 };
    write_frame(stream, FRAME_DATA, flag, id, &body[off..off + take]).await;
    off += take;
  }
}

/// HTTP/2 peer that routes redirects and echoes a request body.
///
/// Connection and stream credit is returned as data arrives, so an upload that
/// crosses the initial window keeps flowing.
pub(super) async fn serve_h2_route<S: AsyncReadRent + AsyncWriteRent>(
  mut stream: S,
  frag: Rc<Cell<bool>>,
) {
  let got = read_raw(&mut stream, PREFACE.len()).await;
  assert_eq!(got.as_slice(), PREFACE);
  let mut decoder = HpackDecoder::new();
  let mut encoder = HpackEncoder::new();
  let (kind, flag, ..) = read_ok(&mut stream).await.expect("client settings");
  assert_eq!(kind, FRAME_SETTING);
  assert_eq!(flag & FLAG_ACK, 0);
  write_frame(&mut stream, FRAME_SETTING, 0, 0, &[]).await;
  write_frame(&mut stream, FRAME_SETTING, FLAG_ACK, 0, &[]).await;
  let mut pending: HashMap<u32, PendingReq> = HashMap::new();
  loop {
    let Ok((kind, flag, id, payload)) = read_ok(&mut stream).await else {
      return;
    };
    match kind {
      FRAME_SETTING => {
        if flag & FLAG_ACK == 0 {
          write_frame(&mut stream, FRAME_SETTING, FLAG_ACK, 0, &[]).await;
        }
      }
      FRAME_PING => {
        if flag & FLAG_ACK == 0 {
          write_frame(&mut stream, FRAME_PING, FLAG_ACK, 0, &payload).await;
        }
      }
      FRAME_HEADER => {
        let mut block = payload;
        let mut end_head = flag & FLAG_END_HEADER != 0;
        while !end_head {
          let (next_kind, next_flag, next_id, next) =
            read_ok(&mut stream).await.expect("continuation");
          assert_eq!(next_kind, FRAME_CONTINUATION);
          assert_eq!(next_id, id);
          block.extend_from_slice(&next);
          end_head = next_flag & FLAG_END_HEADER != 0;
        }
        let field_li = decoder
          .decode(&block, 1 << 20, usize::MAX)
          .expect("decode request head")
          .field_li;
        let path = field_li
          .iter()
          .find(|field| field.name.as_slice() == b":path")
          .map_or("/", |field| from_utf8(field.val.as_slice()).unwrap_or("/"))
          .to_owned();
        let has_cl = field_li
          .iter()
          .any(|field| field.name.as_slice() == b"content-length");
        if flag & FLAG_END_STREAM != 0 {
          let body = cl_body(&path, has_cl, &[]);
          h2_respond(&mut stream, &mut encoder, id, &path, &body, &frag).await;
        } else {
          pending.insert(id, (path, has_cl, Vec::new()));
        }
      }
      FRAME_DATA => {
        let end = flag & FLAG_END_STREAM != 0;
        let len = payload.len();
        if let Some((_, _, body)) = pending.get_mut(&id) {
          body.extend_from_slice(&payload);
        }
        if len > 0 {
          write_frame(
            &mut stream,
            FRAME_WINDOW_UPDATE,
            0,
            0,
            &(len as u32).to_be_bytes(),
          )
          .await;
          write_frame(
            &mut stream,
            FRAME_WINDOW_UPDATE,
            0,
            id,
            &(len as u32).to_be_bytes(),
          )
          .await;
        }
        if end {
          let (path, has_cl, body) = pending.remove(&id).unwrap_or_default();
          let body = cl_body(&path, has_cl, &body);
          h2_respond(&mut stream, &mut encoder, id, &path, &body, &frag).await;
        }
      }
      _ => {}
    }
  }
}

/// Accept loop of the routing HTTP/2 peer.
pub(super) async fn accept_h2_route(listener: TcpListener<MockDriver>, frag: Rc<Cell<bool>>) {
  loop {
    let Ok((stream, _peer)) = listener.accept().await else {
      return;
    };
    drop(spawn_local(serve_h2_route(stream, Rc::clone(&frag))));
  }
}

/// Builds a prior-knowledge HTTP/2 client over the mock driver.
pub(super) fn build_h2_client(driver: &Rc<MockDriver>) -> Rc<Client<MockDriver, MockDriver>> {
  Rc::new(
    ClientBuilder::new(Rc::clone(driver))
      .with_clock(Rc::clone(driver))
      .with_alpn(AlpnPolicy::H2PriorKnowledge)
      .with_max_redirect(5)
      .build()
      .expect("h2 client"),
  )
}
