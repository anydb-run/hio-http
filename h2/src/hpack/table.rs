//! RFC 7541 static table and bounded dynamic table.

use hio_buf::LocalBufMut;
use ihash::hash32;

use super::{ENTRY_OVERHEAD, HpackError, MAX_DYNAMIC_TABLE_SIZE, Result};

/// Dynamic table size above [`MAX_DYNAMIC_TABLE_SIZE`].
const TXT_TABLE_MAX: &str = "HPACK dynamic table size exceeds 4096";

/// RFC 7541 Appendix A static table, indexed from zero for entry one.
pub(crate) const STATIC_TABLE: [(&str, &str); 61] = [
  (":authority", ""),
  (":method", "GET"),
  (":method", "POST"),
  (":path", "/"),
  (":path", "/index.html"),
  (":scheme", "http"),
  (":scheme", "https"),
  (":status", "200"),
  (":status", "204"),
  (":status", "206"),
  (":status", "304"),
  (":status", "400"),
  (":status", "404"),
  (":status", "500"),
  ("accept-charset", ""),
  ("accept-encoding", "gzip, deflate"),
  ("accept-language", ""),
  ("accept-ranges", ""),
  ("accept", ""),
  ("access-control-allow-origin", ""),
  ("age", ""),
  ("allow", ""),
  ("authorization", ""),
  ("cache-control", ""),
  ("content-disposition", ""),
  ("content-encoding", ""),
  ("content-language", ""),
  ("content-length", ""),
  ("content-location", ""),
  ("content-range", ""),
  ("content-type", ""),
  ("cookie", ""),
  ("date", ""),
  ("etag", ""),
  ("expect", ""),
  ("expires", ""),
  ("from", ""),
  ("host", ""),
  ("if-match", ""),
  ("if-modified-since", ""),
  ("if-none-match", ""),
  ("if-range", ""),
  ("if-unmodified-since", ""),
  ("last-modified", ""),
  ("link", ""),
  ("location", ""),
  ("max-forwards", ""),
  ("proxy-authenticate", ""),
  ("proxy-authorization", ""),
  ("range", ""),
  ("referer", ""),
  ("refresh", ""),
  ("retry-after", ""),
  ("server", ""),
  ("set-cookie", ""),
  ("strict-transport-security", ""),
  ("transfer-encoding", ""),
  ("user-agent", ""),
  ("vary", ""),
  ("via", ""),
  ("www-authenticate", ""),
];
/// Static table index of `name`, or `None` when the name is absent.
///
/// The `match` compiles to a jump table or a few comparisons, so this costs no
/// scan of [`STATIC_TABLE`].
pub(crate) fn static_index(name: &str) -> Option<usize> {
  let idx = match name {
    ":authority" => 1,
    ":method" => 2,
    ":path" => 4,
    ":scheme" => 6,
    ":status" => 8,
    "accept-charset" => 15,
    "accept-encoding" => 16,
    "accept-language" => 17,
    "accept-ranges" => 18,
    "accept" => 19,
    "access-control-allow-origin" => 20,
    "age" => 21,
    "allow" => 22,
    "authorization" => 23,
    "cache-control" => 24,
    "content-disposition" => 25,
    "content-encoding" => 26,
    "content-language" => 27,
    "content-length" => 28,
    "content-location" => 29,
    "content-range" => 30,
    "content-type" => 31,
    "cookie" => 32,
    "date" => 33,
    "etag" => 34,
    "expect" => 35,
    "expires" => 36,
    "from" => 37,
    "host" => 38,
    "if-match" => 39,
    "if-modified-since" => 40,
    "if-none-match" => 41,
    "if-range" => 42,
    "if-unmodified-since" => 43,
    "last-modified" => 44,
    "link" => 45,
    "location" => 46,
    "max-forwards" => 47,
    "proxy-authenticate" => 48,
    "proxy-authorization" => 49,
    "range" => 50,
    "referer" => 51,
    "refresh" => 52,
    "retry-after" => 53,
    "server" => 54,
    "set-cookie" => 55,
    "strict-transport-security" => 56,
    "transfer-encoding" => 57,
    "user-agent" => 58,
    "vary" => 59,
    "via" => 60,
    "www-authenticate" => 61,
    _ => return None,
  };
  Some(idx)
}

