//! HPACK codec and HTTP/2 multiplexer behaviour of `hio_req`.
//!
//! The transport is an in-memory full-duplex pipe and the peer drives frames by
//! hand, so ordering, flow control and cancellation are observed on the wire.
//! Every test runs unchanged under Miri's strict provenance.

use core::{
  future::{Future, poll_fn},
  pin::{Pin, pin},
  slice::from_raw_parts,
  task::{Context, Poll, Waker},
};
use std::{
  cell::RefCell,
  collections::VecDeque,
  io::{Error, ErrorKind},
  iter::repeat_n,
  rc::Rc,
  time::Duration,
};

use hio_buf::{LocalBuf, LocalBufMut, ReadRentExt, WriteRentExt};
use hio_exec::{Executor, timeout};
use hio_h2::{
  frame::{CODE_PROTOCOL, PREFACE},
  hpack::{HpackDecoder, HpackEncoder, MAX_DYNAMIC_TABLE_SIZE},
};
use hio_mock::MockDriver;
use hio_req::{H2Conn, H2Io, HeaderRef, ReqError};
use hio_trait::{
  AsyncReadRent, AsyncReadRentVec, AsyncWriteRent, AsyncWriteRentVec, BufResult, DriverCfg, IoBuf,
  IoBufMut, IoError, IoResult, IoSliceRaw, IoVecBuf, IoVecBufMut,
};

/// Request pseudo-headers shared by every HTTP/2 test.
const REQ_HEAD: [HeaderRef<'static>; 4] = [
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
    val: "/",
  },
];

/// Frame type constants used by the peer side of the tests.
const FRAME_DATA: u8 = 0x0;
const FRAME_HEADER: u8 = 0x1;
const FRAME_PRIORITY: u8 = 0x2;
const FRAME_RST_STREAM: u8 = 0x3;
const FRAME_SETTING: u8 = 0x4;
const FRAME_PUSH_PROMISE: u8 = 0x5;
const FRAME_PING: u8 = 0x6;
const FRAME_GOAWAY: u8 = 0x7;
const FRAME_CONTINUATION: u8 = 0x9;
const FRAME_WINDOW_UPDATE: u8 = 0x8;

/// `END_STREAM` flag.
const FLAG_END_STREAM: u8 = 0x1;
/// `ACK` flag of `SETTINGS` and `PING`.
const FLAG_ACK: u8 = 0x1;
/// `END_HEADERS` flag.
const FLAG_END_HEADER: u8 = 0x4;
/// `PADDED` flag of `DATA` and `HEADERS`.
const FLAG_PADDED: u8 = 0x8;

/// `SETTINGS_ENABLE_PUSH` identifier.
const SETTING_ENABLE_PUSH: u16 = 0x2;
/// `SETTINGS_MAX_CONCURRENT_STREAMS` identifier.
const SETTING_MAX_STREAM: u16 = 0x3;
/// `SETTINGS_MAX_HEADER_LIST_SIZE` identifier.
const SETTING_MAX_HEAD: u16 = 0x6;

/// Encodes one `SETTINGS` pair into a six-byte payload.
fn setting_pair(key: u16, val: u32) -> [u8; 6] {
  let mut out = [0u8; 6];
  out[..2].copy_from_slice(&key.to_be_bytes());
  out[2..].copy_from_slice(&val.to_be_bytes());
  out
}

/// Runs `fut` on a mock-driven executor.
fn run<F: Future>(fut: F) -> F::Output {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let exec = Executor::new(driver);
  exec.block_on(fut)
}

/// Yields the root future once so the executor can drive its spawned tasks.
///
/// `hio_exec::yield_now` is a no-op for the root future, which is polled with
/// the root waker rather than a task header, so the tests use a pump that wakes
/// the root explicitly and reports `Pending` exactly once.
async fn pump() {
  struct PumpOnce {
    done: bool,
  }
  impl Future for PumpOnce {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
      if self.done {
        return Poll::Ready(());
      }
      self.done = true;
      cx.waker().wake_by_ref();
      Poll::Pending
    }
  }
  PumpOnce { done: false }.await;
}

