//! Test-only warning sink.
//!
//! The encoder logs through the standard `log` facade, so unit tests install
//! one process-wide sink. Records land in a thread-local buffer: each test runs
//! on its own thread, so concurrent tests never see each other's warnings and
//! no lock is needed.

use std::{cell::RefCell, mem, sync::OnceLock};

use log::{Level, LevelFilter};

thread_local! {
  static RECORD_LI: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

static INIT: OnceLock<()> = OnceLock::new();

struct Capture;

impl log::Log for Capture {
  fn enabled(&self, meta: &log::Metadata<'_>) -> bool {
    meta.level() <= Level::Warn
  }

  fn log(&self, record: &log::Record<'_>) {
    if self.enabled(record.metadata()) {
      RECORD_LI.with_borrow_mut(|li| li.push(record.args().to_string()));
    }
  }

  fn flush(&self) {}
}

/// Installs the sink once for this test binary.
pub(crate) fn init() {
  INIT.get_or_init(|| {
    let _ = log::set_logger(&Capture);
    log::set_max_level(LevelFilter::Warn);
  });
}

/// Drains the warnings recorded by the calling thread.
pub(crate) fn take() -> Vec<String> {
  RECORD_LI.with_borrow_mut(mem::take)
}
