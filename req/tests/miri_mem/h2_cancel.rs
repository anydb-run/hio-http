//! In-memory HTTP/2 stream cancellation audit.

use std::{
  cell::RefCell,
  collections::VecDeque,
  future::{Future, poll_fn},
  pin::{Pin, pin},
  rc::Rc,
  slice::from_raw_parts,
  task::{Context, Poll, Waker},
};

use hio_buf::{LocalBuf, LocalBufMut, ReadRentExt, WriteRentExt};
use hio_exec::{Executor, spawn_local};
use hio_h2::frame::{CODE_CANCEL, PREFACE};
use hio_mock::MockDriver;
use hio_req::{H2Conn, HeaderRef};
use hio_trait::{
  AsyncReadRent, AsyncReadRentVec, AsyncWriteRent, AsyncWriteRentVec, BufResult, DriverCfg,
  ErrorKind as TraitErrorKind, IoBuf, IoBufMut, IoError, IoResult, IoSliceRaw, IoVecBuf,
  IoVecBufMut,
};

/// Stream count of the HTTP/2 cancellation test.
const H2_STREAM_CNT: usize = 100;

/// Body size that exceeds the initial HTTP/2 flow-control window.
const H2_BODY_LEN: usize = 66 * 1024;

/// Request pseudo-headers used by the HTTP/2 cancellation streams.
const H2_HEAD: [HeaderRef<'static>; 4] = [
  HeaderRef {
    name: ":method",
    val: "GET",
  },
  HeaderRef {
    name: ":scheme",
    val: "http",
  },
  HeaderRef {
    name: ":authority",
    val: "example.test",
  },
  HeaderRef {
    name: ":path",
    val: "/",
  },
];

/// Full-duplex pipe shared by the client and the peer.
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
      return (Err(TraitErrorKind::BrokenPipe.into()), unsafe {
        B::from_raw(raw)
      });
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

/// Error for an unsupported scatter/gather call.
fn unsupported() -> IoError {
  IoError::new(TraitErrorKind::Unsupported)
}

/// Error for a write to a closed peer.
fn broken() -> IoError {
  IoError::new(TraitErrorKind::BrokenPipe)
}

/// Reads exactly `len` bytes from one pipe end.
async fn read_raw(io: &mut End, len: usize) -> Vec<u8> {
  let buf = LocalBufMut::with_cap(len);
  let (res, buf) = io.read_exact(buf).await;
  res.expect("peer read");
  buf.as_slice()[..len].to_vec()
}

/// Writes one frame into the pipe.
async fn write_frame(io: &mut End, kind: u8, flag: u8, id: u32, payload: &[u8]) {
  let mut dst = LocalBufMut::with_cap(9 + payload.len());
  let len = payload.len();
  dst.put_u8((len >> 16) as u8);
  dst.put_u8((len >> 8) as u8);
  dst.put_u8(len as u8);
  dst.put_u8(kind);
  dst.put_u8(flag);
  dst.put_slice(&(id & 0x7fff_ffff).to_be_bytes());
  dst.put_slice(payload);
  let (res, _) = io.write_all(dst.freeze()).await;
  res.expect("peer write");
}

/// Reads one frame, returning `None` on a clean end of input.
async fn read_frame(io: &mut End) -> Option<(u8, u8, u32, Vec<u8>)> {
  let head = {
    let buf = LocalBufMut::with_cap(9);
    let (res, buf) = io.read_exact(buf).await;
    if res.is_err() {
      return None;
    }
    buf.as_slice()[..9].to_vec()
  };
  let len = (usize::from(head[0]) << 16) | (usize::from(head[1]) << 8) | usize::from(head[2]);
  let kind = head[3];
  let flag = head[4];
  let id = u32::from_be_bytes([head[5], head[6], head[7], head[8]]) & 0x7fff_ffff;
  let payload = read_raw(io, len).await;
  Some((kind, flag, id, payload))
}

/// Peer that finishes the settings exchange and counts cancels.
async fn count_cancel(mut peer: End, target: usize) -> usize {
  let preface = read_raw(&mut peer, PREFACE.len()).await;
  assert_eq!(preface.as_slice(), PREFACE);
  let Some((kind, ..)) = read_frame(&mut peer).await else {
    return 0;
  };
  assert_eq!(kind, 0x4, "client settings");
  write_frame(&mut peer, 0x4, 0, 0, &[]).await;
  write_frame(&mut peer, 0x4, 0x1, 0, &[]).await;
  let mut cancel_cnt = 0usize;
  while let Some((kind, _, _, payload)) = read_frame(&mut peer).await {
    if kind == 0x3
      && payload.len() == 4
      && u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]) == CODE_CANCEL
    {
      cancel_cnt += 1;
      if cancel_cnt == target {
        break;
      }
    }
  }
  cancel_cnt
}

/// Polls one future once with a no-op waker.
fn poll_once<F: Future>(fut: Pin<&mut F>) -> Poll<F::Output> {
  let mut cx = Context::from_waker(Waker::noop());
  fut.poll(&mut cx)
}

#[test]
fn hundred_h2_stream_cancels_without_leaking() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let exec = Executor::with_driver_clock(driver);
  exec.block_on(async {
    let pipe = Rc::new(RefCell::new(Pipe::new()));
    let client_io = (End::new(&pipe, 0), End::new(&pipe, 0));
    let peer_io = End::new(&pipe, 1);
    let conn = H2Conn::new(client_io).expect("h2 connection");
    let peer = spawn_local(count_cancel(peer_io, H2_STREAM_CNT));

    let big = LocalBuf::copy_from_slice(&vec![7u8; H2_BODY_LEN]);
    let mut keep_li = Vec::new();
    for idx in 0..H2_STREAM_CNT {
      // One stream blocks on the connection window, forty are dropped right
      // after HEADERS, and the rest are dropped after their END_STREAM.
      match idx {
        0 => {
          let mut stream = conn
            .start_request(&H2_HEAD, false)
            .await
            .expect("start stream");
          {
            let mut send = pin!(stream.send_data(big.clone(), true));
            let _ = poll_once(send.as_mut());
          }
          drop(stream);
        }
        1..=40 => {
          let stream = conn
            .start_request(&H2_HEAD, false)
            .await
            .expect("start stream");
          drop(stream);
        }
        _ => {
          let stream = conn
            .start_request(&H2_HEAD, true)
            .await
            .expect("start stream");
          keep_li.push(stream);
        }
      }
    }
    drop(keep_li);
    assert_eq!(conn.active_cnt(), 0, "every stream left the map");

    let cancel_cnt = peer.await.expect("peer task");
    assert_eq!(
      cancel_cnt, H2_STREAM_CNT,
      "every dropped stream sent CANCEL"
    );
    drop(conn);
    // Give the executor a turn to drop the aborted reader task and its lease.
    for _ in 0..4 {
      let noop = spawn_local(async {});
      noop.await.expect("noop task");
    }
  });
}
