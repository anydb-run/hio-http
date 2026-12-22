//! Head scanner cursor behaviour.
//!
//! The scan start is the only state that keeps the head linear over short
//! reads: if it reset to the line start, a line of `L` bytes arriving one byte
//! per read would be searched `L * (L + 1) / 2` times. These cases count the
//! bytes handed to each search instead of measuring wall-clock time.

use super::{HeadLine, HeadScan};

/// Direction parser that accepts any line and reports the head length.
struct Probe;

impl HeadLine for Probe {
  type Meta = usize;
  type Err = ();

  fn start_line(&mut self, _line: &[u8], _start: usize) -> Result<(), ()> {
    Ok(())
  }

  fn field(&mut self, _line: &[u8], _start: usize) -> Result<(), ()> {
    Ok(())
  }

  fn finish(&mut self, head_len: usize) -> Result<usize, ()> {
    Ok(head_len)
  }

  fn too_large(&self) {}

  fn bare_lf(&self) {}
}

/// Feeds `raw` one byte at a time and returns the head length together with the
/// number of bytes the line searches looked at.
fn feed_bytewise(raw: &[u8]) -> (usize, usize) {
  let mut scan = HeadScan::new(Probe, raw.len(), 8);
  let mut searched = 0usize;
  for end in 1..=raw.len() {
    // The scan resumes exactly where the previous call stopped, so the bytes
    // searched by every call add up to the input length instead of its square.
    assert_eq!(scan.scan_from, searched, "restarted at {end}");
    searched += end - scan.scan_from;
    if let Some(head_len) = scan.feed(&raw[..end]).expect("valid head") {
      assert_eq!(head_len, end, "head completed early");
      return (head_len, searched);
    }
  }
  panic!("head never completed");
}

#[test]
fn bytewise_feed_matches_one_shot_feed() {
  let raw = b"HTTP/1.1 200 OK\r\nX-A: 1\r\nX-B: 22\r\n\r\n";

  let mut one = HeadScan::new(Probe, raw.len(), 8);
  let head_len = one
    .feed(raw)
    .expect("valid head")
    .expect("head complete in one call");
  assert_eq!(head_len, raw.len());

  let (piece_len, searched) = feed_bytewise(raw);
  assert_eq!(piece_len, head_len);
  assert_eq!(searched, raw.len(), "a byte was searched more than once");
}

#[test]
fn a_long_line_is_searched_once_over_the_whole_head() {
  // A 512-byte field line, one byte per read: the naive rescan would visit
  // about 131k bytes, the resumed scan exactly 512.
  let mut raw = Vec::from(&b"HTTP/1.1 200 OK\r\nX-Long: "[..]);
  raw.resize(raw.len() + 512, b'a');
  raw.extend_from_slice(b"\r\n\r\n");

  let (head_len, searched) = feed_bytewise(&raw);
  assert_eq!(head_len, raw.len());
  assert_eq!(searched, raw.len(), "the long line was rescanned");
}

#[test]
fn a_crlf_split_across_reads_is_still_one_line() {
  let raw = b"HTTP/1.1 200 OK\r\nX-A: 1\r\n\r\n";
  let mut scan = HeadScan::new(Probe, raw.len(), 8);
  // Stop right after the CR of the last field line, then deliver the LF alone:
  // the resumed scan starts at the LF and still sees the CR behind it.
  let split = raw.len() - 3;
  assert_eq!(raw[split - 1], b'\r');
  assert!(scan.feed(&raw[..split]).expect("valid prefix").is_none());
  assert_eq!(scan.scan_from, split);
  let head_len = scan
    .feed(raw)
    .expect("valid head")
    .expect("head completes once the LF arrives");
  assert_eq!(head_len, raw.len());
}

#[test]
fn a_bare_lf_is_rejected_after_a_resumed_scan() {
  let raw = b"HTTP/1.1 200 OK\r\nX-A: 1\n\r\n";
  let mut scan = HeadScan::new(Probe, raw.len(), 8);
  // The first read stops right before the bare LF, so a resumed scan finds it.
  let split = raw.len() - 3;
  assert_eq!(raw[split], b'\n');
  assert!(scan.feed(&raw[..split]).expect("valid prefix").is_none());
  assert_eq!(scan.scan_from, split);
  assert_eq!(scan.feed(raw), Err(()));
}
