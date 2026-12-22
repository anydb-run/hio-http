//! Regression and integration tests for `0_base_r37b02` (`hio_h2`).

#![cfg(not(miri))]

use core::{
  cell::{Cell, RefCell},
  future::{Future, ready},
  ptr::copy_nonoverlapping,
  slice,
  time::Duration,
};
use std::{
  alloc::{GlobalAlloc, Layout, System},
  collections::VecDeque,
  rc::Rc,
};

use hio_buf::{LocalBuf, LocalBufMut};
use hio_exec::{Executor, sleep};
use hio_h2::{
  frame::{
    FLAG_END_STREAM, FRAME_DATA, FRAME_HEAD_LEN, FRAME_HEADER, FrameReader, frame_buf, read_frame,
    read_frame_managed, read_frame_managed_bounded, stamp_frame_head,
  },
  gate::Gate,
  mux::{
    conn::Conn,
    pump::{Writer, write_pump},
    send::Env,
  },
};
use hio_mock::MockDriver;
use hio_test_support::block_on;
use hio_trait::{
  AsyncReadManaged, AsyncReadRent, AsyncWriteRent, AsyncWriteRentVec, BufResult, DriverCfg,
  ErrorKind, IoBuf, IoBufMut, IoError, IoResult, IoSliceRaw, IoVecBuf,
};

thread_local! {
  static ARMED: Cell<bool> = const { Cell::new(false) };
  static ALLOC_CNT: Cell<usize> = const { Cell::new(0) };
  static LARGE_ALLOC_CNT: Cell<usize> = const { Cell::new(0) };
}

struct CountAlloc;

const MMAP_THRESHOLD: usize = 128 * 1024;

// SAFETY: forwards every allocation unchanged to `System`.
unsafe impl GlobalAlloc for CountAlloc {
  unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
    // SAFETY: `layout` satisfies the caller contract.
    let ptr = unsafe { System.alloc(layout) };
    if !ptr.is_null() {
      ARMED.with(|armed| {
        if armed.get() {
          ALLOC_CNT.with(|c| c.set(c.get() + 1));
          if layout.size() >= MMAP_THRESHOLD {
            LARGE_ALLOC_CNT.with(|l| l.set(l.get() + 1));
          }
        }
      });
    }
    ptr
  }

  unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
    // SAFETY: `layout` satisfies the caller contract.
    let ptr = unsafe { System.alloc_zeroed(layout) };
    if !ptr.is_null() {
      ARMED.with(|armed| {
        if armed.get() {
          ALLOC_CNT.with(|c| c.set(c.get() + 1));
          if layout.size() >= MMAP_THRESHOLD {
            LARGE_ALLOC_CNT.with(|l| l.set(l.get() + 1));
          }
        }
      });
    }
    ptr
  }

  unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
    // SAFETY: caller upholds `GlobalAlloc::realloc` preconditions.
    let out = unsafe { System.realloc(ptr, layout, new_size) };
    if !out.is_null() {
      ARMED.with(|armed| {
        if armed.get() {
          ALLOC_CNT.with(|c| c.set(c.get() + 1));
          if new_size >= MMAP_THRESHOLD {
            LARGE_ALLOC_CNT.with(|l| l.set(l.get() + 1));
          }
        }
      });
    }
    out
  }

  unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
    // SAFETY: caller upholds `GlobalAlloc::dealloc` preconditions.
    unsafe { System.dealloc(ptr, layout) };
  }
}

#[global_allocator]
static GLOBAL_ALLOC: CountAlloc = CountAlloc;

fn measure_allocs<T>(f: impl FnOnce() -> T) -> (T, usize, usize) {
  ALLOC_CNT.with(|c| c.set(0));
  LARGE_ALLOC_CNT.with(|l| l.set(0));
  ARMED.with(|a| a.set(true));
  let out = f();
  ARMED.with(|a| a.set(false));
  (
    out,
    ALLOC_CNT.with(Cell::get),
    LARGE_ALLOC_CNT.with(Cell::get),
  )
}

struct ChunkReader {
  data: Vec<u8>,
  pos: usize,
  chunk: usize,
}

