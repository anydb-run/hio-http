//! Per-section allocation gate of QPACK encoding.
//!
//! The counter lives in thread-local cells: the harness runs every integration
//! test on its own thread, and a global atomic would both violate the workspace
//! rule and perturb the measurement.
//!
//! The representation list of a common field section must stay inline, so the
//! encoded section buffer is the only allocation.

#![cfg(not(miri))]

use std::{
  alloc::{GlobalAlloc, Layout, System},
  cell::Cell,
};

use hio_h3::QpackEncoder;

/// One borrowed name/value pair.
type Pair<'a> = (&'a [u8], &'a [u8]);

thread_local! {
  /// Whether the current thread counts allocations.
  static ARMED: Cell<bool> = const { Cell::new(false) };
  /// Allocations observed on the current thread while armed.
  static ALLOC_CNT: Cell<usize> = const { Cell::new(0) };
}

/// Global allocator that counts allocations made by an armed thread.
struct CountAlloc;

/// Records one allocation when the current thread is armed.
#[inline]
fn note_alloc() {
  ARMED.with(|armed| {
    if armed.get() {
      ALLOC_CNT.with(|cnt| cnt.set(cnt.get() + 1));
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
      note_alloc();
    }
    ptr
  }

  unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
    // SAFETY: `layout` is forwarded unchanged from the caller.
    let ptr = unsafe { System.alloc_zeroed(layout) };
    if !ptr.is_null() {
      note_alloc();
    }
    ptr
  }

  unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
    // SAFETY: the caller upholds the `GlobalAlloc::realloc` contract and all
    // arguments are forwarded unchanged.
    let out = unsafe { System.realloc(ptr, layout, new_size) };
    if !out.is_null() {
      note_alloc();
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
fn alloc_in<T>(body: impl FnOnce() -> T) -> (T, usize) {
  ALLOC_CNT.with(|cnt| cnt.set(0));
  ARMED.with(|armed| armed.set(true));
  let out = body();
  ARMED.with(|armed| armed.set(false));
  (out, ALLOC_CNT.with(Cell::get))
}

#[test]
fn eleven_field_section_costs_one_allocation() {
  let mut encoder = QpackEncoder::new(0, 0);
  let field_li: [Pair<'_>; 11] = [
    (b"x-a", b"0123456789"),
    (b"x-b", b"0123456789"),
    (b"x-c", b"0123456789"),
    (b"x-d", b"0123456789"),
    (b"x-e", b"0123456789"),
    (b"x-f", b"0123456789"),
    (b"x-g", b"0123456789"),
    (b"x-h", b"0123456789"),
    (b"x-i", b"0123456789"),
    (b"x-j", b"0123456789"),
    (b"x-k", b"0123456789"),
  ];
  let (_, allocs) = alloc_in(|| encoder.encode(0, field_li.iter().copied()));
  assert_eq!(allocs, 1, "only the encoded section buffer may allocate");
}
