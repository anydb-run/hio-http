//! Stream identifier space shared by the client and the server.

use crate::frame::MAX_STREAM_ID;

/// Identifier frontier of one HTTP/2 endpoint.
///
/// Every stream both endpoints use carries an odd identifier: the client opens
/// odd identifiers and the server accepts them. Even identifiers belong to the
/// peer-initiated direction, which this stack never uses, so they are always
/// idle. One type covers both sides; only the way the frontier advances differs,
/// through [`StreamId::alloc`] on the client and [`StreamId::accept`] on the
/// server.
#[derive(Debug, Clone, Copy)]
pub struct StreamId {
  /// First odd identifier that was not used yet, stored wider than the wire
  /// field so the frontier can pass `MAX_STREAM_ID` without wrapping.
  next: u64,
}

impl StreamId {
  /// Creates the frontier of a connection that used no identifier yet.
  #[must_use]
  pub const fn new() -> Self {
    Self { next: 1 }
  }

  /// Whether `id` names a stream that was never used.
  ///
  /// RFC 9113 section 5.1: a frame addressed to an idle stream is a connection
  /// error, so both endpoints reject one instead of opening it implicitly.
  #[inline]
  #[must_use]
  pub fn is_idle(&self, id: u32) -> bool {
    id % 2 == 0 || u64::from(id) >= self.next
  }

  /// Whether `id` was already used, including streams that closed since.
  #[inline]
  #[must_use]
  pub fn is_used(&self, id: u32) -> bool {
    u64::from(id) < self.next
  }

  /// Hands out the next identifier to open locally.
  ///
  /// Returns `None` once the 31-bit identifier space is spent.
  pub fn alloc(&mut self) -> Option<u32> {
    if self.next > u64::from(MAX_STREAM_ID) {
      return None;
    }
    let id = self.next as u32;
    self.next += 2;
    Some(id)
  }

  /// Records an identifier the peer opened, moving the frontier past it.
  pub fn accept(&mut self, id: u32) {
    self.next = u64::from(id) + 2;
  }

  /// Highest identifier used so far, zero before the first stream.
  ///
  /// A `GOAWAY` frame reports this value as the last stream it processed.
  #[must_use]
  pub fn last(&self) -> u32 {
    self.next.saturating_sub(2).min(u64::from(MAX_STREAM_ID)) as u32
  }
}

impl Default for StreamId {
  #[inline]
  fn default() -> Self {
    Self::new()
  }
}