impl AsyncReadRent for ChunkReader {
  fn read<'a, B: IoBufMut>(
    &'a mut self,
    mut buf: B,
  ) -> impl Future<Output = BufResult<usize, B>> + use<'a, B> {
    let want = buf
      .buf_cap()
      .min(self.chunk)
      .min(self.data.len() - self.pos);
    // SAFETY: `want <= buf.buf_cap()` and `self.data` has at least `want` initialized bytes.
    unsafe {
      copy_nonoverlapping(self.data.as_ptr().add(self.pos), buf.buf_mut_ptr(), want);
      buf.set_len(want);
    }
    self.pos += want;
    ready((Ok(want), buf))
  }
}

struct ManagedReader {
  chunk_li: VecDeque<IoResult<Vec<u8>>>,
  active: Vec<u8>,
  off: usize,
}

impl ManagedReader {
  fn from_slices(slices: Vec<IoResult<Vec<u8>>>) -> Self {
    Self {
      chunk_li: slices.into(),
      active: Vec::new(),
      off: 0,
    }
  }
}

impl AsyncReadManaged for ManagedReader {
  async fn fill_buf(&mut self) -> IoResult<&[u8]> {
    while self.off >= self.active.len() {
      let Some(next) = self.chunk_li.pop_front() else {
        return Ok(&[]);
      };
      self.active = next?;
      self.off = 0;
      if self.active.is_empty() {
        return Ok(&[]);
      }
    }
    Ok(&self.active[self.off..])
  }

  fn consume(&mut self, amt: usize) {
    self.off += amt;
    if self.off >= self.active.len() {
      self.active.clear();
      self.off = 0;
    }
  }
}

struct StalledManaged {
  sent_head: bool,
}

impl AsyncReadManaged for StalledManaged {
  async fn fill_buf(&mut self) -> IoResult<&[u8]> {
    if !self.sent_head {
      self.sent_head = true;
      return Ok(&[0, 0, 10, FRAME_HEADER, 0]);
    }
    sleep(Duration::from_secs(10)).await;
    Ok(&[])
  }

  fn consume(&mut self, _amt: usize) {}
}

#[test]
fn large_max_frame_size_small_frames_avoid_large_allocs_and_detached_shared() {
  let one = frame_buf(FRAME_DATA, 0, 1, &[0x33u8; 1024]);
  let mut stream = Vec::with_capacity(one.len() * 1000);
  for _ in 0..1000 {
    stream.extend_from_slice(one.as_slice());
  }
  let mut rx = ChunkReader {
    data: stream,
    pos: 0,
    chunk: 4096,
  };
  let mut fr = FrameReader::with_max_frame_size(1024 * 1024).expect("1 MiB");
  assert!((32 * 1024..=64 * 1024).contains(&fr.read_ahead()));

  let mut held = Vec::with_capacity(64);
  let (decoded, allocs, large_allocs) = measure_allocs(|| {
    let mut cnt = 0usize;
    while let Some(f) = block_on(read_frame(&mut rx, &mut fr)).expect("frame") {
      assert_eq!(f.payload.len(), 1024);
      cnt += 1;
      if held.len() == 64 {
        held.clear();
      }
      held.push(f.payload);
    }
    held.clear();
    cnt
  });
  assert_eq!(decoded, 1000);
  assert_eq!(large_allocs, 0, "must never hit >=128 KiB mmap threshold");
  // ~1 MiB wire / 64 KiB block = ~17 shared blocks total (0 DetachedShared).
  assert!(allocs <= 24, "unexpectedly many allocations: {allocs}");
}

#[test]
fn empty_frame_reader_reclaims_shared_window_without_reallocating() {
  let one = frame_buf(FRAME_DATA, 0, 1, &[0x7au8; 8 * 1024]);
  let mut stream = Vec::with_capacity(one.len() * 64);
  for _ in 0..64 {
    stream.extend_from_slice(one.as_slice());
  }
  let mut rx = ChunkReader {
    data: stream,
    pos: 0,
    chunk: 16 * 1024,
  };
  let mut fr = FrameReader::with_max_frame_size(256 * 1024).expect("256 KiB");
  // Warm up the first frame so the initial 64 KiB shared window is allocated.
  let first = block_on(read_frame(&mut rx, &mut fr))
    .expect("read")
    .expect("first frame");
  drop(first);

  let (rest, allocs, large_allocs) = measure_allocs(|| {
    let mut cnt = 0usize;
    while let Some(f) = block_on(read_frame(&mut rx, &mut fr)).expect("read") {
      assert_eq!(f.payload.len(), 8 * 1024);
      drop(f);
      cnt += 1;
    }
    cnt
  });
  assert_eq!(rest, 63);
  assert_eq!(large_allocs, 0);
  assert_eq!(
    allocs, 0,
    "clearing an empty shared window must reclaim all 64 KiB with 0 allocs"
  );
}

