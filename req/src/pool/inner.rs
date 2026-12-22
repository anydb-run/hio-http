//! Pool state: site table, idle queues and the global LRU heap.

use std::collections::VecDeque;

use hio_exec::ReclaimSlot;
use ihash::{HashMap, HashMapExt};

use super::PoolCfg;
use crate::auth::SmolAuth;

/// One idle connection waiting for reuse.
pub(super) struct IdleEntry<T> {
  /// The parked connection.
  pub(super) conn: T,
  /// Clock reading of the moment it was returned.
  last_used_ns: u64,
}

/// One site of the pool: its idle queue and its global-LRU bookkeeping.
pub(super) struct SiteSlot<T> {
  /// Site key, kept next to the queue so eviction drops the map key without
  /// cloning it.
  auth: SmolAuth,
  /// Parked connections in stamp order.
  pub(super) idle_li: VecDeque<IdleEntry<T>>,
  /// Stable tie-breaker of this site inside the global LRU heap.
  order: u64,
  /// Stamp of the current front entry, cached to skip an unchanged heap update.
  front_stamp: Option<u64>,
  /// Position of this site's node inside [`PoolInner::lru_heap`].
  heap_pos: Option<usize>,
}

/// Node of the global LRU min-heap, ordered by `(stamp, order)`.
///
/// The heap holds one node per site that has at least one parked connection.
/// A node names its site by dense-table index instead of a cloned [`SmolAuth`],
/// so a borrow, a return or an eviction never touches the site key.
#[derive(Clone, Copy)]
pub(super) struct LruNode {
  /// Stamp of the front entry of the site.
  stamp: u64,
  /// Tie-breaker of the site when two fronts share a stamp.
  order: u64,
  /// Dense-table index of the site.
  site_idx: usize,
}

/// Outcome of one probe of a site's idle queue.
pub(super) enum IdleTake<T> {
  /// The newest idle connection is still fresh.
  Fresh(T),
  /// The oldest idle connection outlived the idle timeout.
  Stale(T),
  /// The site holds no idle connection.
  Empty,
}

/// Connections pushed out of the pool by one park.
///
/// A park evicts at most the oldest entry of its own site and then at most one
/// entry under the global limit, so two inline slots cover every case without
/// a heap allocation on the return path. The owning caller drops the slots
/// after the pool cell borrow ended, because a connection destructor may
/// re-enter the pool.
pub(super) struct Evicted<T> {
  /// First evicted connection, when one was pushed out.
  first: Option<T>,
  /// Second evicted connection, when both limits pushed one out.
  second: Option<T>,
}

impl<T> Evicted<T> {
  /// Empty eviction set.
  #[inline]
  const fn new() -> Self {
    Self {
      first: None,
      second: None,
    }
  }
}

impl<T> SiteSlot<T> {
  /// Adds `entry` while keeping the queue ordered from oldest to newest.
  ///
  /// A lease whose stamp was taken before an earlier return arrives out of
  /// order; it finds its place from the back instead of hiding an older entry
  /// behind a newer one, so every prefix scan in this module stays valid.
  fn park(&mut self, entry: IdleEntry<T>) {
    let stamp = entry.last_used_ns;
    if self
      .idle_li
      .back()
      .is_none_or(|back| back.last_used_ns <= stamp)
    {
      self.idle_li.push_back(entry);
      return;
    }
    let idx = self
      .idle_li
      .iter()
      .rposition(|slot| slot.last_used_ns <= stamp)
      .map_or(0, |pos| pos + 1);
    self.idle_li.insert(idx, entry);
  }
}

/// State behind the single-core cell of a pool.
///
/// Sites live in a dense `site_li` table so an LRU node can name a site with a
/// plain index, and `free_li` recycles the indices of removed sites. The index
/// into the global LRU is an indexed binary min-heap over the front stamp of
/// every non-empty site; it is updated in place and never shrinks, so the
/// borrow and return paths never allocate, free or clone a site key.
pub(super) struct PoolInner<T> {
  /// Idle policy.
  pub(super) cfg: PoolCfg,
  /// Dense-table index of every open site.
  site_map: HashMap<SmolAuth, usize>,
  /// Occupied site slots; a `None` entry is listed in `free_li`.
  pub(super) site_li: Vec<Option<SiteSlot<T>>>,
  /// Indices of removed slots, reused by the next [`Self::open_site`].
  free_li: Vec<usize>,
  /// Front entry of every non-empty site, ordered by `(stamp, order)`.
  ///
  /// The root names the globally oldest parked connection, so evicting it
  /// costs no scan of `site_map`. A node carries the site index, so the heap
  /// never owns a site key.
  pub(super) lru_heap: Vec<LruNode>,
  /// Total number of parked connections.
  pub(super) idle_cnt: usize,
  /// Next site tie-breaker handed out when a site is opened.
  next_order: u64,
  /// Registration owning the pool's 1 Hz sweep.
  pub(super) reclaim: ReclaimSlot,
}