/// Resolves the exact pair and the first static index of the name in one dispatch.
///
/// Entries with the same name are contiguous in [`STATIC_TABLE`], so the name
/// lookup finds the first entry and the value check walks only that run.
pub(crate) fn static_lookup(name: &str, val: &str) -> (Option<usize>, Option<usize>) {
  let Some(first) = static_index(name) else {
    return (None, None);
  };
  let exact = STATIC_TABLE[first - 1..]
    .iter()
    .take_while(|(entry_name, _)| *entry_name == name)
    .position(|(_, entry_val)| *entry_val == val)
    .map(|rel| first + rel);
  (exact, Some(first))
}

/// Static table index of the exact `(name, value)` pair, if one exists.
#[cfg(test)]
pub(crate) fn static_match(name: &str, val: &str) -> Option<usize> {
  static_lookup(name, val).0
}

/// Returns static table entry `idx`, which is one-based.
pub(crate) fn static_entry(idx: usize) -> Option<(&'static str, &'static str)> {
  idx
    .checked_sub(1)
    .and_then(|rel| STATIC_TABLE.get(rel))
    .copied()
}

/// Largest number of live entries: [`ENTRY_OVERHEAD`] is the smallest size.
const DYN_CAP: usize = MAX_DYNAMIC_TABLE_SIZE / ENTRY_OVERHEAD;

/// Name-index bucket count, a power of two so the mask is cheap.
const NAME_BUCKET_CNT: usize = 256;

/// Empty bucket head or chain link.
const SLOT_NONE: u16 = u16::MAX;

/// Compact descriptor of one dynamic table entry.
#[derive(Debug, Clone, Copy)]
struct DynSlot {
  /// Name offset relative to the live window of the storage buffer.
  off: u32,
  /// RFC 7541 accounting size of the entry.
  size: u32,
  /// Name byte count.
  name_len: u16,
  /// Value byte count.
  val_len: u16,
  /// Name-index bucket of the entry, recorded at insert time.
  bucket: u8,
  /// Older slot with the same name hash, or [`SLOT_NONE`].
  next_same: u16,
}

/// Value of a vacant slot.
const EMPTY_SLOT: DynSlot = DynSlot {
  off: 0,
  size: 0,
  name_len: 0,
  val_len: 0,
  bucket: 0,
  next_same: SLOT_NONE,
};

/// FIFO ring of dynamic table entries backed by one byte buffer.
///
/// Slots keep stable indices in a fixed ring, so a 256-slot name index can
/// address them directly and both lookups walk one hash chain instead of every
/// live entry.
pub(crate) struct DynTable {
  /// Largest size the table may reach.
  max_size: usize,
  /// Current RFC 7541 size of every entry.
  size: usize,
  /// First live byte inside `buf`.
  head_off: usize,
  /// Entry bytes, oldest first.
  buf: LocalBufMut,
  /// Entry descriptors, oldest first from `head`.
  slot_li: [DynSlot; DYN_CAP],
  /// Ring index of the oldest live entry.
  head: usize,
  /// Number of live entries.
  len: usize,
  /// Newest slot index of every name-hash bucket, or [`SLOT_NONE`].
  bucket: [u16; NAME_BUCKET_CNT],
}

/// Name and value bytes of one header entry.
type HeaderPair<'a> = (&'a [u8], &'a [u8]);

/// Bucket of `name`, taken from its low hash bits.
#[inline]
fn name_bucket(name: &[u8]) -> usize {
  hash32(name) as usize & (NAME_BUCKET_CNT - 1)
}

