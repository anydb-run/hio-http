//! Pool handle, connection leases and the borrow/return path.

use core::{
  cell::RefCell,
  fmt::{Debug, Formatter, Result as FmtResult},
  mem::ManuallyDrop,
};
use std::rc::{Rc, Weak};

use hio_exec::{Executor, ReclaimId};
use hio_trait::{Clock, IoDriver};

use super::{
  PoolCfg,
  inner::{Evicted, IdleTake, PoolInner},
  reclaim::{PoolReclaim, PoolSweep},
};
use crate::{auth::SmolAuth, error::Result};

/// Per-core pool of reusable connections keyed by site.
///
/// Every handle shares one `Rc<RefCell<PoolInner<T>>>`; the pool is therefore
/// neither `Send` nor `Sync` and needs no lock. A connection returns to the pool
/// only after [`PooledConn::mark_reusable`], so an early drop, an error path or
/// a panic discards a connection whose protocol state is unknown.
pub struct ConnPool<T> {
  /// Shared state, cloned by every handle and downgraded by every lease.
  inner: Rc<RefCell<PoolInner<T>>>,
  /// Strong target of the 1 Hz sweep, held so the registered hook stays weak.
  sweep: Rc<PoolSweep<T>>,
}

impl<T> ConnPool<T> {
  /// Pool with the default policy.
  #[inline]
  pub fn new() -> Self {
    Self::with_cfg(PoolCfg::new())
  }

  /// Pool with an explicit policy.
  pub fn with_cfg(cfg: PoolCfg) -> Self {
    let inner = Rc::new(RefCell::new(PoolInner::new(cfg)));
    let sweep = Rc::new(PoolSweep::new(Rc::downgrade(&inner)));
    Self { inner, sweep }
  }

  /// Active idle policy.
  #[inline]
  pub fn cfg(&self) -> PoolCfg {
    self.inner.borrow().cfg
  }

  /// Takes the newest idle connection of `auth`, if one is still fresh.
  ///
  /// Expired connections encountered on the way are closed. Each probe runs
  /// under a fresh cell borrow, so a stale connection destructor that re-enters
  /// the pool cannot collide with the borrow. `now_ns` is a monotonic reading
  /// from the core that owns the pool.
  pub fn try_acquire(&self, auth: &SmolAuth, now_ns: u64) -> Option<PooledConn<T>> {
    loop {
      let (taken, site_idx) = self.inner.borrow_mut().take_idle_indexed(auth, now_ns);
      match taken {
        IdleTake::Fresh(conn) => {
          return Some(PooledConn {
            conn: ManuallyDrop::new(conn),
            auth: ManuallyDrop::new(auth.clone()),
            site_idx,
            pool: ManuallyDrop::new(PoolRef::new(Rc::downgrade(&self.inner))),
            reusable: false,
            last_used_ns: 0,
          });
        }
        IdleTake::Stale(conn) => close_stale(conn),
        IdleTake::Empty => return None,
      }
    }
  }

  /// Parks `conn` as idle for `auth`.
  ///
  /// The per-site limit evicts the oldest entry of the site, and the global
  /// limit then evicts the oldest entry across every site, so a busy site cannot
  /// crowd out the rest.
  pub fn put_idle(&self, auth: SmolAuth, conn: T, now_ns: u64) {
    let evicted = self.inner.borrow_mut().put_idle(auth, conn, now_ns);
    drop(evicted);
  }

  /// Number of parked connections.
  #[inline]
  pub fn idle_cnt(&self) -> usize {
    self.inner.borrow().idle_cnt
  }

  /// Number of sites with at least one parked connection.
  ///
  /// The heap keeps exactly one node per non-empty site, so its length is that
  /// count; an emptied site stays in the table without a node.
  #[inline]
  pub fn site_cnt(&self) -> usize {
    self.inner.borrow().lru_heap.len()
  }

  /// Visits every parked connection, oldest first inside each site.
  ///
  /// The callback runs under the single-core cell borrow, so it must not call
  /// back into the pool.
  pub fn for_each_idle<F: FnMut(&T)>(&self, mut visit: F) {
    let inner = self.inner.borrow();
    for slot in inner.site_li.iter().flatten() {
      for entry in &slot.idle_li {
        visit(&entry.conn);
      }
    }
  }