impl<T> PoolInner<T> {
  /// Empty pool state with `cfg`.
  pub(super) fn new(cfg: PoolCfg) -> Self {
    Self {
      cfg,
      site_map: HashMap::new(),
      site_li: Vec::new(),
      free_li: Vec::new(),
      lru_heap: Vec::new(),
      idle_cnt: 0,
      next_order: 1,
      reclaim: ReclaimSlot::new(),
    }
  }

  /// Occupied slot at `idx`.
  ///
  /// Every index stored in `site_map` and `lru_heap` names an occupied slot, so
  /// the check never fails.
  #[inline]
  fn slot(&self, idx: usize) -> &SiteSlot<T> {
    self.site_li[idx]
      .as_ref()
      .expect("site index names an occupied slot")
  }

  /// Mutably occupied slot at `idx`.
  #[inline]
  fn slot_mut(&mut self, idx: usize) -> &mut SiteSlot<T> {
    self.site_li[idx]
      .as_mut()
      .expect("site index names an occupied slot")
  }

  /// Probes the idle queue of `auth` once, returning `(outcome, fresh_site_idx)`.
  pub(super) fn take_idle_indexed(
    &mut self,
    auth: &SmolAuth,
    now_ns: u64,
  ) -> (IdleTake<T>, Option<usize>) {
    let Some(&idx) = self.site_map.get(auth) else {
      return (IdleTake::Empty, None);
    };
    let Some(stamp) = self
      .slot(idx)
      .idle_li
      .front()
      .map(|entry| entry.last_used_ns)
    else {
      return (IdleTake::Empty, None);
    };
    let timeout_ns = self.cfg.idle_timeout_ns();
    let fresh = now_ns.saturating_sub(stamp) < timeout_ns;
    let entry = {
      let idle_li = &mut self.slot_mut(idx).idle_li;
      if fresh {
        idle_li.pop_back()
      } else {
        idle_li.pop_front()
      }
    };
    let Some(entry) = entry else {
      return (IdleTake::Empty, None);
    };
    self.idle_cnt -= 1;
    self.sync_front(idx);
    if fresh {
      (IdleTake::Fresh(entry.conn), Some(idx))
    } else {
      (IdleTake::Stale(entry.conn), None)
    }
  }

  /// Probes the idle queue of `auth` once.
  ///
  /// [`SiteSlot::park`] keeps every queue ordered by age, so only a prefix can
  /// be expired. When the oldest entry is expired it is handed back as
  /// [`IdleTake::Stale`] and the caller repeats the probe, which drains the
  /// expired prefix before yielding the fresh suffix at [`IdleTake::Fresh`].
  /// Expired connections are returned instead of dropped here, so the caller
  /// can release them after the cell borrow ended and a connection destructor
  /// may re-enter the pool.
  ///
  /// An emptied site stays in the table: the return and borrow paths never free
  /// its buffer, and the reclaim sweep or a later park reuses the entry.
  #[cfg(test)]
  pub(super) fn take_idle(&mut self, auth: &SmolAuth, now_ns: u64) -> IdleTake<T> {
    self.take_idle_indexed(auth, now_ns).0
  }

  /// Parks `conn` into an already-resolved site slot `idx`, enforcing idle limits.
  #[inline]
  fn put_idle_at(&mut self, idx: usize, conn: T, now_ns: u64) -> Evicted<T> {
    let cfg = self.cfg;
    let mut evicted = Evicted::new();
    let mut popped = false;
    {
      let slot = self.slot_mut(idx);
      if slot.idle_li.len() >= cfg.max_idle_per_site
        && let Some(entry) = slot.idle_li.pop_front()
      {
        evicted.first = Some(entry.conn);
        popped = true;
      }
      slot.park(IdleEntry {
        conn,
        last_used_ns: now_ns,
      });
    }
    self.sync_front(idx);
    if popped {
      self.idle_cnt -= 1;
    }
    self.idle_cnt += 1;
    // The invariant `idle_cnt <= max_idle_total` holds after every park, so a
    // park can overflow the global limit by exactly one entry and the branch
    // below never needs a second global victim.
    if self.idle_cnt > cfg.max_idle_total
      && let Some(conn) = self.evict_global_oldest()
    {
      evicted.second = Some(conn);
    }
    evicted
  }

