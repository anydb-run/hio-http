//! Per-core lock-free pool of reusable connections.
//!
//! The runtime is thread-per-core, so the pool is a plain
//! `Rc<RefCell<PoolInner<T>>>`: no atomic, no lock and no background daemon.
//! Idle connections are grouped by site in one `SmolAuth`-keyed map and
//! ordered from oldest to newest inside each site, which gives a most-recently
//! returned connection on every acquire and a globally oldest victim whenever a
//! limit is reached.
//!
//! Expired idle connections are swept either lazily on acquire or, once
//! [`ConnPool::register_current`] ran, by the executor's 1 Hz reclaim tick. The
//! registered hook holds the pool weakly, so a live hook never keeps a dead pool
//! alive, and the first tick after the pool is gone removes the hook itself.
//!
//! An indexed binary min-heap over the front of every non-empty queue names the
//! global victim without scanning the site map, so the total limit is enforced
//! with one root lookup and O(log S) sifts. Heap nodes carry a dense site index
//! instead of a site key, and the heap buffer never shrinks, so borrowing and
//! returning a connection allocates, frees and clones nothing once the pool ran
//! warm. Evicted connections travel in a fixed two-slot value, an emptied site
//! stays in the dense table for the reclaim sweep to recycle, and the cold
//! site-opening and stale-close branches stay out of line.

use core::time::Duration;

pub use self::{
  lease::{ConnPool, PooledConn},
  reclaim::PoolReclaim,
};

mod inner;
mod lease;
mod reclaim;

/// Default number of idle connections kept per site.
const DEFAULT_MAX_IDLE_PER_SITE: usize = 32;
/// Default number of idle connections kept across every site.
const DEFAULT_MAX_IDLE_TOTAL: usize = 64;
/// Default time an idle connection stays reusable.
const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(90);
/// Default number of multiplexed HTTP/2 sites kept per client.
const DEFAULT_MAX_H2_SITE: usize = 64;

/// Idle-connection policy of one [`ConnPool`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolCfg {
  /// Idle connections kept per site.
  max_idle_per_site: usize,
  /// Idle connections kept across every site.
  max_idle_total: usize,
  /// Time after which an idle connection is closed instead of reused.
  idle_timeout: Duration,
  /// Multiplexed HTTP/2 sites kept before the least used one is evicted.
  max_h2_site: usize,
}

impl PoolCfg {
  /// Policy with the crate defaults.
  #[inline]
  pub const fn new() -> Self {
    Self {
      max_idle_per_site: DEFAULT_MAX_IDLE_PER_SITE,
      max_idle_total: DEFAULT_MAX_IDLE_TOTAL,
      idle_timeout: DEFAULT_IDLE_TIMEOUT,
      max_h2_site: DEFAULT_MAX_H2_SITE,
    }
  }

  /// Idle connections kept per site.
  #[inline]
  pub const fn max_idle_per_site(&self) -> usize {
    self.max_idle_per_site
  }

  /// Idle connections kept across every site.
  #[inline]
  pub const fn max_idle_total(&self) -> usize {
    self.max_idle_total
  }

  /// Time after which an idle connection is closed instead of reused.
  #[inline]
  pub const fn idle_timeout(&self) -> Duration {
    self.idle_timeout
  }

  /// Multiplexed HTTP/2 sites kept before the least used one is evicted.
  #[inline]
  pub const fn max_h2_site(&self) -> usize {
    self.max_h2_site
  }

  /// Sets the per-site idle limit; zero disables idle reuse for every site.
  #[inline]
  pub const fn with_max_idle_per_site(mut self, cnt: usize) -> Self {
    self.max_idle_per_site = cnt;
    self
  }

  /// Sets the global idle limit; zero disables idle reuse.
  #[inline]
  pub const fn with_max_idle_total(mut self, cnt: usize) -> Self {
    self.max_idle_total = cnt;
    self
  }

  /// Sets the idle lifetime; zero closes a connection as soon as it is parked.
  #[inline]
  pub const fn with_idle_timeout(mut self, timeout: Duration) -> Self {
    self.idle_timeout = timeout;
    self
  }

  /// Sets how many multiplexed HTTP/2 sites are kept; zero disables HTTP/2
  /// connection reuse.
  #[inline]
  pub const fn with_max_h2_site(mut self, cnt: usize) -> Self {
    self.max_h2_site = cnt;
    self
  }

  /// Idle lifetime as nanoseconds for comparisons against clock readings.
  ///
  /// Saturates at `u64::MAX`; a timeout longer than a clock span therefore
  /// never expires.
  #[inline]
  pub(crate) const fn idle_timeout_ns(&self) -> u64 {
    crate::ns_saturating(self.idle_timeout)
  }
}

impl Default for PoolCfg {
  #[inline]
  fn default() -> Self {
    Self::new()
  }
}
