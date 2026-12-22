//! Frame layout, padded body ranges and the short-read frame reader.

use core::{
  future::{Future, pending, ready},
  pin::pin,
  ptr,
  task::{Context, Waker},
  time::Duration,
};
use std::rc::Rc;

use hio_buf::LocalBuf;
use hio_exec::Executor;
use hio_h2::frame::{
  FLAG_END_HEADER, FLAG_PADDED, FRAME_DATA, FRAME_HEAD_LEN, FRAME_HEADER, Frame, FrameReader,
  MAX_FRAME_SIZE, MAX_FRAME_SIZE_LIMIT, body_range, frame_buf, read_frame, read_frame_bounded,
  valid_max_frame_size,
};
use hio_mock::MockDriver;
use hio_test_support::block_on;
use hio_trait::{AsyncReadRent, BufResult, DriverCfg, ErrorKind, IoBufMut};

/// Bytes one read-ahead window must hold: two maximum-sized frames with headers.
const READ_AHEAD: usize = 2 * (MAX_FRAME_SIZE + FRAME_HEAD_LEN);

/// Read side that hands out at most `chunk` bytes per call.
struct SliceReader {
  /// Whole encoded stream.
  data: Vec<u8>,
  /// Bytes already handed out.
  pos: usize,
  /// Largest chunk one `read` returns.
  chunk: usize,
  /// Writable capacity offered by every `read`, in call order.
  cap_li: Vec<usize>,
}

impl AsyncReadRent for SliceReader {
  fn read<'a, B: IoBufMut>(
    &'a mut self,
    mut buf: B,
  ) -> impl Future<Output = BufResult<usize, B>> + use<'a, B> {
    self.cap_li.push(buf.buf_cap());
    let want = buf
      .buf_cap()
      .min(self.chunk)
      .min(self.data.len() - self.pos);
    // SAFETY: `want` is at most the writable capacity, and the source bytes are
    // initialized for `want` bytes.
    unsafe {
      ptr::copy_nonoverlapping(self.data.as_ptr().add(self.pos), buf.buf_mut_ptr(), want);
      buf.set_len(want);
    }
    self.pos += want;
    ready((Ok(want), buf))
  }
}

/// Read side whose every call stays pending, counting how often it was asked.
struct PendingReader {
  /// Reads issued so far.
  reads: usize,
}

impl AsyncReadRent for PendingReader {
  fn read<'a, B: IoBufMut>(
    &'a mut self,
    _buf: B,
  ) -> impl Future<Output = BufResult<usize, B>> + use<'a, B> {
    self.reads += 1;
    pending()
  }
}

/// Hands out `first` bytes once, then stays pending forever.
struct StallAfter {
  /// Bytes the first read hands out.
  first: usize,
  /// Bytes handed out so far.
  sent: usize,
  /// Reads issued so far.
  reads: usize,
}

impl AsyncReadRent for StallAfter {
  fn read<'a, B: IoBufMut>(
    &'a mut self,
    mut buf: B,
  ) -> impl Future<Output = BufResult<usize, B>> + use<'a, B> {
    let want = (self.first - self.sent).min(buf.buf_cap());
    async move {
      // Count polls, not future construction: a read the caller drops before
      // polling it never touched the transport.
      self.reads += 1;
      if want == 0 {
        pending::<()>().await;
      }
      // The bytes only need to be a partial frame header; zeroes keep the
      // buffer initialized because the frame never completes.
      self.sent += want;
      // SAFETY: `want` is at most the writable capacity, and the bytes are
      // initialized before the length is published.
      unsafe {
        ptr::write_bytes(buf.buf_mut_ptr(), 0, want);
        buf.set_len(want);
      }
      (Ok(want), buf)
    }
  }
}

/// Builds a frame around `payload`.
fn frame(flag: u8, payload: &[u8]) -> Frame {
  Frame {
    kind: FRAME_HEADER,
    flag,
    id: 1,
    payload: LocalBuf::copy_from_slice(payload),
  }
}

#[test]
fn body_range_strips_padding_and_guards_underflow() {
  assert_eq!(body_range(&frame(0, b"abc")), Some(0..3));
  assert_eq!(body_range(&frame(0, b"")), Some(0..0));
  // One pad byte and no data: the pad length is len - 1.
  assert_eq!(body_range(&frame(FLAG_PADDED, &[0])), Some(1..1));
  assert_eq!(body_range(&frame(FLAG_PADDED, &[1, 0xAA])), Some(1..1));
  // A pad length equal to the payload length has no room for itself.
  assert_eq!(body_range(&frame(FLAG_PADDED, &[2, 0xAA])), None);
  assert_eq!(body_range(&frame(FLAG_PADDED, b"")), None);
}

