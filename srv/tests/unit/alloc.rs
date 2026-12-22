//! Thread-local allocation counter shared by the srv unit tests.
//!
//! The counter lives in thread-local cells: the harness runs every test on its
//! own thread, and a global atomic would both violate the workspace rule and
//! perturb the measurement.

use std::{
  alloc::{GlobalAlloc, Layout, System},
  cell::Cell,
};

thread_local! {
  /// Whether the current thread counts allocations.
  static ON: Cell<bool> = const { Cell::new(false) };
  /// Allocations observed on the current thread.
  static CNT: Cell<usize> = const { Cell::new(0) };
}

/// Global allocator that tallies allocations on the counting thread.
struct CountAlloc;

/// Records one allocation when the current thread is counting.
#[inline]
fn note() {
  CNT.with(|cnt| {
    if ON.with(Cell::get) {
      cnt.set(cnt.get() + 1);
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
      note();
    }
    ptr
  }

  unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
    // SAFETY: `layout` is forwarded unchanged from the caller.
    let ptr = unsafe { System.alloc_zeroed(layout) };
    if !ptr.is_null() {
      note();
    }
    ptr
  }

  unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
    // SAFETY: the caller upholds the `GlobalAlloc::realloc` contract and all
    // arguments are forwarded unchanged.
    let out = unsafe { System.realloc(ptr, layout, new_size) };
    if !out.is_null() {
      note();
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
static ALLOC: CountAlloc = CountAlloc;

/// Allocations observed on the current thread so far.
pub(crate) fn alloc_cnt() -> usize {
  CNT.with(Cell::get)
}

/// Runs `body` with the counter armed and reports its result and allocation count.
pub(crate) fn alloc_in<T>(body: impl FnOnce() -> T) -> (T, usize) {
  CNT.with(|cnt| cnt.set(0));
  ON.with(|on| on.set(true));
  let out = body();
  ON.with(|on| on.set(false));
  (out, alloc_cnt())
}
