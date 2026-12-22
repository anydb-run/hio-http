//! Baseline and post-fix microbenchmarks for `0_base_r37b02` (`hio_h2`).

use core::{
  cell::{Cell, RefCell},
  future::Future,
  hint::black_box,
  pin::{Pin, pin},
  ptr::{copy_nonoverlapping, null},
  slice,
  task::{Context, Poll, RawWaker, RawWakerVTable, Waker},
};
use std::{
  alloc::{GlobalAlloc, Layout, System},
  io::{self, Write},
  rc::Rc,
  time::Instant,
};

use hio_buf::{LocalBuf, LocalBufMut};
use hio_h2::{
  frame::{
    FRAME_DATA, FRAME_HEAD_LEN, FrameReader, frame_buf, read_frame, read_frame_managed,
    stamp_frame_head,
  },
  gate::Gate,
  mux::{
    conn::Conn,
    pump::{Writer, write_pump},
    send::Env,
  },
};
use hio_trait::{
  AsyncReadManaged, AsyncReadRent, AsyncWriteRent, AsyncWriteRentVec, BufResult, IoBuf, IoBufMut,
  IoResult, IoSliceRaw, IoVecBuf,
};

thread_local! {
  static ARMED: Cell<bool> = const { Cell::new(false) };
  static ALLOC_CNT: Cell<usize> = const { Cell::new(0) };
  static ALLOC_BYTE: Cell<usize> = const { Cell::new(0) };
  static LARGE_ALLOC_CNT: Cell<usize> = const { Cell::new(0) };
}

struct CountAlloc;

const MMAP_THRESHOLD: usize = 128 * 1024;

#[inline]
fn note_alloc(byte: usize) {
  ARMED.with(|armed| {
    if armed.get() {
      ALLOC_CNT.with(|cnt| cnt.set(cnt.get() + 1));
      ALLOC_BYTE.with(|total| total.set(total.get() + byte));
      if byte >= MMAP_THRESHOLD {
        LARGE_ALLOC_CNT.with(|large| large.set(large.get() + 1));
      }
    }
  });
}