#[test]
fn read_frame_reassembles_across_short_reads() {
  let payload = b"frame body";
  let bytes = frame_buf(FRAME_HEADER, FLAG_END_HEADER, 7, payload);
  let mut rx = SliceReader {
    data: bytes.as_slice().to_vec(),
    pos: 0,
    chunk: 2,
    cap_li: Vec::new(),
  };
  let mut fr = FrameReader::new();
  let got = block_on(read_frame(&mut rx, &mut fr))
    .expect("read")
    .expect("frame");
  assert_eq!(got.kind, FRAME_HEADER);
  assert_eq!(got.flag, FLAG_END_HEADER);
  assert_eq!(got.id, 7);
  assert_eq!(got.payload.as_slice(), payload);
  assert!(
    block_on(read_frame(&mut rx, &mut fr))
      .expect("eof read")
      .is_none()
  );
}

#[test]
fn read_frame_returns_every_queued_frame_then_eof() {
  let mut stream = frame_buf(FRAME_HEADER, 0, 1, b"one").as_slice().to_vec();
  stream.extend_from_slice(frame_buf(FRAME_HEADER, 0, 3, b"second").as_slice());
  let mut rx = SliceReader {
    data: stream,
    pos: 0,
    chunk: 3,
    cap_li: Vec::new(),
  };
  let mut fr = FrameReader::new();
  for (id, payload) in [(1u32, &b"one"[..]), (3, b"second")] {
    let got = block_on(read_frame(&mut rx, &mut fr))
      .expect("read")
      .expect("frame");
    assert_eq!(got.id, id);
    assert_eq!(got.payload.as_slice(), payload);
  }
  assert!(
    block_on(read_frame(&mut rx, &mut fr))
      .expect("eof read")
      .is_none()
  );
}

#[test]
fn dropping_a_pending_read_poisons_the_reader() {
  let mut rx = PendingReader { reads: 0 };
  let mut fr = FrameReader::new();
  {
    let mut fut = pin!(read_frame(&mut rx, &mut fr));
    let mut cx = Context::from_waker(Waker::noop());
    assert!(fut.as_mut().poll(&mut cx).is_pending());
  }
  let err = block_on(read_frame(&mut rx, &mut fr))
    .err()
    .expect("a cancelled reader stays unusable");
  assert_eq!(err.kind(), ErrorKind::ConnectionAborted);
  assert_eq!(rx.reads, 1);
}

#[test]
fn refill_restores_the_full_read_ahead_window() {
  // Payload making one frame exactly 100 bytes, so a 100-byte chunk short-reads
  // it as one frame per transport call.
  const SMALL_PAYLOAD: usize = 100 - FRAME_HEAD_LEN;
  // Frames consumed before the refill; the window then keeps `READ_AHEAD -
  // FRAMES * 100 = 4086` writable bytes, just under `MIN_READ`.
  const FRAMES: usize = 287;

  let mut stream = Vec::new();
  for id in 1..=FRAMES as u32 {
    stream.extend_from_slice(frame_buf(FRAME_HEADER, 0, id, &[0u8; SMALL_PAYLOAD]).as_slice());
  }
  stream.extend_from_slice(frame_buf(FRAME_HEADER, 0, 1, &[0u8; MAX_FRAME_SIZE]).as_slice());
  stream.extend_from_slice(frame_buf(FRAME_HEADER, 0, 3, &[0u8; MAX_FRAME_SIZE]).as_slice());
  let mut rx = SliceReader {
    data: stream,
    pos: 0,
    chunk: 100,
    cap_li: Vec::new(),
  };
  let mut fr = FrameReader::new();
  // Keeping every frame alive pins the shared block, so the refill must allocate
  // a fresh window instead of reclaiming the old one.
  let mut held = Vec::with_capacity(FRAMES);
  for _ in 0..FRAMES {
    held.push(
      block_on(read_frame(&mut rx, &mut fr))
        .expect("read")
        .expect("frame"),
    );
  }
  rx.chunk = usize::MAX;
  rx.cap_li.clear();
  let first = block_on(read_frame(&mut rx, &mut fr))
    .expect("read")
    .expect("frame");
  let second = block_on(read_frame(&mut rx, &mut fr))
    .expect("read")
    .expect("frame");
  assert_eq!((first.id, second.id), (1, 3));
  assert_eq!(
    rx.cap_li.len(),
    1,
    "both maximum frames must land in one read"
  );
  assert!(
    rx.cap_li[0] >= READ_AHEAD,
    "refill offered {} writable bytes, want at least {READ_AHEAD}",
    rx.cap_li[0]
  );
  assert_eq!(held.len(), FRAMES);
}

#[test]
fn max_head_timeout_reads_a_frame_without_panicking() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let payload = b"frame body";
    let mut rx = SliceReader {
      data: frame_buf(FRAME_HEADER, FLAG_END_HEADER, 7, payload)
        .as_slice()
        .to_vec(),
      pos: 0,
      chunk: 1,
      cap_li: Vec::new(),
    };
    let mut fr = FrameReader::new();
    // `Duration::MAX` must saturate instead of overflowing the deadline.
    let got = read_frame_bounded(&mut rx, &mut fr, Some(Duration::MAX))
      .await
      .expect("read")
      .expect("frame");
    assert_eq!(got.kind, FRAME_HEADER);
    assert_eq!(got.id, 7);
    assert_eq!(got.payload.as_slice(), payload);
  });
}