impl DynTable {
  /// Creates a table with the full 4 KB budget.
  pub fn new() -> Self {
    // [`MAX_DYNAMIC_TABLE_SIZE`] is the largest accepted ceiling, so building
    // directly cannot fail and no fallback branch is reachable.
    let mut table = Self::empty();
    table.max_size = MAX_DYNAMIC_TABLE_SIZE;
    table
  }

  /// Creates a table with an explicit ceiling.
  ///
  /// # Errors
  ///
  /// Rejects a ceiling above [`MAX_DYNAMIC_TABLE_SIZE`].
  #[cfg(test)]
  pub fn with_max_size(max: usize) -> Result<Self> {
    if max > MAX_DYNAMIC_TABLE_SIZE {
      return Err(HpackError(TXT_TABLE_MAX));
    }
    let mut table = Self::empty();
    table.max_size = max;
    Ok(table)
  }

  /// Creates an empty table that accepts no entry until a size is set.
  fn empty() -> Self {
    Self {
      max_size: 0,
      size: 0,
      head_off: 0,
      buf: LocalBufMut::new(),
      slot_li: [EMPTY_SLOT; DYN_CAP],
      head: 0,
      len: 0,
      bucket: [SLOT_NONE; NAME_BUCKET_CNT],
    }
  }

  /// Current size ceiling.
  pub fn max_size(&self) -> usize {
    self.max_size
  }

  /// Current RFC 7541 size of every live entry.
  pub fn size(&self) -> usize {
    self.size
  }

  /// Number of live entries.
  pub fn entry_cnt(&self) -> usize {
    self.len
  }

  /// Replaces the size ceiling and evicts until the table fits.
  ///
  /// # Errors
  ///
  /// Rejects a ceiling above [`MAX_DYNAMIC_TABLE_SIZE`].
  pub fn set_max_size(&mut self, max: usize) -> Result<()> {
    if max > MAX_DYNAMIC_TABLE_SIZE {
      return Err(HpackError(TXT_TABLE_MAX));
    }
    self.set_ceiling(max);
    Ok(())
  }

  /// Replaces the ceiling with one already clamped to [`MAX_DYNAMIC_TABLE_SIZE`].
  pub(crate) fn set_ceiling(&mut self, max: usize) {
    self.max_size = max;
    while self.size > self.max_size {
      self.evict();
    }
  }

  /// Drops every entry.
  pub fn clear(&mut self) {
    self.len = 0;
    self.head = 0;
    self.size = 0;
    self.head_off = 0;
    self.buf.clear();
    self.bucket = [SLOT_NONE; NAME_BUCKET_CNT];
  }

  /// Inserts `(name, value)` as the newest entry.
  pub fn insert(&mut self, name: &[u8], val: &[u8]) {
    let entry_size = name.len() + val.len() + ENTRY_OVERHEAD;
    if entry_size > self.max_size {
      // RFC 7541 section 4.4: an entry that cannot fit empties the table.
      self.clear();
      return;
    }
    while self.size + entry_size > self.max_size {
      self.evict();
    }
    self.compact();
    let off = self.buf.len();
    self.buf.put_slice(name);
    self.buf.put_slice(val);
    // The accounting size and the per-entry limits keep both lengths and the
    // live offset far below `u32::MAX`.
    let idx = (self.head + self.len) % DYN_CAP;
    let bucket = name_bucket(name);
    self.slot_li[idx] = DynSlot {
      off: off as u32,
      size: entry_size as u32,
      name_len: name.len() as u16,
      val_len: val.len() as u16,
      bucket: bucket as u8,
      next_same: self.bucket[bucket],
    };
    self.bucket[bucket] = idx as u16;
    self.size += entry_size;
    self.len += 1;
  }