#[test]
fn hpack_round_trips_with_dynamic_indexing() {
  let header_li: [(&str, &str); 4] = [
    (":method", "GET"),
    (":scheme", "https"),
    ("user-agent", "hio/0.1"),
    ("x-trace", "abc"),
  ];
  let mut encoder = HpackEncoder::new();
  let mut decoder = HpackDecoder::new();
  for round in 0..2 {
    let mut block = LocalBufMut::new();
    for &(name, val) in &header_li {
      encoder.encode_header(&mut block, name, val);
    }
    let block = block.freeze();
    let field_li = decoder
      .decode(block.as_slice(), 4096, usize::MAX)
      .expect("decode")
      .field_li;
    assert_eq!(field_li.len(), header_li.len(), "round {round}");
    for (field, &(name, val)) in field_li.iter().zip(header_li.iter()) {
      assert_eq!(field.name.as_slice(), name.as_bytes());
      assert_eq!(field.val.as_slice(), val.as_bytes());
    }
  }
  // Only the two non-static fields are indexed; the pseudo-headers match the
  // static table exactly.
  assert_eq!(encoder.dynamic_entry_cnt(), 2);
  assert!(decoder.dynamic_size() <= MAX_DYNAMIC_TABLE_SIZE);
}

// ---------------------------------------------------------------------------
// In-memory full-duplex transport
// ---------------------------------------------------------------------------

/// Pipe shared by the client end and the peer end.
struct Pipe {
  /// `buf[side]` holds the bytes readable by `side`.
  buf: [VecDeque<u8>; 2],
  /// `closed[side]` is set once `side` shut its write direction.
  closed: [bool; 2],
  /// Reader waker of every side.
  waker: [Option<Waker>; 2],
}

impl Pipe {
  /// Creates an open pipe.
  const fn new() -> Self {
    Self {
      buf: [VecDeque::new(), VecDeque::new()],
      closed: [false, false],
      waker: [None, None],
    }
  }
}

/// One end of the in-memory pipe.
#[derive(Clone)]
struct End {
  /// Shared pipe.
  pipe: Rc<RefCell<Pipe>>,
  /// Side index of this end.
  side: usize,
}

impl End {
  /// Builds one end over `pipe`.
  fn new(pipe: &Rc<RefCell<Pipe>>, side: usize) -> Self {
    Self {
      pipe: Rc::clone(pipe),
      side,
    }
  }
}

impl H2Io for End {
  type Rx = Self;
  type Tx = Self;

  fn into_half(self) -> (Self, Self) {
    (self.clone(), self)
  }
}

impl AsyncReadRent for End {
  async fn read<B: IoBufMut>(&mut self, mut buf: B) -> BufResult<usize, B> {
    let side = self.side;
    let pipe = Rc::clone(&self.pipe);
    let res = poll_fn(|cx| {
      let mut state = pipe.borrow_mut();
      let queue = &mut state.buf[side];
      if !queue.is_empty() {
        let cnt = queue.len().min(buf.buf_cap());
        if cnt == 0 {
          return Poll::Ready(Ok(0));
        }
        // SAFETY: the loop below initializes exactly the first `cnt` bytes,
        // which `set_len` publishes.
        let slot_li = unsafe { buf.as_uninit() };
        for (idx, byte) in queue.drain(..cnt).enumerate() {
          slot_li[idx].write(byte);
        }
        // SAFETY: the loop above initialized exactly the first `cnt` bytes.
        unsafe { buf.set_len(cnt) };
        return Poll::Ready(Ok(cnt));
      }
      if state.closed[1 - side] {
        return Poll::Ready(Ok(0));
      }
      state.waker[side] = Some(cx.waker().clone());
      Poll::Pending
    })
    .await;
    (res, buf)
  }
}

impl AsyncReadRentVec for End {
  async fn read_vec<B: IoVecBufMut>(&mut self, buf: B) -> BufResult<usize, B> {
    (Err(unsupported()), buf)
  }
}