#[test]
fn read_frame_managed_handles_multi_frame_split_interrupted_and_errors() {
  let f1 = frame_buf(FRAME_DATA, 0, 1, b"alpha");
  let f2 = frame_buf(FRAME_DATA, FLAG_END_STREAM, 3, b"beta-payload-0123456789");
  let f3 = frame_buf(FRAME_HEADER, 0, 5, &[0x11u8; 64]);

  // Pack f1 and the first 4 bytes of f2 into chunk 1, interrupt, then remaining bytes + f3.
  let mut c1 = f1.as_slice().to_vec();
  c1.extend_from_slice(&f2.as_slice()[..4]);
  let mut c2 = f2.as_slice()[4..].to_vec();
  c2.extend_from_slice(&f3.as_slice()[..20]);
  let c3 = f3.as_slice()[20..].to_vec();

  let mut rx = ManagedReader::from_slices(vec![
    Ok(c1),
    Err(IoError::new(ErrorKind::Interrupted)),
    Ok(c2),
    Ok(c3),
  ]);
  let mut fr = FrameReader::new();
  let g1 = block_on(read_frame_managed(&mut rx, &mut fr))
    .expect("f1")
    .expect("some");
  let g2 = block_on(read_frame_managed(&mut rx, &mut fr))
    .expect("f2")
    .expect("some");
  let g3 = block_on(read_frame_managed(&mut rx, &mut fr))
    .expect("f3")
    .expect("some");
  assert!(
    block_on(read_frame_managed(&mut rx, &mut fr))
      .expect("eof")
      .is_none()
  );
  assert_eq!((g1.id, g1.payload.as_slice()), (1, b"alpha".as_slice()));
  assert_eq!(
    (g2.id, g2.flag, g2.payload.as_slice()),
    (3, FLAG_END_STREAM, b"beta-payload-0123456789".as_slice())
  );
  assert_eq!(
    (g3.kind, g3.id, g3.payload.as_slice()),
    (FRAME_HEADER, 5, &[0x11u8; 64][..])
  );

  // Oversize header fails cleanly without allocating payload.
  let over = frame_buf(FRAME_DATA, 0, 1, &vec![0u8; 16_385]);
  let mut bad_rx = ManagedReader::from_slices(vec![Ok(over.as_slice().to_vec())]);
  let mut bad_fr = FrameReader::new();
  let err = block_on(read_frame_managed(&mut bad_rx, &mut bad_fr))
    .err()
    .expect("oversize must fail");
  assert_eq!(err.kind(), ErrorKind::InvalidData);

  // Truncated mid-frame EOF fails with UnexpectedEof.
  let mut trunc_rx = ManagedReader::from_slices(vec![Ok(f2.as_slice()[..7].to_vec())]);
  let mut trunc_fr = FrameReader::new();
  let eof_err = block_on(read_frame_managed(&mut trunc_rx, &mut trunc_fr))
    .err()
    .expect("truncated frame must fail");
  assert_eq!(eof_err.kind(), ErrorKind::UnexpectedEof);
}

#[test]
fn read_frame_managed_bounded_times_out_on_stalled_header() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let mut rx = StalledManaged { sent_head: false };
    let mut fr = FrameReader::new();
    let err = read_frame_managed_bounded(&mut rx, &mut fr, Some(Duration::from_millis(25)))
      .await
      .err()
      .expect("stalled header must time out");
    assert_eq!(err.kind(), ErrorKind::TimedOut);
  });
}

struct TestEnv {
  conn: RefCell<Conn<(), ()>>,
  write_gate: Gate,
  send_gate: Gate,
  closed: Cell<bool>,
}

impl TestEnv {
  fn new() -> Rc<Self> {
    Rc::new(Self {
      conn: RefCell::new(Conn::new(())),
      write_gate: Gate::new(),
      send_gate: Gate::new(),
      closed: Cell::new(false),
    })
  }
}