  /// Drops every idle connection older than the configured timeout.
  ///
  /// Returns how many connections were closed.
  pub fn reclaim_at(&self, now_ns: u64) -> usize {
    let evicted_li = self.inner.borrow_mut().evict_expired(now_ns);
    let cnt = evicted_li.len();
    drop(evicted_li);
    cnt
  }

  /// Handle of the installed 1 Hz sweep, when one is registered.
  #[inline]
  pub fn reclaim_id(&self) -> Option<ReclaimId> {
    self.inner.borrow().reclaim.id()
  }

  /// Sweep hook that owns this pool weakly.
  #[inline]
  pub fn reclaim_hook(&self) -> PoolReclaim<T> {
    PoolReclaim::new(Rc::clone(&self.sweep))
  }

  /// Registers the idle sweep on the executor whose context is entered.
  ///
  /// The call is idempotent. Returns the hook handle, or `None` when no executor
  /// context is entered; the pool then keeps sweeping only on acquire.
  pub fn register_current(&self) -> Option<ReclaimId>
  where
    T: 'static,
  {
    if let Some(id) = self.reclaim_id() {
      return Some(id);
    }
    self.reclaim_hook().register_current().ok()
  }

  /// Registers the idle sweep on `exec`.
  ///
  /// The call is idempotent. When this pool is already registered, the existing
  /// handle is returned and `exec` receives nothing, so a pool never ends up
  /// ticking on two executors at once.
  pub fn register_on<D: IoDriver, C: Clock>(&self, exec: &Executor<D, C>) -> Result<ReclaimId>
  where
    T: 'static,
  {
    if let Some(id) = self.reclaim_id() {
      return Ok(id);
    }
    self.reclaim_hook().register_on(exec)
  }
}

impl<T> Default for ConnPool<T> {
  #[inline]
  fn default() -> Self {
    Self::new()
  }
}

impl<T> Clone for ConnPool<T> {
  #[inline]
  fn clone(&self) -> Self {
    Self {
      inner: Rc::clone(&self.inner),
      sweep: Rc::clone(&self.sweep),
    }
  }
}

impl<T> Debug for ConnPool<T> {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.debug_struct("ConnPool")
      .field("cfg", &self.cfg())
      .field("idle_cnt", &self.idle_cnt())
      .field("site_cnt", &self.site_cnt())
      .finish()
  }
}

/// Closes one idle connection that outlived its idle timeout.
///
/// The caller already released the pool cell borrow, so a connection
/// destructor that re-enters the pool is safe. The branch only runs once the
/// idle timeout elapsed, so it stays out of line.
#[cold]
#[inline(never)]
fn close_stale<T>(conn: T) {
  drop(conn);
}

/// Parks a returned connection and releases its upgraded pool handle.
///
/// The strong `Rc` is consumed here instead of in the inlined lease drop, so a
/// pool that dies with the return keeps its control-block release out of the
/// borrow/return machine code.
#[inline(never)]
fn park_lease<T>(
  pool: Rc<RefCell<PoolInner<T>>>,
  auth: &SmolAuth,
  site_idx: Option<usize>,
  conn: T,
  now_ns: u64,
) -> Evicted<T> {
  pool
    .borrow_mut()
    .put_idle_hint(auth, site_idx, conn, now_ns)
}

/// Weak pool handle owned by one [`PooledConn`].
///
/// The `Weak` is wrapped so its release, which can deallocate the control
/// block once the last strong handle is gone, stays off the borrow/return hot
/// path.
struct PoolRef<T>(ManuallyDrop<Weak<RefCell<PoolInner<T>>>>);

impl<T> PoolRef<T> {
  /// Wraps a weak pool handle.
  #[inline]
  fn new(inner: Weak<RefCell<PoolInner<T>>>) -> Self {
    Self(ManuallyDrop::new(inner))
  }

