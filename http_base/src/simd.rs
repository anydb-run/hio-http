//! Runtime-dispatched SIMD scanners for HTTP field values.
//!
//! Field values are the hottest byte range of a message head, so the control
//! byte rule is checked a whole vector at a time instead of eight bytes at a
//! time. [`field_value_err`] additionally tracks non-ASCII bytes in the same
//! pass, which lets the common all-ASCII value skip the UTF-8 decode.
//!
//! The SIMD level is detected once per thread into a `thread_local` cell, so
//! the hot path reads thread-local storage and never touches an atomic. Miri
//! always uses the scalar fallback because it cannot execute most intrinsics.

use core::str::from_utf8;
use std::{cell::Cell, thread_local};

use fearless_simd::{Level, Simd, SimdBase, SimdMask, dispatch};

use crate::grammar::FieldValErr;

/// First forbidden control byte; every byte below it is one except HTAB.
const CTL_LIM: u8 = 0x20;
/// DEL is a forbidden control byte even though it is not below [`CTL_LIM`].
const DEL: u8 = 0x7f;
/// First non-ASCII byte.
const HI_BIT: u8 = 0x80;
/// HTAB is permitted inside a field value by RFC 9110 section 5.5.
const TAB: u8 = b'\t';

thread_local! {
  /// Best SIMD level of this thread, `None` until the first scan.
  static LEVEL: Cell<Option<Level>> = const { Cell::new(None) };
}

/// Detects the best SIMD level of the current thread.
#[inline]
fn detect() -> Level {
  #[cfg(miri)]
  {
    Level::fallback()
  }
  #[cfg(not(miri))]
  {
    Level::new()
  }
}

/// Returns the cached SIMD level of the current thread.
#[inline]
fn level() -> Level {
  LEVEL.with(|cell| match cell.get() {
    Some(level) => level,
    None => {
      let level = detect();
      cell.set(Some(level));
      level
    }
  })
}

/// Whether one byte is a forbidden control byte.
#[inline]
fn is_bad_ctl(byte: u8, allow_tab: bool) -> bool {
  (byte < CTL_LIM && !(allow_tab && byte == TAB)) || byte == DEL
}

/// Whether `raw` holds a forbidden control byte, HTAB included.
#[inline]
pub(crate) fn has_bad_ctl(raw: &[u8]) -> bool {
  dispatch!(level(), simd => bad_ctl(simd, raw, false))
}

/// Whether `raw` holds a forbidden control byte, allowing HTAB.
#[inline]
pub(crate) fn has_bad_field_ctl(raw: &[u8]) -> bool {
  dispatch!(level(), simd => bad_ctl(simd, raw, true))
}

/// Validates a field value against the control-byte and UTF-8 rules.
///
/// The control byte check runs first so a value that is both malformed and
/// non-UTF-8 reports [`FieldValErr::Ctl`], matching the per-version validators
/// this replaces. `from_utf8` runs only when a non-ASCII byte was seen.
#[inline]
pub(crate) fn field_value_err(raw: &[u8]) -> Result<(), FieldValErr> {
  dispatch!(level(), simd => {
    let (bad_ctl, non_ascii) = scan_field(simd, raw);
    if bad_ctl {
      Err(FieldValErr::Ctl)
    } else if non_ascii && from_utf8(raw).is_err() {
      Err(FieldValErr::Utf8)
    } else {
      Ok(())
    }
  })
}

/// Vector body of [`has_bad_ctl`] and [`has_bad_field_ctl`].
#[inline(always)]
fn bad_ctl<S: Simd>(simd: S, raw: &[u8], allow_tab: bool) -> bool {
  let ctl_lim = S::u8s::splat(simd, CTL_LIM);
  let del = S::u8s::splat(simd, DEL);
  let tab = S::u8s::splat(simd, TAB);
  let mut chunks = raw.chunks_exact(S::u8s::LEN);
  let bad = chunks.by_ref().any(|chunk| {
    let vec = S::u8s::from_slice(simd, chunk);
    let ctl = vec.simd_lt(ctl_lim) | vec.simd_eq(del);
    let ctl = if allow_tab {
      ctl & !vec.simd_eq(tab)
    } else {
      ctl
    };
    ctl.any_true()
  });
  bad
    || chunks
      .remainder()
      .iter()
      .any(|&byte| is_bad_ctl(byte, allow_tab))
}

/// One vector pass that reports a forbidden control byte and a non-ASCII byte.
#[inline(always)]
fn scan_field<S: Simd>(simd: S, raw: &[u8]) -> (bool, bool) {
  let ctl_lim = S::u8s::splat(simd, CTL_LIM);
  let del = S::u8s::splat(simd, DEL);
  let hi = S::u8s::splat(simd, HI_BIT - 1);
  let tab = S::u8s::splat(simd, TAB);
  let mut chunks = raw.chunks_exact(S::u8s::LEN);
  let mut non_ascii = false;
  let mut bad_ctl = false;
  for chunk in &mut chunks {
    let vec = S::u8s::from_slice(simd, chunk);
    let ctl = (vec.simd_lt(ctl_lim) | vec.simd_eq(del)) & !vec.simd_eq(tab);
    if ctl.any_true() {
      bad_ctl = true;
      break;
    }
    non_ascii |= vec.simd_gt(hi).any_true();
  }
  if !bad_ctl {
    for &byte in chunks.remainder() {
      bad_ctl |= is_bad_ctl(byte, true);
      non_ascii |= byte >= HI_BIT;
    }
  }
  (bad_ctl, non_ascii)
}