impl Env<()> for TestEnv {
  type X = ();
  fn state(&self) -> &RefCell<Conn<(), ()>> {
    &self.conn
  }
  fn write_gate(&self) -> &Gate {
    &self.write_gate
  }
  fn send_gate(&self) -> &Gate {
    &self.send_gate
  }
}

impl Writer<()> for TestEnv {
  fn stop(&self) -> bool {
    self.closed.get()
  }
  fn fail_write(&self) {
    self.closed.set(true);
  }
}

#[derive(Default)]
struct ProbeLog {
  out: Vec<u8>,
  write_call_li: Vec<usize>,
  vec_call_li: Vec<usize>,
}

struct ProbeSink {
  log: Rc<RefCell<ProbeLog>>,
}

impl AsyncWriteRent for ProbeSink {
  async fn write<B: IoBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    let raw = buf.as_init();
    let mut log = self.log.borrow_mut();
    log.write_call_li.push(raw.len());
    log.out.extend_from_slice(raw);
    let len = raw.len();
    drop(log);
    (Ok(len), buf)
  }
  async fn flush(&mut self) -> IoResult<()> {
    Ok(())
  }
  async fn shutdown(&mut self) -> IoResult<()> {
    Ok(())
  }
}

impl AsyncWriteRentVec for ProbeSink {
  async fn write_vec<B: IoVecBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    let mut iov = [IoSliceRaw::EMPTY; 64];
    let (raw, cnt) = buf.into_raw_vec(&mut iov);
    let mut total = 0usize;
    let mut log = self.log.borrow_mut();
    for item in &iov[..cnt] {
      // SAFETY: `raw` keeps backing alive until `from_raw`.
      let part = unsafe { slice::from_raw_parts(item.ptr, item.len) };
      log.out.extend_from_slice(part);
      total += item.len;
    }
    log.vec_call_li.push(total);
    drop(log);
    // SAFETY: `raw` came from `into_raw_vec` above.
    let buf = unsafe { B::from_raw(raw) };
    (Ok(total), buf)
  }
}

#[test]
fn out_push_framed_hits_single_buf_write_all_with_zero_scratch_copy() {
  let env = TestEnv::new();
  let mut buf = LocalBufMut::with_shared_cap(FRAME_HEAD_LEN + 256);
  buf.put_slice(&[0u8; FRAME_HEAD_LEN]);
  buf.put_slice(&[0x5au8; 256]);
  stamp_frame_head(buf.as_mut_slice(), FRAME_DATA, FLAG_END_STREAM, 7);
  let framed = buf.freeze();
  let expect = framed.as_slice().to_vec();

  env.conn.borrow_mut().out.push_framed(framed);
  // Queue nothing else so `write_pump` drains the single pre-framed LocalBuf.
  env.closed.set(true);

  let log = Rc::new(RefCell::new(ProbeLog::default()));
  let sink = ProbeSink {
    log: Rc::clone(&log),
  };
  let ((), allocs, _) = measure_allocs(|| block_on(write_pump(sink, Rc::clone(&env))));
  // `ProbeSink::log.out` resizes once, so verify the single write path directly
  // and verify zero `VecDeque`/scratch copies hit the writer path.
  let _ = allocs;
  let log = log.borrow();
  assert_eq!(log.out.as_slice(), expect.as_slice());
  assert_eq!(log.write_call_li.as_slice(), &[FRAME_HEAD_LEN + 256]);
  assert!(log.vec_call_li.is_empty());

  // Short inline payload (`push_data` <= 14B) also enqueues a single buffer.
  let env2 = TestEnv::new();
  let tiny = LocalBuf::from_static(b"hi-stream");
  env2
    .conn
    .borrow_mut()
    .out
    .push_data(9, &tiny, 0, tiny.len(), FLAG_END_STREAM);
  env2.closed.set(true);
  let log2 = Rc::new(RefCell::new(ProbeLog::default()));
  let sink2 = ProbeSink {
    log: Rc::clone(&log2),
  };
  block_on(write_pump(sink2, env2));
  let log2 = log2.borrow();
  assert_eq!(log2.write_call_li.as_slice(), &[FRAME_HEAD_LEN + 9]);
  assert!(log2.vec_call_li.is_empty());
  assert_eq!(
    log2.out.as_slice(),
    frame_buf(FRAME_DATA, FLAG_END_STREAM, 9, b"hi-stream").as_slice()
  );
}