  /// Borrows entry `rel`, where zero is the newest one.
  pub fn get(&self, rel: usize) -> Option<HeaderPair<'_>> {
    // `rel + 1` is computed under `checked_add` first, so a huge `rel` cannot
    // overflow before the subtraction runs.
    let pos = self.len.checked_sub(rel.checked_add(1)?)?;
    self.entry_of(&self.slot_li[(self.head + pos) % DYN_CAP])
  }

  /// Resolves the exact-pair and name-only matches in one bucket walk.
  ///
  /// Both positions are relative to the newest entry, matching [`Self::get`].
  pub fn find_pair(&self, name: &[u8], val: &[u8]) -> (Option<usize>, Option<usize>) {
    let mut exact = None;
    let mut by_name = None;
    let mut cur = self.bucket[name_bucket(name)];
    while cur != SLOT_NONE {
      let idx = cur as usize;
      let slot = &self.slot_li[idx];
      if let Some((cur_name, cur_val)) = self.entry_of(slot)
        && cur_name == name
      {
        let rel = self.rel_of(idx);
        by_name.get_or_insert(rel);
        if exact.is_none() && cur_val == val {
          exact = Some(rel);
          // The chain is newest first, so `by_name` is already settled.
          break;
        }
      }
      cur = slot.next_same;
    }
    (exact, by_name)
  }

  /// Offset of a live slot from the newest entry.
  #[inline]
  fn rel_of(&self, idx: usize) -> usize {
    let pos = (idx + DYN_CAP - self.head) % DYN_CAP;
    self.len - 1 - pos
  }

  /// Borrows the bytes of one descriptor.
  fn entry_of(&self, slot: &DynSlot) -> Option<HeaderPair<'_>> {
    let raw = self.buf.as_slice();
    let start = slot.off as usize;
    let name_end = start + usize::from(slot.name_len);
    let val_end = name_end + usize::from(slot.val_len);
    raw.get(start..name_end).zip(raw.get(name_end..val_end))
  }

  /// Removes the oldest entry.
  fn evict(&mut self) {
    if self.len == 0 {
      return;
    }
    let idx = self.head;
    let slot = self.slot_li[idx];
    self.unlink(idx, slot);
    self.size -= slot.size as usize;
    self.head_off += usize::from(slot.name_len) + usize::from(slot.val_len);
    self.slot_li[idx] = EMPTY_SLOT;
    self.head = (self.head + 1) % DYN_CAP;
    self.len -= 1;
    if self.len == 0 {
      self.clear();
    }
  }

  /// Removes slot `idx` from its name-hash chain.
  ///
  /// Eviction always drops the globally oldest entry, which is the tail of its
  /// chain, so the walk only crosses the live entries of one bucket and a
  /// predecessor always exists once the head no longer matches.
  fn unlink(&mut self, idx: usize, slot: DynSlot) {
    let bucket = usize::from(slot.bucket);
    let mut cur = self.bucket[bucket] as usize;
    if cur == idx {
      self.bucket[bucket] = slot.next_same;
      return;
    }
    while self.slot_li[cur].next_same as usize != idx {
      cur = self.slot_li[cur].next_same as usize;
    }
    self.slot_li[cur].next_same = slot.next_same;
  }

  /// Moves the live window to the front of the buffer once the retired prefix
  /// grew past one table's worth of bytes.
  fn compact(&mut self) {
    if self.head_off == 0 {
      return;
    }
    if self.len == 0 {
      self.clear();
      return;
    }
    if self.head_off < MAX_DYNAMIC_TABLE_SIZE {
      return;
    }
    let mut next = LocalBufMut::with_cap(self.buf.len() - self.head_off);
    next.put_slice(&self.buf.as_slice()[self.head_off..]);
    self.buf = next;
    let shift = self.head_off as u32;
    for pos in 0..self.len {
      self.slot_li[(self.head + pos) % DYN_CAP].off -= shift;
    }
    self.head_off = 0;
  }
}

impl Default for DynTable {
  #[inline]
  fn default() -> Self {
    Self::new()
  }
}