#[test]
fn head_timeout_expires_on_the_executor_clock() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let mut rx = StallAfter {
      first: 1,
      sent: 0,
      reads: 0,
    };
    let mut fr = FrameReader::new();
    let err = match read_frame_bounded(&mut rx, &mut fr, Some(Duration::from_millis(50))).await {
      Ok(_) => panic!("the budget must expire"),
      Err(err) => err,
    };
    assert_eq!(err.kind(), ErrorKind::TimedOut);
  });
}

#[test]
fn elapsed_head_budget_stops_before_the_next_read() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let mut rx = StallAfter {
      first: 1,
      sent: 0,
      reads: 0,
    };
    let mut fr = FrameReader::new();
    // A zero budget is already spent once the first byte arrived, so the
    // readable-prefix check must return before another transport read.
    let err = match read_frame_bounded(&mut rx, &mut fr, Some(Duration::ZERO)).await {
      Ok(_) => panic!("the budget is already spent"),
      Err(err) => err,
    };
    assert_eq!(err.kind(), ErrorKind::TimedOut);
    assert_eq!(rx.reads, 1, "no read may follow the elapsed budget");
  });
}

#[test]
fn max_frame_size_validates_rfc9113_bounds_and_caps_read_ahead() {
  const MAX_READ_AHEAD: usize = 64 * 1024;
  for bad in [
    0usize,
    1,
    MAX_FRAME_SIZE - 1,
    MAX_FRAME_SIZE_LIMIT + 1,
    usize::MAX,
  ] {
    assert!(!valid_max_frame_size(bad));
    assert_eq!(
      FrameReader::with_max_frame_size(bad)
        .err()
        .map(|e| e.kind()),
      Some(ErrorKind::InvalidInput)
    );
    let mut fr = FrameReader::new();
    assert_eq!(
      fr.set_max_frame_size(bad).err().map(|e| e.kind()),
      Some(ErrorKind::InvalidInput)
    );
    assert_eq!(fr.max_frame_size(), MAX_FRAME_SIZE);
  }
  assert_eq!(FrameReader::new().read_ahead(), READ_AHEAD);
  for size in [
    MAX_FRAME_SIZE,
    256 * 1024,
    1024 * 1024,
    MAX_FRAME_SIZE_LIMIT,
  ] {
    assert!(valid_max_frame_size(size));
    let fr = FrameReader::with_max_frame_size(size).expect("legal frame size");
    assert_eq!(fr.max_frame_size(), size);
    assert!(fr.read_ahead() <= MAX_READ_AHEAD);
  }
  assert_eq!(
    FrameReader::with_max_frame_size(256 * 1024)
      .expect("256 KiB")
      .read_ahead(),
    MAX_READ_AHEAD
  );
  assert_eq!(
    FrameReader::with_max_frame_size(MAX_FRAME_SIZE_LIMIT)
      .expect("16 MiB - 1")
      .read_ahead(),
    MAX_READ_AHEAD
  );
}

#[test]
fn read_frame_handles_256k_and_1m_payloads_and_rejects_oversize() {
  for size in [256 * 1024usize, 1024 * 1024] {
    let payload: Vec<u8> = (0..size).map(|i| (i & 0xff) as u8).collect();
    let encoded = frame_buf(FRAME_DATA, 0, 1, &payload);
    let mut rx = SliceReader {
      data: encoded.as_slice().to_vec(),
      pos: 0,
      chunk: 64 * 1024,
      cap_li: Vec::new(),
    };
    let mut fr = FrameReader::with_max_frame_size(size).expect("legal frame size");
    let got = block_on(read_frame(&mut rx, &mut fr))
      .expect("large frame read")
      .expect("large frame");
    assert_eq!(got.kind, FRAME_DATA);
    assert_eq!(got.id, 1);
    assert_eq!(got.payload.as_slice(), payload.as_slice());
    assert!(
      rx.cap_li[0] <= 64 * 1024,
      "initial read_ahead must stay bounded at 64 KiB, got {}",
      rx.cap_li[0]
    );
    assert!(
      block_on(read_frame(&mut rx, &mut fr))
        .expect("eof")
        .is_none()
    );
  }

  // A payload one byte above the reader's configured ceiling fails with InvalidData.
  let over = frame_buf(FRAME_DATA, 0, 1, &vec![0x5au8; 256 * 1024 + 1]);
  let mut rx = SliceReader {
    data: over.as_slice().to_vec(),
    pos: 0,
    chunk: usize::MAX,
    cap_li: Vec::new(),
  };
  let mut fr = FrameReader::with_max_frame_size(256 * 1024).expect("256 KiB");
  let err = block_on(read_frame(&mut rx, &mut fr))
    .err()
    .expect("oversize frame must fail");
  assert_eq!(err.kind(), ErrorKind::InvalidData);
}