impl AsyncWriteRent for End {
  async fn write<B: IoBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    let peer = 1 - self.side;
    let mut state = self.pipe.borrow_mut();
    if state.closed[peer] {
      return (Err(broken()), buf);
    }
    state.buf[peer].extend(buf.as_init().iter().copied());
    let waker = state.waker[peer].take();
    drop(state);
    if let Some(waker) = waker {
      waker.wake();
    }
    (Ok(buf.buf_len()), buf)
  }

  async fn flush(&mut self) -> IoResult<()> {
    Ok(())
  }

  async fn shutdown(&mut self) -> IoResult<()> {
    let peer = 1 - self.side;
    let mut state = self.pipe.borrow_mut();
    state.closed[self.side] = true;
    let waker = state.waker[peer].take();
    drop(state);
    if let Some(waker) = waker {
      waker.wake();
    }
    Ok(())
  }
}

impl AsyncWriteRentVec for End {
  async fn write_vec<B: IoVecBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    let peer = 1 - self.side;
    let mut entry_li = [IoSliceRaw::EMPTY; 4];
    let (raw, cnt) = buf.into_raw_vec(&mut entry_li);
    let mut state = self.pipe.borrow_mut();
    if state.closed[peer] {
      // SAFETY: `raw` was just produced by `into_raw_vec` on `buf` and is
      // rebuilt exactly once here, so no other owner exists.
      return (Err(broken()), unsafe { B::from_raw(raw) });
    }
    let mut total = 0usize;
    for entry in &entry_li[..cnt] {
      if entry.len == 0 {
        continue;
      }
      // SAFETY: the entry came from `IoBuf::into_raw` on a live element whose
      // owner token is `raw`, so it covers `entry.len` readable bytes.
      let part = unsafe { from_raw_parts(entry.ptr, entry.len) };
      state.buf[peer].extend(part.iter().copied());
      total += entry.len;
    }
    let waker = state.waker[peer].take();
    drop(state);
    if let Some(waker) = waker {
      waker.wake();
    }
    // SAFETY: `raw` came from `into_raw_vec` and has not been restored.
    (Ok(total), unsafe { B::from_raw(raw) })
  }
}

/// Error for an unsupported scatter/gather operation.
fn unsupported() -> IoError {
  IoError::from(Error::new(
    ErrorKind::Unsupported,
    "scatter/gather is unsupported",
  ))
}

/// Error for a write to a closed peer.
fn broken() -> IoError {
  IoError::from(Error::new(ErrorKind::BrokenPipe, "peer closed the pipe"))
}

// ---------------------------------------------------------------------------
// Peer-side frame helpers
// ---------------------------------------------------------------------------

/// One frame parsed by the test peer.
struct PeerFrame {
  kind: u8,
  flag: u8,
  id: u32,
  payload: Vec<u8>,
}

/// Reads exactly `len` bytes from `io`.
async fn read_raw(io: &mut End, len: usize) -> Vec<u8> {
  let buf = LocalBufMut::with_cap(len);
  let (res, buf) = io.read_exact(buf).await;
  res.expect("peer read");
  buf.as_slice().to_vec()
}

/// Writes one buffer in full.
async fn write_raw(io: &mut End, buf: LocalBuf) {
  let (res, _) = io.write_all(buf).await;
  res.expect("peer write");
}

/// Reads one frame.
async fn read_peer_frame(io: &mut End) -> PeerFrame {
  let head = read_raw(io, 9).await;
  let len = (usize::from(head[0]) << 16) | (usize::from(head[1]) << 8) | usize::from(head[2]);
  let kind = head[3];
  let flag = head[4];
  let id = u32::from_be_bytes([head[5], head[6], head[7], head[8]]) & 0x7fff_ffff;
  let payload = read_raw(io, len).await;
  PeerFrame {
    kind,
    flag,
    id,
    payload,
  }
}

/// Reads one big-endian 32-bit value from a four-byte slice.
fn read_be_u32(raw: &[u8]) -> u32 {
  u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]])
}

/// Reads frames until one of `kind` arrives.
async fn read_kind(io: &mut End, kind: u8) -> PeerFrame {
  loop {
    let frame = read_peer_frame(io).await;
    if frame.kind == kind {
      return frame;
    }
  }
}

/// Sends one frame.
async fn send_peer_frame(io: &mut End, kind: u8, flag: u8, id: u32, payload: &[u8]) {
  let mut dst = LocalBufMut::with_cap(9 + payload.len());
  let len = payload.len();
  dst.put_u8((len >> 16) as u8);
  dst.put_u8((len >> 8) as u8);
  dst.put_u8(len as u8);
  dst.put_u8(kind);
  dst.put_u8(flag);
  dst.put_slice(&(id & 0x7fff_ffff).to_be_bytes());
  dst.put_slice(payload);
  write_raw(io, dst.freeze()).await;
}