  /// Upgrades to a temporary strong handle while the pool is still alive.
  #[inline]
  fn upgrade(&self) -> Option<Rc<RefCell<PoolInner<T>>>> {
    self.0.upgrade()
  }
}

impl<T> Drop for PoolRef<T> {
  #[inline(never)]
  fn drop(&mut self) {
    // SAFETY: `PoolRef` owns the `Weak`, `ManuallyDrop` suppresses the
    // automatic field drop, and this `Drop` runs exactly once.
    release_weak(unsafe { ManuallyDrop::take(&mut self.0) });
  }
}

/// Releases a lease's weak pool handle out of line.
///
/// `Weak::drop` can free the control block when the last strong handle is
/// already gone, so the allocator path is kept one call away from the
/// borrow/return machine code.
#[cold]
#[inline(never)]
fn release_weak<T>(weak: Weak<RefCell<PoolInner<T>>>) {
  drop(weak);
}

/// Connection lent by a [`ConnPool`].
///
/// The connection returns to the pool only when [`Self::mark_reusable`] ran.
/// A plain drop, an early return or a panic therefore closes a connection that
/// may carry a half-written request or a desynchronized response.
pub struct PooledConn<T> {
  /// The leased connection, owned until dropped or moved out in `into_conn`.
  conn: ManuallyDrop<T>,
  /// Site the connection belongs to.
  auth: ManuallyDrop<SmolAuth>,
  /// Cached dense site index returned by acquire to skip re-hashing on drop.
  site_idx: Option<usize>,
  /// Pool to return to; a weak lease never keeps a dropped pool alive.
  pool: ManuallyDrop<PoolRef<T>>,
  /// Whether [`Drop`] may return the connection.
  reusable: bool,
  /// Clock reading stamped by [`Self::mark_reusable`].
  last_used_ns: u64,
}

impl<T> PooledConn<T> {
  /// Borrows the leased connection.
  #[inline]
  pub fn conn(&self) -> &T {
    &self.conn
  }

  /// Mutably borrows the leased connection.
  #[inline]
  pub fn conn_mut(&mut self) -> &mut T {
    &mut self.conn
  }

  /// Marks the connection healthy and stamps the moment it goes idle.
  ///
  /// Pass the clock reading taken immediately before dropping the lease, since
  /// idle age is measured from this stamp rather than from the drop itself.
  /// Without this call the connection is discarded on drop.
  #[inline]
  pub fn mark_reusable(&mut self, now_ns: u64) {
    self.reusable = true;
    self.last_used_ns = now_ns;
  }

  /// Marks the connection unhealthy, so drop discards it.
  #[inline]
  pub fn mark_dirty(&mut self) {
    self.reusable = false;
  }

  /// Takes the connection out, leaving the pool untouched.
  #[inline]
  pub fn into_conn(self) -> T {
    let mut this = ManuallyDrop::new(self);
    // SAFETY: `this` is wrapped in `ManuallyDrop`, so `Drop` will not run
    // again; we drop `auth` and `pool` in place and move `conn` out once.
    unsafe {
      ManuallyDrop::drop(&mut this.auth);
      ManuallyDrop::drop(&mut this.pool);
      ManuallyDrop::take(&mut this.conn)
    }
  }
}

impl<T> Drop for PooledConn<T> {
  fn drop(&mut self) {
    if self.reusable {
      // SAFETY: `Drop` runs at most once, so none of `conn`, `pool`, or
      // `auth` have been taken or dropped before here.
      unsafe {
        let conn = ManuallyDrop::take(&mut self.conn);
        let pool = self.pool.upgrade();
        ManuallyDrop::drop(&mut self.pool);
        let auth = ManuallyDrop::take(&mut self.auth);
        if let Some(pool) = pool {
          let evicted = park_lease(pool, &auth, self.site_idx, conn, self.last_used_ns);
          drop(evicted);
        }
      }
      return;
    }
    // SAFETY: `Drop` runs at most once and `into_conn` suppresses `Drop`.
    unsafe {
      ManuallyDrop::drop(&mut self.conn);
      ManuallyDrop::drop(&mut self.auth);
      ManuallyDrop::drop(&mut self.pool);
    }
  }
}
