//! Reclaim hook that sweeps one pool on the executor tick.

use core::cell::RefCell;
use std::rc::{Rc, Weak};

use hio_exec::{ExecError, Executor, ReclaimId, ReclaimSlot, WeakReclaim};
use hio_trait::{Clock, IoDriver, ReclaimHook};

use super::inner::PoolInner;
use crate::error::Result;

/// Strong target of the weak sweep hook of one pool.
///
/// The pool owns this value, so the executor can hold the registered hook
/// weakly without keeping a dead pool alive. The target upgrades its own weak
/// pool handle on every tick, because the pool state lives in the `Rc` the
/// [`ConnPool`](super::ConnPool) handles share.
pub(super) struct PoolSweep<T> {
  /// Weak handle of the pool state swept on every tick.
  pub(super) inner: Weak<RefCell<PoolInner<T>>>,
}

impl<T> PoolSweep<T> {
  /// Builds the sweep target of `inner`.
  #[inline]
  pub(super) fn new(inner: Weak<RefCell<PoolInner<T>>>) -> Self {
    Self { inner }
  }
}

impl<T: 'static> ReclaimHook for PoolSweep<T> {
  fn on_reclaim(&self, now_ns: u64) {
    let Some(inner) = self.inner.upgrade() else {
      return;
    };
    let evicted_li = inner.borrow_mut().evict_expired(now_ns);
    drop(evicted_li);
  }
}

/// Handle that registers the weak sweep hook of one pool.
///
/// The executor registry stores a strong `Rc` of every hook, so a hook holding
/// a strong pool reference would keep the pool alive forever. The registered
/// `WeakPoolReclaim` reaches the `PoolSweep` weakly, and the first tick that
/// finds the pool state gone removes the hook itself from the executor running
/// the tick.
pub struct PoolReclaim<T> {
  /// Strong sweep target owned by the pool for the lifetime of this handle.
  sweep: Rc<PoolSweep<T>>,
}

impl<T> PoolReclaim<T> {
  /// Builds an unregistered hook for the pool owning `sweep`.
  #[inline]
  pub(super) fn new(sweep: Rc<PoolSweep<T>>) -> Self {
    Self { sweep }
  }

  /// Registers a weak copy of this hook on the executor whose context is entered.
  ///
  /// Returns [`crate::ReqError::Exec`] with
  /// [`hio_exec::ExecError::NoExecutor`] when no context is entered.
  pub fn register_current(&self) -> Result<ReclaimId>
  where
    T: 'static,
  {
    let inner = self.sweep.inner.upgrade().ok_or(ExecError::Closed)?;
    if let Some(id) = inner.borrow().reclaim.id() {
      return Ok(id);
    }
    let hook = self.hook();
    let id = inner
      .borrow()
      .reclaim
      .arm(Rc::clone(&hook) as Rc<dyn ReclaimHook>)?;
    Ok(hook.registration.track(id))
  }

  /// Registers a weak copy of this hook on `exec` and returns its handle.
  pub fn register_on<D: IoDriver, C: Clock>(&self, exec: &Executor<D, C>) -> Result<ReclaimId>
  where
    T: 'static,
  {
    let inner = self.sweep.inner.upgrade().ok_or(ExecError::Closed)?;
    if let Some(id) = inner.borrow().reclaim.id() {
      return Ok(id);
    }
    let hook = self.hook();
    let id = exec.register_reclaim(Rc::clone(&hook) as Rc<dyn ReclaimHook>);
    inner.borrow().reclaim.track(id);
    Ok(hook.registration.track(id))
  }

  /// Builds the weak hook the executor registry stores.
  ///
  /// The handle lives on the copy itself, so the registering caller keeps the
  /// only `Rc` until the registry stores it.
  fn hook(&self) -> Rc<WeakPoolReclaim<T>> {
    Rc::new(WeakPoolReclaim {
      slot: WeakReclaim::new(&self.sweep),
      pool: self.sweep.inner.clone(),
      registration: ReclaimSlot::new(),
    })
  }
}

/// Registered copy of a [`PoolReclaim`] that keeps the pool weakly.
struct WeakPoolReclaim<T> {
  /// Weak target of the pool sweep.
  slot: WeakReclaim<PoolSweep<T>>,
  /// Weak pool state whose lifetime decides the liveness of the hook.
  pool: Weak<RefCell<PoolInner<T>>>,
  /// Registration removed by the tick that finds the pool gone.
  registration: ReclaimSlot,
}

impl<T: 'static> ReclaimHook for WeakPoolReclaim<T> {
  fn on_reclaim(&self, now_ns: u64) {
    self.slot.on_reclaim(now_ns);
    if self.pool.strong_count() == 0 {
      self.registration.disarm();
    }
  }

  #[inline]
  fn has_reclaim(&self) -> bool {
    self.pool.strong_count() > 0
  }

  #[inline]
  fn is_alive(&self) -> bool {
    self.pool.strong_count() > 0
  }
}