// SAFETY: forwards every allocation call unchanged to `System`.
unsafe impl GlobalAlloc for CountAlloc {
  unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
    // SAFETY: `layout` satisfies the caller contract forwarded from `GlobalAlloc::alloc`.
    let ptr = unsafe { System.alloc(layout) };
    if !ptr.is_null() {
      note_alloc(layout.size());
    }
    ptr
  }

  unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
    // SAFETY: `layout` satisfies the caller contract forwarded from `GlobalAlloc::alloc_zeroed`.
    let ptr = unsafe { System.alloc_zeroed(layout) };
    if !ptr.is_null() {
      note_alloc(layout.size());
    }
    ptr
  }

  unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
    // SAFETY: caller upholds `GlobalAlloc::realloc` preconditions.
    let out = unsafe { System.realloc(ptr, layout, new_size) };
    if !out.is_null() {
      note_alloc(new_size);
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

fn reset_and_arm() {
  ALLOC_CNT.with(|c| c.set(0));
  ALLOC_BYTE.with(|b| b.set(0));
  LARGE_ALLOC_CNT.with(|l| l.set(0));
  ARMED.with(|a| a.set(true));
}

fn disarm_counts() -> (usize, usize, usize) {
  ARMED.with(|a| a.set(false));
  (
    ALLOC_CNT.with(Cell::get),
    ALLOC_BYTE.with(Cell::get),
    LARGE_ALLOC_CNT.with(Cell::get),
  )
}

fn noop_waker() -> Waker {
  unsafe fn clone(_: *const ()) -> RawWaker {
    RawWaker::new(null(), &VTABLE)
  }
  unsafe fn noop(_: *const ()) {}
  static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
  // SAFETY: no-op vtable requires no state and never dereferences the null pointer.
  unsafe { Waker::from_raw(RawWaker::new(null(), &VTABLE)) }
}

fn poll_ready<F: Future>(fut: F) -> F::Output {
  let waker = noop_waker();
  let mut cx = Context::from_waker(&waker);
  let mut pinned = pin!(fut);
  match pinned.as_mut().poll(&mut cx) {
    Poll::Ready(val) => val,
    Poll::Pending => panic!("benchmark future unexpectedly pended"),
  }
}

struct ChunkReader {
  data: Vec<u8>,
  pos: usize,
  chunk: usize,
  read_cnt: usize,
}

impl AsyncReadRent for ChunkReader {
  async fn read<B: IoBufMut>(&mut self, mut buf: B) -> BufResult<usize, B> {
    self.read_cnt += 1;
    let cap = buf.buf_cap();
    let avail = self.data.len() - self.pos;
    if avail == 0 || cap == 0 {
      return (Ok(0), buf);
    }
    let take = avail.min(cap).min(self.chunk);
    // SAFETY: `take <= buf.buf_cap()` and `self.data` holds at least `take` bytes at `self.pos`.
    unsafe {
      copy_nonoverlapping(self.data.as_ptr().add(self.pos), buf.buf_mut_ptr(), take);
      buf.set_len(take);
    }
    self.pos += take;
    (Ok(take), buf)
  }
}

struct ManagedWindowReader {
  data: Vec<u8>,
  pos: usize,
  window: usize,
  fill_cnt: usize,
}

impl AsyncReadManaged for ManagedWindowReader {
  async fn fill_buf(&mut self) -> IoResult<&[u8]> {
    self.fill_cnt += 1;
    let end = (self.pos + self.window).min(self.data.len());
    Ok(&self.data[self.pos..end])
  }

  fn consume(&mut self, amt: usize) {
    self.pos += amt;
  }
}

fn build_stream(frame_cnt: usize, payload_len: usize) -> Vec<u8> {
  let payload = vec![0x42u8; payload_len];
  let one = frame_buf(FRAME_DATA, 0, 1, &payload);
  let mut raw = Vec::with_capacity(one.len() * frame_cnt);
  for _ in 0..frame_cnt {
    raw.extend_from_slice(one.as_slice());
  }
  raw
}

fn bench_frame_reader(
  label: &str,
  max_frame_size: usize,
  frame_cnt: usize,
  payload_len: usize,
  chunk: usize,
  out: &mut impl Write,
) -> io::Result<()> {
  let wire = build_stream(frame_cnt, payload_len);
  let total_bytes = wire.len();
  let mut held: Vec<LocalBuf> = Vec::with_capacity(64);

  {
    let mut rx = ChunkReader {
      data: wire.clone(),
      pos: 0,
      chunk,
      read_cnt: 0,
    };
    let mut fr = FrameReader::with_max_frame_size(max_frame_size).expect("valid size");
    while let Some(f) = poll_ready(read_frame(&mut rx, &mut fr)).expect("frame") {
      if held.len() == 64 {
        held.clear();
      }
      held.push(f.payload);
    }
    held.clear();
  }

  let mut rx = ChunkReader {
    data: wire,
    pos: 0,
    chunk,
    read_cnt: 0,
  };
  reset_and_arm();
  let start = Instant::now();
  let mut fr = FrameReader::with_max_frame_size(max_frame_size).expect("valid size");
  let read_ahead = fr.read_ahead();
  let mut decoded = 0usize;
  while let Some(f) = poll_ready(read_frame(&mut rx, &mut fr)).expect("frame") {
    decoded += 1;
    if held.len() == 64 {
      held.clear();
    }
    held.push(f.payload);
  }
  held.clear();
  let elapsed = start.elapsed();
  let (allocs, alloc_bytes, large_allocs) = disarm_counts();
  assert_eq!(decoded, frame_cnt);

  let secs = elapsed.as_secs_f64();
  let mb_s = (total_bytes as f64 / (1024.0 * 1024.0)) / secs;
  writeln!(
    out,
    "{label}: frames={frame_cnt} max_frame={max_frame_size} read_ahead={read_ahead} reads={} total_ms={:.3} throughput={mb_s:.1}MB/s allocs={allocs} alloc_kib={:.1} large_allocs={large_allocs}",
    rx.read_cnt,
    secs * 1000.0,
    alloc_bytes as f64 / 1024.0
  )
}

fn bench_frame_reader_managed(
  label: &str,
  frame_cnt: usize,
  payload_len: usize,
  window: usize,
  out: &mut impl Write,
) -> io::Result<()> {
  let wire = build_stream(frame_cnt, payload_len);
  let total_bytes = wire.len();
  let mut rx = ManagedWindowReader {
    data: wire,
    pos: 0,
    window,
    fill_cnt: 0,
  };
  reset_and_arm();
  let start = Instant::now();
  let mut fr = FrameReader::with_max_frame_size(256 * 1024).expect("256 KiB");
  let mut decoded = 0usize;
  while let Some(f) = poll_ready(read_frame_managed(&mut rx, &mut fr)).expect("frame") {
    decoded += 1;
    black_box(f.payload);
  }
  let elapsed = start.elapsed();
  let (allocs, alloc_bytes, large_allocs) = disarm_counts();
  assert_eq!(decoded, frame_cnt);
  let secs = elapsed.as_secs_f64();
  let mb_s = (total_bytes as f64 / (1024.0 * 1024.0)) / secs;
  writeln!(
    out,
    "{label}: frames={frame_cnt} fills={} total_ms={:.3} throughput={mb_s:.1}MB/s allocs={allocs} alloc_kib={:.1} large_allocs={large_allocs}",
    rx.fill_cnt,
    secs * 1000.0,
    alloc_bytes as f64 / 1024.0
  )
}

struct BenchWriter {
  conn: RefCell<Conn<(), ()>>,
  write_gate: Gate,
  send_gate: Gate,
  stop: Cell<bool>,
}

impl Env<()> for BenchWriter {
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

impl Writer<()> for BenchWriter {
  fn stop(&self) -> bool {
    self.stop.get()
  }
  fn fail_write(&self) {}
}

struct NullSink {
  write_calls: usize,
  vec_calls: usize,
  bytes: usize,
}

impl AsyncWriteRent for NullSink {
  async fn write<B: IoBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    self.write_calls += 1;
    let len = black_box(buf.as_init().len());
    self.bytes += len;
    (Ok(len), buf)
  }
  async fn flush(&mut self) -> IoResult<()> {
    Ok(())
  }
  async fn shutdown(&mut self) -> IoResult<()> {
    Ok(())
  }
}

impl AsyncWriteRentVec for NullSink {
  async fn write_vec<B: IoVecBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    self.vec_calls += 1;
    let mut iov = [IoSliceRaw::EMPTY; 64];
    let (raw, cnt) = buf.into_raw_vec(&mut iov);
    let mut total = 0usize;
    for item in &iov[..cnt] {
      // SAFETY: `raw` keeps backing alive until `from_raw` restores it.
      let part = unsafe { slice::from_raw_parts(item.ptr, item.len) };
      total += black_box(part.len());
    }
    self.bytes += total;
    // SAFETY: `raw` originated from `into_raw_vec` above.
    let buf = unsafe { B::from_raw(raw) };
    (Ok(total), buf)
  }
}

