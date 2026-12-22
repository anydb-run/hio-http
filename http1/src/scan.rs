//! Shared incremental head scanner.
//!
//! Both directions of the wire protocol walk the head line by line: the CRLF
//! check, the blank line, the head-size limit, the field-count limit and the
//! line cursor are pure framing state, independent of whether the start line is
//! a request line or a status line. [`HeadScan`] owns that state and the one
//! decision order; a direction supplies only its start-line grammar, its
//! framing-field fold and its error constructors through [`HeadLine`].

use crate::find_lf;

/// Per-direction head grammar hooks driven by [`HeadScan`].
pub trait HeadLine {
  /// Value resolved once the blank line arrives.
  type Meta;
  /// Error of this direction.
  type Err;

  /// Parses one start line; `start` is its byte offset in the head buffer.
  fn start_line(&mut self, line: &[u8], start: usize) -> Result<(), Self::Err>;
  /// Parses one field line; `start` is its byte offset in the head buffer.
  fn field(&mut self, line: &[u8], start: usize) -> Result<(), Self::Err>;
  /// Resolves the head once `head_len` bytes, blank line included, arrived.
  fn finish(&mut self, head_len: usize) -> Result<Self::Meta, Self::Err>;
  /// Error for a head past a size or field-count limit.
  fn too_large(&self) -> Self::Err;
  /// Error for a line that does not end in CRLF.
  fn bare_lf(&self) -> Self::Err;
}

/// Incremental head scanner with an exclusive line cursor.
///
/// [`HeadScan::feed`] consumes one complete line per iteration, so a head that
/// arrives across short reads is visited once in total rather than once per
/// read. The cursor, both limits and the field count live here, so the
/// directions cannot drift apart on any of them.
pub struct HeadScan<D> {
  /// Direction-specific parser and error constructors.
  d: D,
  /// Bytes already consumed as complete lines.
  line_start: usize,
  /// End of the searched prefix: `line_start..scan_from` holds no line feed.
  ///
  /// Invariant: `line_start <= scan_from <= raw.len()`.
  scan_from: usize,
  /// Number of complete lines consumed so far.
  line_cnt: usize,
  /// Number of fields already parsed.
  header_cnt: usize,
  /// Largest accepted head.
  max_head_len: usize,
  /// Largest accepted field count.
  max_header_cnt: usize,
}

impl<D: HeadLine> HeadScan<D> {
  /// Starts a scan with a direction parser and both limits.
  pub const fn new(d: D, max_head_len: usize, max_header_cnt: usize) -> Self {
    Self {
      d,
      line_start: 0,
      scan_from: 0,
      line_cnt: 0,
      header_cnt: 0,
      max_head_len,
      max_header_cnt,
    }
  }

  /// Consumes every complete line in `raw` and returns the head once the blank
  /// line arrives.
  ///
  /// `raw` must start at the head start and may only grow between calls: every
  /// call resumes at the byte the previous call stopped at, so an unfinished
  /// tail line is searched for its line feed exactly once over the whole head.
  pub fn feed(&mut self, raw: &[u8]) -> Result<Option<D::Meta>, D::Err> {
    loop {
      let from = self.scan_from;
      debug_assert!((self.line_start..=raw.len()).contains(&from));
      let Some(rel) = find_lf(&raw[from..]) else {
        // Bytes past `from` are known to hold no line feed; the next call
        // resumes here. A trailing CR followed by a line feed in the next read
        // is still caught because the line feed itself is re-examined.
        self.scan_from = raw.len();
        return if raw.len() > self.max_head_len {
          Err(self.d.too_large())
        } else {
          Ok(None)
        };
      };
      let lf = from + rel;
      if lf == self.line_start || raw[lf - 1] != b'\r' {
        return Err(self.d.bare_lf());
      }
      let start = self.line_start;
      self.line_start = lf + 1;
      // `find_lf` stops at the first line feed, so only the next line is open.
      self.scan_from = lf + 1;
      // The only size check: a line that crosses the limit is never parsed.
      if self.line_start > self.max_head_len {
        return Err(self.d.too_large());
      }
      if self.line_cnt == 0 {
        self.d.start_line(&raw[start..lf - 1], start)?;
        self.line_cnt = 1;
        continue;
      }
      let line = &raw[start..lf - 1];
      if line.is_empty() {
        return self.d.finish(self.line_start).map(Some);
      }
      if self.header_cnt == self.max_header_cnt {
        return Err(self.d.too_large());
      }
      self.d.field(line, start)?;
      self.header_cnt += 1;
    }
  }
}

#[cfg(test)]
#[path = "../tests/unit/scan.rs"]
mod test;
