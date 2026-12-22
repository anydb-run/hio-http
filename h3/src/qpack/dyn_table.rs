//! Bounded QPACK dynamic table with ring eviction.
//!
//! Entries keep their absolute insertion index. Index zero of a field section
//! is the entry immediately before its base, so a lookup turns an absolute index
//! into one ring offset. Insertion evicts the oldest entries until the new entry
//! fits, which is what RFC 9204 requires once the table is full. An encoder
//! protects every entry an unacknowledged field section may still reference:
//! [`DynTable::insert_protected`] refuses to evict at or above that floor.

use std::collections::VecDeque;

use hio_buf::LocalBuf;

use super::ENTRY_OVERHEAD;

/// One dynamic table entry.
#[derive(Debug, Clone)]
pub struct Entry {
  /// Absolute insertion index; the first insertion is zero.
  pub abs: u64,
  /// Field name.
  pub name: LocalBuf,
  /// Field value.
  pub value: LocalBuf,
  /// Size charged against the table capacity.
  pub size: usize,
}

/// Dynamic table shared by every field section of one direction.
#[derive(Debug, Clone)]
pub struct DynTable {
  /// Current capacity in bytes.
  cap: usize,
  /// Bytes occupied by the live entries.
  size: usize,
  /// Entries from oldest to newest.
  entry_li: VecDeque<Entry>,
  /// Number of insertions ever performed.
  insert_cnt: u64,
  /// Number of entries evicted from the front.
  drop_cnt: u64,
}

impl DynTable {
  /// Creates an empty table with `cap` bytes of capacity.
  #[inline]
  pub fn new(cap: usize) -> Self {
    Self {
      cap,
      size: 0,
      entry_li: VecDeque::new(),
      insert_cnt: 0,
      drop_cnt: 0,
    }
  }

  /// Current capacity.
  #[inline]
  pub const fn cap(&self) -> usize {
    self.cap
  }

  /// Bytes charged to the table.
  #[inline]
  pub const fn size(&self) -> usize {
    self.size
  }

  /// Number of insertions ever performed.
  #[inline]
  pub const fn insert_cnt(&self) -> u64 {
    self.insert_cnt
  }

  /// Number of evicted entries.
  #[inline]
  pub const fn drop_cnt(&self) -> u64 {
    self.drop_cnt
  }

  /// Sets a new capacity, evicting the oldest entries first.
  ///
  /// Returns `false` when a capacity above the peer limit is requested; the
  /// caller maps that to a QPACK encoder-stream error.
  pub fn set_capacity(&mut self, cap: usize, max_cap: usize) -> bool {
    if cap > max_cap {
      return false;
    }
    self.cap = cap;
    while self.size > cap {
      self.evict_oldest();
    }
    true
  }

  /// Inserts one entry, evicting the oldest entries until it fits.
  ///
  /// Returns `false` when the entry alone exceeds the capacity; the caller then
  /// falls back to a literal field line.
  #[inline]
  pub fn insert(&mut self, name: impl Into<LocalBuf>, value: impl Into<LocalBuf>) -> bool {
    self.insert_protected(name.into(), value.into(), u64::MAX)
  }

  /// Inserts one entry while never evicting an entry at or above `floor`.
  ///
  /// `floor` is the lowest absolute index an unacknowledged field section may
  /// still reference. An entry below it is safe to reclaim; an entry at or above
  /// it makes the insertion fail so the encoder falls back to a literal.
  pub(crate) fn insert_protected(&mut self, name: LocalBuf, value: LocalBuf, floor: u64) -> bool {
    let size = name.len() + value.len() + ENTRY_OVERHEAD;
    if size > self.cap {
      return false;
    }
    while self.size + size > self.cap {
      let Some(front) = self.entry_li.front() else {
        return false;
      };
      if front.abs >= floor {
        return false;
      }
      self.evict_oldest();
    }
    let abs = self.insert_cnt;
    self.insert_cnt += 1;
    self.size += size;
    self.entry_li.push_back(Entry {
      abs,
      name,
      value,
      size,
    });
    true
  }

  /// Returns the entry at absolute index `abs`.
  #[inline]
  pub fn get(&self, abs: u64) -> Option<&Entry> {
    let front = self.entry_li.front()?.abs;
    if abs < front {
      return None;
    }
    let idx = usize::try_from(abs - front).ok()?;
    self.entry_li.get(idx)
  }

  /// Returns the entry at `idx` positions before the newest insertion (zero is
  /// the newest).
  #[inline]
  pub fn get_rel(&self, idx: u64) -> Option<&Entry> {
    if idx >= self.insert_cnt {
      return None;
    }
    self.get(self.insert_cnt - 1 - idx)
  }

  /// Finds the newest entry whose name and value both match.
  pub fn find_exact(&self, name: &[u8], value: &[u8]) -> Option<u64> {
    self
      .entry_li
      .iter()
      .rev()
      .find(|entry| entry.name.as_slice() == name && entry.value.as_slice() == value)
      .map(|entry| entry.abs)
  }

  /// Finds the newest entry whose name matches.
  pub fn find_name(&self, name: &[u8]) -> Option<u64> {
    self
      .entry_li
      .iter()
      .rev()
      .find(|entry| entry.name.as_slice() == name)
      .map(|entry| entry.abs)
  }

  /// Drops the oldest entry.
  fn evict_oldest(&mut self) {
    if let Some(entry) = self.entry_li.pop_front() {
      self.size -= entry.size;
      self.drop_cnt += 1;
    }
  }
}
