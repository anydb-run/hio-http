//! Per-block allocation gate of HPACK decoding.
//!
//! The counter lives in thread-local cells: the harness runs every integration
//! test on its own thread, and a global atomic would both violate the workspace
//! rule and perturb the measurement.
//!
//! A header block with up to sixteen fields must decode into the inline field
//! list, so the common per-request block never touches the heap.

#![cfg(not(miri))]

use std::{
  alloc::{GlobalAlloc, Layout, System},
  cell::Cell,
};

use hio_buf::LocalBuf;
use hio_h2::hpack::{HpackDecoder, HpackEncoder};

thread_local! {
  /// Whether the current thread counts allocations.
  static ARMED: Cell<bool> = const { Cell::new(false) };
  /// Allocations observed on the current thread while armed.
  static ALLOC_CNT: Cell<usize> = const { Cell::new(0) };
  /// Bytes observed on the current thread while armed.
  static ALLOC_BYTE: Cell<usize> = const { Cell::new(0) };
}

/// Global allocator that counts allocations made by an armed thread.
struct CountAlloc;

/// Records one allocation of `byte` bytes when the current thread is armed.
#[inline]
fn note_alloc(byte: usize) {
  ARMED.with(|armed| {
    if armed.get() {
      ALLOC_CNT.with(|cnt| cnt.set(cnt.get() + 1));
      ALLOC_BYTE.with(|cnt| cnt.set(cnt.get() + byte));
    }
  });
}

// SAFETY: every method forwards to `System` with the caller's pointer and
// layout unchanged, so the `GlobalAlloc` contract is preserved.
unsafe impl GlobalAlloc for CountAlloc {
  unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
    // SAFETY: `layout` is forwarded unchanged from the caller.
    let ptr = unsafe { System.alloc(layout) };
    if !ptr.is_null() {
      note_alloc(layout.size());
    }
    ptr
  }

  unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
    // SAFETY: `layout` is forwarded unchanged from the caller.
    let ptr = unsafe { System.alloc_zeroed(layout) };
    if !ptr.is_null() {
      note_alloc(layout.size());
    }
    ptr
  }

  unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
    // SAFETY: the caller upholds the `GlobalAlloc::realloc` contract and all
    // arguments are forwarded unchanged.
    let out = unsafe { System.realloc(ptr, layout, new_size) };
    if !out.is_null() {
      note_alloc(new_size);
    }
    out
  }

  unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
    // SAFETY: the caller upholds the `GlobalAlloc::dealloc` contract and all
    // arguments are forwarded unchanged.
    unsafe { System.dealloc(ptr, layout) }
  }
}

#[global_allocator]
static GLOBAL_ALLOC: CountAlloc = CountAlloc;

/// Runs `body` with the counter armed and reports what it allocated.
fn alloc_in<T>(body: impl FnOnce() -> T) -> (T, usize, usize) {
  ALLOC_CNT.with(|cnt| cnt.set(0));
  ALLOC_BYTE.with(|cnt| cnt.set(0));
  ARMED.with(|armed| armed.set(true));
  let out = body();
  ARMED.with(|armed| armed.set(false));
  (out, ALLOC_CNT.with(Cell::get), ALLOC_BYTE.with(Cell::get))
}

/// Encodes one literal-without-indexing field block of `cnt` short fields.
fn literal_block(cnt: usize) -> LocalBuf {
  let mut raw = Vec::new();
  for i in 0..cnt {
    let name = format!("x-field-{i}");
    let val = format!("value-{i}-0123456789");
    raw.push(0);
    raw.push(name.len() as u8);
    raw.extend_from_slice(name.as_bytes());
    raw.push(val.len() as u8);
    raw.extend_from_slice(val.as_bytes());
  }
  LocalBuf::copy_from_slice(&raw)
}

#[test]
fn decode_ten_field_block_stays_off_the_heap() {
  let mut decoder = HpackDecoder::new();
  let block = literal_block(10);
  let (decoded, allocs, bytes) = alloc_in(|| decoder.decode_buf(&block, 1 << 20, 128));
  let decoded = decoded.expect("decode literal block");
  assert_eq!(decoded.field_li.len(), 10);
  assert_eq!(allocs, 0, "a ten-field block must not allocate ({bytes} B)");
  assert_eq!(bytes, 0, "a ten-field block must not allocate");
}

#[test]
fn oversize_drain_of_dynamic_indexes_stays_off_the_heap() {
  // Both bytes of the seeded pair exceed `LocalBuf::INLINE_CAP`, so the old
  // indexed-field copy allocated twice per reference while draining.
  let name = "x-drain-dynamic-header-name";
  let val = "v-drain-dynamic-header-value-0123456789";
  let mut enc = HpackEncoder::new();
  let mut decoder = HpackDecoder::new();
  let seed = enc.encode_header_buf(name, val);
  decoder
    .decode(seed.as_slice(), 1 << 20, 128)
    .expect("seed the dynamic table");

  // A static indexed field trips the ceiling, then 256 indexed fields name
  // index 62, the newest dynamic entry, and must be drained without a copy.
  let mut raw = vec![0xBEu8; 257];
  raw[0] = 0x82;
  let block = LocalBuf::copy_from_slice(&raw);
  let (out, allocs, bytes) = alloc_in(|| decoder.decode(block.as_slice(), 1, 128));
  let out = out.expect("drain indexed fields");
  assert!(out.oversize);
  assert!(out.field_li.is_empty());
  assert_eq!(
    allocs, 0,
    "draining indexed fields must not allocate ({bytes} B)"
  );
}
