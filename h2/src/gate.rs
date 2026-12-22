//! Generation-based broadcast gate for single-core waiters.

use core::{cell::Cell, pin::pin};

use hio_sync::Notify;

/// A generation-based broadcast gate.
///
/// A waiter snapshots the generation before it checks the guarded condition and
/// registers on the notifier only while the snapshot is current, so a bump
/// between the check and the registration can never be lost. Each wait owns its
/// own intrusive node, so two waits that share one task waker never wake or
/// cancel each other.
pub struct Gate {
  /// Monotonic generation, bumped on every state change.
  ver: Cell<u64>,
  /// Broadcast notifier that wakes the waits of the current generation.
  notify: Notify,
}

impl Gate {
  /// Creates an idle gate.
  #[must_use]
  pub const fn new() -> Self {
    Self {
      ver: Cell::new(0),
      notify: Notify::new(),
    }
  }

  /// Current generation.
  #[inline]
  pub fn ver(&self) -> u64 {
    self.ver.get()
  }

  /// Publishes the state change and wakes every registered waiter.
  pub fn bump(&self) {
    self.ver.set(self.ver.get().wrapping_add(1));
    self.notify.notify_waiter_li();
  }

  /// Resolves with the first value `poll` produces.
  ///
  /// `poll` runs once before every wait, so a state change that lands between
  /// the check and the registration is never lost.
  pub async fn wait_for<T>(&self, mut poll: impl FnMut() -> Option<T>) -> T {
    let mut seen = self.ver();
    loop {
      if let Some(value) = poll() {
        return value;
      }
      self.wait(seen).await;
      seen = self.ver();
    }
  }

  /// Resolves once the generation differs from `seen`.
  pub async fn wait(&self, seen: u64) {
    if self.ver.get() != seen {
      return;
    }
    let notified = self.notify.notified();
    let mut notified = pin!(notified);
    // Register without a waker first and re-check afterwards: a bump between
    // the read above and this registration would otherwise drain an empty chain
    // and leave this wait asleep. A stored permit means the wait is ready.
    if notified.as_mut().enable() {
      return;
    }
    if self.ver.get() != seen {
      return;
    }
    notified.await;
  }
}

impl Default for Gate {
  #[inline]
  fn default() -> Self {
    Self::new()
  }
}