  /// Parks `conn` using a cached `hint_idx` when still valid for `auth`.
  pub(super) fn put_idle_hint(
    &mut self,
    auth: &SmolAuth,
    hint_idx: Option<usize>,
    conn: T,
    now_ns: u64,
  ) -> Evicted<T> {
    let cfg = self.cfg;
    if cfg.max_idle_per_site == 0 || cfg.max_idle_total == 0 {
      let mut evicted = Evicted::new();
      evicted.first = Some(conn);
      return evicted;
    }
    let idx = match hint_idx {
      Some(idx)
        if self
          .site_li
          .get(idx)
          .and_then(Option::as_ref)
          .is_some_and(|slot| slot.auth == *auth) =>
      {
        idx
      }
      _ => match self.site_map.get(auth).copied() {
        Some(idx) => idx,
        None => self.open_site(auth.clone()),
      },
    };
    self.put_idle_at(idx, conn, now_ns)
  }

  /// Parks `conn`, then enforces the per-site and global idle limits.
  ///
  /// Returns the connections that no longer fit, so the caller can drop them
  /// outside the cell borrow. The eviction set is stack-resident, so the return
  /// path performs no heap allocation or release of its own.
  pub(super) fn put_idle(&mut self, auth: SmolAuth, conn: T, now_ns: u64) -> Evicted<T> {
    let cfg = self.cfg;
    if cfg.max_idle_per_site == 0 || cfg.max_idle_total == 0 {
      let mut evicted = Evicted::new();
      evicted.first = Some(conn);
      return evicted;
    }
    let idx = match self.site_map.get(&auth).copied() {
      Some(idx) => idx,
      None => self.open_site(auth),
    };
    self.put_idle_at(idx, conn, now_ns)
  }

  /// Opens the slot of a site that is not parked yet and returns its index.
  ///
  /// Kept out of line: inserting a new key may grow and reallocate the map and
  /// cloning the key is only needed here, so the allocation path never sits
  /// inside the borrow/return machine code.
  #[cold]
  #[inline(never)]
  fn open_site(&mut self, auth: SmolAuth) -> usize {
    let order = self.next_order;
    self.next_order += 1;
    let slot = SiteSlot {
      auth,
      idle_li: VecDeque::new(),
      order,
      front_stamp: None,
      heap_pos: None,
    };
    let idx = match self.free_li.pop() {
      Some(idx) => {
        debug_assert!(
          self.site_li[idx].is_none(),
          "a free index names a removed slot"
        );
        self.site_li[idx] = Some(slot);
        idx
      }
      None => {
        self.site_li.push(Some(slot));
        self.site_li.len() - 1
      }
    };
    let key = self.slot(idx).auth.clone();
    self.site_map.insert(key, idx);
    idx
  }

  /// Reindexes the front of site `idx` inside the global LRU heap.
  ///
  /// A queue keeps its entries ordered by stamp, so only its front can be the
  /// global victim. The site's node is updated in place, inserted once the
  /// front appears, or removed once the queue empties; every branch touches
  /// only `lru_heap` and the site's `heap_pos`, so no allocation and no site
  /// key clone reaches the borrow/return path.
  fn sync_front(&mut self, idx: usize) {
    let slot = self.slot(idx);
    let new_stamp = slot.idle_li.front().map(|entry| entry.last_used_ns);
    let old_stamp = slot.front_stamp;
    let order = slot.order;
    let heap_pos = slot.heap_pos;
    if old_stamp == new_stamp {
      return;
    }
    match (new_stamp, heap_pos) {
      (Some(stamp), Some(pos)) => {
        let old = self.lru_heap[pos].stamp;
        self.lru_heap[pos].stamp = stamp;
        if stamp < old {
          self.sift_up(pos);
        } else {
          self.sift_down(pos);
        }
      }
      (Some(stamp), None) => {
        let pos = self.heap_push(LruNode {
          stamp,
          order,
          site_idx: idx,
        });
        self.slot_mut(idx).heap_pos = Some(pos);
        self.sift_up(pos);
      }
      (None, Some(pos)) => self.heap_remove(pos),
      (None, None) => {}
    }
    self.slot_mut(idx).front_stamp = new_stamp;
  }

  /// Removes the oldest parked connection across every site.
  ///
  /// The heap root names the victim, so the removal is O(log S) and frees
  /// nothing. An emptied site stays in the table for the same reason as in
  /// [`Self::take_idle`], so this path never releases a queue buffer.
  fn evict_global_oldest(&mut self) -> Option<T> {
    let node = *self.lru_heap.first()?;
    let entry = self.site_li[node.site_idx]
      .as_mut()
      .and_then(|slot| slot.idle_li.pop_front())
      .expect("a heap node names a site with a front entry");
    self.idle_cnt -= 1;
    self.sync_front(node.site_idx);
    Some(entry.conn)
  }