fn bench_out_small_frames(
  frame_cnt: usize,
  payload_len: usize,
  framed: bool,
  out: &mut impl Write,
) -> io::Result<()> {
  let payload = LocalBuf::copy_from_slice(&vec![0x7eu8; payload_len]);
  let mut preframed_mut = LocalBufMut::with_shared_cap(FRAME_HEAD_LEN + payload_len);
  preframed_mut.put_slice(&[0u8; FRAME_HEAD_LEN]);
  preframed_mut.put_slice(payload.as_slice());
  stamp_frame_head(preframed_mut.as_mut_slice(), FRAME_DATA, 0, 1);
  let preframed = preframed_mut.freeze();

  let writer = Rc::new(BenchWriter {
    conn: RefCell::new(Conn::new(())),
    write_gate: Gate::new(),
    send_gate: Gate::new(),
    stop: Cell::new(true),
  });
  let mut sink = NullSink {
    write_calls: 0,
    vec_calls: 0,
    bytes: 0,
  };
  let waker = noop_waker();
  let mut cx = Context::from_waker(&waker);

  {
    writer.stop.set(false);
    let mut task = pin!(write_pump(&mut sink, Rc::clone(&writer)));
    for _ in 0..256 {
      if framed {
        writer.conn.borrow_mut().out.push_framed(preframed.clone());
      } else {
        writer
          .conn
          .borrow_mut()
          .out
          .push_data(1, &payload, 0, payload_len, 0);
      }
      writer.write_gate.bump();
      let _ = Pin::as_mut(&mut task).poll(&mut cx);
    }
    writer.stop.set(true);
    writer.write_gate.bump();
    let _ = Pin::as_mut(&mut task).poll(&mut cx);
  }
  sink.write_calls = 0;
  sink.vec_calls = 0;
  sink.bytes = 0;

  reset_and_arm();
  let start = Instant::now();
  {
    writer.stop.set(false);
    let mut task = pin!(write_pump(&mut sink, Rc::clone(&writer)));
    for _ in 0..frame_cnt {
      if framed {
        writer.conn.borrow_mut().out.push_framed(preframed.clone());
      } else {
        writer
          .conn
          .borrow_mut()
          .out
          .push_data(1, &payload, 0, payload_len, 0);
      }
      writer.write_gate.bump();
      let _ = Pin::as_mut(&mut task).poll(&mut cx);
    }
    writer.stop.set(true);
    writer.write_gate.bump();
    let _ = Pin::as_mut(&mut task).poll(&mut cx);
  }
  let elapsed = start.elapsed();
  let (allocs, alloc_bytes, _) = disarm_counts();
  let ns_per_frame = elapsed.as_nanos() as f64 / frame_cnt as f64;
  let label = if framed {
    "out_small_push_framed"
  } else {
    "out_small_push_data"
  };
  writeln!(
    out,
    "{label}: frames={frame_cnt} payload={payload_len}B total_ms={:.3} ns/frame={ns_per_frame:.2} write_calls={} vec_calls={} allocs={allocs} alloc_kib={:.1}",
    elapsed.as_secs_f64() * 1000.0,
    sink.write_calls,
    sink.vec_calls,
    alloc_bytes as f64 / 1024.0
  )
}

fn main() -> io::Result<()> {
  let stdout = io::stdout();
  let mut out = stdout.lock();
  writeln!(out, "=== hio_h2 r37b02 benchmark ===")?;
  bench_frame_reader(
    "fr_256k_max_1k_frames",
    256 * 1024,
    2000,
    1024,
    4096,
    &mut out,
  )?;
  bench_frame_reader(
    "fr_1m_max_4k_frames",
    1024 * 1024,
    1000,
    4096,
    8192,
    &mut out,
  )?;
  bench_frame_reader(
    "fr_1m_max_16k_frames",
    1024 * 1024,
    512,
    16 * 1024,
    16 * 1024,
    &mut out,
  )?;
  bench_frame_reader_managed("fr_managed_1k_frames", 2000, 1024, 16 * 1024, &mut out)?;
  bench_out_small_frames(20_000, 256, false, &mut out)?;
  bench_out_small_frames(20_000, 256, true, &mut out)?;
  Ok(())
}