/// Reads the client preface and settings, then completes the settings exchange.
async fn handshake(io: &mut End) -> Vec<(u16, u32)> {
  let preface = read_raw(io, PREFACE.len()).await;
  assert_eq!(preface.as_slice(), PREFACE);
  let frame = read_peer_frame(io).await;
  assert_eq!(frame.kind, FRAME_SETTING);
  assert_eq!(frame.flag & FLAG_ACK, 0);
  let mut setting_li = Vec::new();
  for pair in frame.payload.as_chunks::<6>().0 {
    let key = u16::from_be_bytes([pair[0], pair[1]]);
    let val = u32::from_be_bytes([pair[2], pair[3], pair[4], pair[5]]);
    setting_li.push((key, val));
  }
  send_peer_frame(io, FRAME_SETTING, 0, 0, &[]).await;
  send_peer_frame(io, FRAME_SETTING, FLAG_ACK, 0, &[]).await;
  let ack = read_peer_frame(io).await;
  assert_eq!(ack.kind, FRAME_SETTING);
  assert_eq!(ack.flag & FLAG_ACK, FLAG_ACK);
  setting_li
}

/// Encodes a response head into a header block.
fn response_block(encoder: &mut HpackEncoder, status: &str) -> LocalBuf {
  let mut block = LocalBufMut::new();
  encoder.encode_header(&mut block, ":status", status);
  encoder.encode_header(&mut block, "content-type", "text/plain");
  block.freeze()
}

// ---------------------------------------------------------------------------
// HTTP/2 multiplexer
// ---------------------------------------------------------------------------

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

/// Reads one HPACK integer with a five-bit prefix, returning it and its length.
fn read_size_update(raw: &[u8]) -> (usize, usize) {
  let mask = 0x1f_usize;
  let mut val = usize::from(raw[0]) & mask;
  if val < mask {
    return (val, 1);
  }
  let mut shift = 0;
  let mut pos = 1;
  loop {
    let byte = raw[pos];
    val += usize::from(byte & 0x7f) << shift;
    pos += 1;
    if byte & 0x80 == 0 {
      return (val, pos);
    }
    shift += 7;
  }
}

#[test]
fn size_update_signals_the_smallest_ceiling_first() {
  let mut encoder = HpackEncoder::new();
  encoder.set_max_size(2048);
  encoder.set_max_size(1024);
  encoder.set_max_size(4096);
  let block = encoder.encode_header_buf("x-trace", "abc");
  let raw = block.as_slice();
  let (first, used) = read_size_update(raw);
  assert_eq!(first, 1024, "the smallest pending ceiling comes first");
  let (second, _) = read_size_update(&raw[used..]);
  assert_eq!(second, 4096, "the target ceiling follows the minimum");

  let mut decoder = HpackDecoder::new();
  let field_li = decoder
    .decode(raw, 1024, usize::MAX)
    .expect("decode")
    .field_li;
  assert_eq!(field_li.len(), 1);
  assert_eq!(field_li[0].val.as_slice(), b"abc");
  assert_eq!(decoder.dynamic_entry_cnt(), 1);
}

#[test]
fn size_update_keeps_shrink_minimum_across_growth() {
  let mut encoder = HpackEncoder::new();
  // The encoder starts at the 4 KB default, so the first update carries no
  // earlier minimum. The shrink to 1024 must still be announced before the
  // growth back to 2048, or the peer would keep evicting at the old ceiling.
  encoder.set_max_size(1024);
  encoder.set_max_size(2048);
  let block = encoder.encode_header_buf("x-trace", "abc");
  let raw = block.as_slice();
  let (first, used) = read_size_update(raw);
  assert_eq!(
    first, 1024,
    "the shrink must be announced before the growth"
  );
  let (second, _) = read_size_update(&raw[used..]);
  assert_eq!(second, 2048, "the final ceiling follows the minimum");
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

// ---------------------------------------------------------------------------
// Response body framing
// ---------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------
// Peer protocol violation regression
// ---------------------------------------------------------------------------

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