  /// Removes every idle connection older than the configured timeout.
  ///
  /// Emptied sites leave the table and hand their index to `free_li`, so the
  /// next [`Self::open_site`] reuses the slot instead of growing the table.
  /// The sweep runs at 1 Hz or per idle timeout, never on the borrow/return
  /// path, so releasing a queue buffer here is expected.
  pub(super) fn evict_expired(&mut self, now_ns: u64) -> Vec<T> {
    let timeout_ns = self.cfg.idle_timeout_ns();
    let mut evicted_li = Vec::new();
    for idx in 0..self.site_li.len() {
      let Some(slot) = self.site_li[idx].as_mut() else {
        continue;
      };
      while let Some(front) = slot.idle_li.front() {
        if now_ns.saturating_sub(front.last_used_ns) < timeout_ns {
          break;
        }
        let Some(entry) = slot.idle_li.pop_front() else {
          break;
        };
        evicted_li.push(entry.conn);
      }
      let emptied = slot.idle_li.is_empty();
      self.sync_front(idx);
      if !emptied {
        continue;
      }
      // Drop the emptied site together with its map key; `sync_front` already
      // removed its heap node, so the index is free for reuse.
      let Some(slot) = self.site_li[idx].take() else {
        continue;
      };
      debug_assert!(slot.heap_pos.is_none(), "an empty site has no heap node");
      self.site_map.remove(&slot.auth);
      self.free_li.push(idx);
    }
    self.idle_cnt -= evicted_li.len();
    evicted_li
  }

  /// Appends `node` to the heap and returns its position.
  ///
  /// Capacity is grown out of line, so a warm heap never allocates here.
  #[inline]
  fn heap_push(&mut self, node: LruNode) -> usize {
    if self.lru_heap.len() == self.lru_heap.capacity() {
      grow_heap(&mut self.lru_heap);
    }
    let pos = self.lru_heap.len();
    self.lru_heap.push(node);
    pos
  }

  /// Removes the node at `pos` by swapping in the last node, then restoring
  /// the heap order.
  #[inline]
  fn heap_remove(&mut self, pos: usize) {
    let last = self.lru_heap.len() - 1;
    let removed_idx = self.lru_heap[pos].site_idx;
    self.lru_heap.swap(pos, last);
    self.lru_heap.pop();
    self.slot_mut(removed_idx).heap_pos = None;
    if pos == last {
      return;
    }
    self.set_heap_pos(pos);
    if pos > 0 && self.node_less(pos, (pos - 1) >> 1) {
      self.sift_up(pos);
    } else {
      self.sift_down(pos);
    }
  }

  /// Writes the position of the node at `pos` back into its site.
  #[inline]
  fn set_heap_pos(&mut self, pos: usize) {
    let idx = self.lru_heap[pos].site_idx;
    self.slot_mut(idx).heap_pos = Some(pos);
  }

  /// Whether the node at `a` orders before the node at `b`.
  #[inline]
  fn node_less(&self, a: usize, b: usize) -> bool {
    let a = self.lru_heap[a];
    let b = self.lru_heap[b];
    (a.stamp, a.order) < (b.stamp, b.order)
  }

  /// Swaps two nodes and records their new positions.
  #[inline]
  fn swap_node(&mut self, a: usize, b: usize) {
    self.lru_heap.swap(a, b);
    self.set_heap_pos(a);
    self.set_heap_pos(b);
  }

  /// Moves the node at `pos` towards the root until its parent orders first.
  fn sift_up(&mut self, mut pos: usize) {
    while pos > 0 {
      let parent = (pos - 1) >> 1;
      if !self.node_less(pos, parent) {
        break;
      }
      self.swap_node(pos, parent);
      pos = parent;
    }
  }

  /// Moves the node at `pos` towards the leaves until both children order last.
  fn sift_down(&mut self, mut pos: usize) {
    let len = self.lru_heap.len();
    loop {
      let left = (pos << 1) + 1;
      if left >= len {
        break;
      }
      let right = left + 1;
      let child = if right < len && self.node_less(right, left) {
        right
      } else {
        left
      };
      if !self.node_less(child, pos) {
        break;
      }
      self.swap_node(pos, child);
      pos = child;
    }
  }
}

/// Grows the LRU heap so the next push does not run the allocator inline.
///
/// The heap never shrinks, so this stays out of the borrow/return hot path
/// after a few warm-up rounds.
#[cold]
#[inline(never)]
fn grow_heap(heap: &mut Vec<LruNode>) {
  heap.reserve(1);
}

#[cfg(test)]
#[path = "../../tests/unit/pool.rs"]
mod test;
