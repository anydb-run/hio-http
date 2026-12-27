use core::{
  future::{Future, poll_fn},
  pin::Pin,
  slice::from_raw_parts,
  task::{Context, Poll, Waker},
};
use std::{
  cell::RefCell,
  collections::VecDeque,
  io::{Error, ErrorKind},
  rc::Rc,
};

use hio_buf::{LocalBuf, LocalBufMut, ReadRentExt, WriteRentExt};
use hio_exec::Executor;
use hio_h2::{frame::PREFACE, hpack::HpackEncoder};
use hio_mock::MockDriver;
use hio_req::{H2Io, HeaderRef};
use hio_trait::{
  AsyncReadRent, AsyncReadRentVec, AsyncWriteRent, AsyncWriteRentVec, BufResult, DriverCfg, IoBuf,
  IoBufMut, IoError, IoResult, IoSliceRaw, IoVecBuf, IoVecBufMut,
};

/// Request pseudo-headers shared by every HTTP/2 test.
pub(super) const REQ_HEAD: [HeaderRef<'static>; 4] = [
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
pub(super) const FRAME_DATA: u8 = 0x0;
pub(super) const FRAME_HEADER: u8 = 0x1;
pub(super) const FRAME_PRIORITY: u8 = 0x2;
pub(super) const FRAME_RST_STREAM: u8 = 0x3;
pub(super) const FRAME_SETTING: u8 = 0x4;
pub(super) const FRAME_PUSH_PROMISE: u8 = 0x5;
pub(super) const FRAME_PING: u8 = 0x6;
pub(super) const FRAME_GOAWAY: u8 = 0x7;
pub(super) const FRAME_CONTINUATION: u8 = 0x9;
pub(super) const FRAME_WINDOW_UPDATE: u8 = 0x8;

/// `END_STREAM` flag.
pub(super) const FLAG_END_STREAM: u8 = 0x1;
/// `ACK` flag of `SETTINGS` and `PING`.
pub(super) const FLAG_ACK: u8 = 0x1;
/// `END_HEADERS` flag.
pub(super) const FLAG_END_HEADER: u8 = 0x4;
/// `PADDED` flag of `DATA` and `HEADERS`.
pub(super) const FLAG_PADDED: u8 = 0x8;

/// `SETTINGS_ENABLE_PUSH` identifier.
pub(super) const SETTING_ENABLE_PUSH: u16 = 0x2;
/// `SETTINGS_MAX_CONCURRENT_STREAMS` identifier.
pub(super) const SETTING_MAX_STREAM: u16 = 0x3;
/// `SETTINGS_MAX_HEADER_LIST_SIZE` identifier.
pub(super) const SETTING_MAX_HEAD: u16 = 0x6;

/// Encodes one `SETTINGS` pair into a six-byte payload.
pub(super) fn setting_pair(key: u16, val: u32) -> [u8; 6] {
  let mut out = [0u8; 6];
  out[..2].copy_from_slice(&key.to_be_bytes());
  out[2..].copy_from_slice(&val.to_be_bytes());
  out
}

/// Runs `fut` on a mock-driven executor.
pub(super) fn run<F: Future>(fut: F) -> F::Output {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let exec = Executor::new(driver);
  exec.block_on(fut)
}

/// Yields the root future once so the executor can drive its spawned tasks.
///
/// `hio_exec::yield_now` is a no-op for the root future, which is polled with
/// the root waker rather than a task header, so the tests use a pump that wakes
/// the root explicitly and reports `Pending` exactly once.
pub(super) async fn pump() {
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
/// Pipe shared by the client end and the peer end.
pub(super) struct Pipe {
  /// `buf[side]` holds the bytes readable by `side`.
  buf: [VecDeque<u8>; 2],
  /// `closed[side]` is set once `side` shut its write direction.
  closed: [bool; 2],
  /// Reader waker of every side.
  waker: [Option<Waker>; 2],
}

impl Pipe {
  /// Creates an open pipe.
  pub(super) const fn new() -> Self {
    Self {
      buf: [VecDeque::new(), VecDeque::new()],
      closed: [false, false],
      waker: [None, None],
    }
  }
}

/// One end of the in-memory pipe.
#[derive(Clone)]
pub(super) struct End {
  /// Shared pipe.
  pipe: Rc<RefCell<Pipe>>,
  /// Side index of this end.
  side: usize,
}

impl End {
  /// Builds one end over `pipe`.
  pub(super) fn new(pipe: &Rc<RefCell<Pipe>>, side: usize) -> Self {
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
pub(super) fn unsupported() -> IoError {
  IoError::from(Error::new(
    ErrorKind::Unsupported,
    "scatter/gather is unsupported",
  ))
}

/// Error for a write to a closed peer.
pub(super) fn broken() -> IoError {
  IoError::from(Error::new(ErrorKind::BrokenPipe, "peer closed the pipe"))
}
/// One frame parsed by the test peer.
pub(super) struct PeerFrame {
  pub(super) kind: u8,
  pub(super) flag: u8,
  pub(super) id: u32,
  pub(super) payload: Vec<u8>,
}

/// Reads exactly `len` bytes from `io`.
pub(super) async fn read_raw(io: &mut End, len: usize) -> Vec<u8> {
  let buf = LocalBufMut::with_cap(len);
  let (res, buf) = io.read_exact(buf).await;
  res.expect("peer read");
  buf.as_slice().to_vec()
}

/// Writes one buffer in full.
pub(super) async fn write_raw(io: &mut End, buf: LocalBuf) {
  let (res, _) = io.write_all(buf).await;
  res.expect("peer write");
}

/// Reads one frame.
pub(super) async fn read_peer_frame(io: &mut End) -> PeerFrame {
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
pub(super) fn read_be_u32(raw: &[u8]) -> u32 {
  u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]])
}

/// Reads frames until one of `kind` arrives.
pub(super) async fn read_kind(io: &mut End, kind: u8) -> PeerFrame {
  loop {
    let frame = read_peer_frame(io).await;
    if frame.kind == kind {
      return frame;
    }
  }
}

/// Sends one frame.
pub(super) async fn send_peer_frame(io: &mut End, kind: u8, flag: u8, id: u32, payload: &[u8]) {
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
pub(super) async fn handshake(io: &mut End) -> Vec<(u16, u32)> {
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
pub(super) fn response_block(encoder: &mut HpackEncoder, status: &str) -> LocalBuf {
  let mut block = LocalBufMut::new();
  encoder.encode_header(&mut block, ":status", status);
  encoder.encode_header(&mut block, "content-type", "text/plain");
  block.freeze()
}
