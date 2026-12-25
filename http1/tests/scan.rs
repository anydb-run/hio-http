//! Incremental head scanner behaviour over fragmented reads.

use hio_http1::{HeadLine, HeadScan};

/// Direction parser that records parsed lines and reports head length.
#[derive(Default)]
struct Probe {
  line_cnt: usize,
  field_cnt: usize,
}

impl HeadLine for Probe {
  type Meta = (usize, usize, usize);
  type Err = &'static str;

  fn start_line(&mut self, _line: &[u8], _start: usize) -> Result<(), &'static str> {
    self.line_cnt += 1;
    Ok(())
  }

  fn field(&mut self, _line: &[u8], _start: usize) -> Result<(), &'static str> {
    self.field_cnt += 1;
    Ok(())
  }

  fn finish(&mut self, head_len: usize) -> Result<Self::Meta, &'static str> {
    Ok((head_len, self.line_cnt, self.field_cnt))
  }

  fn too_large(&self) -> &'static str {
    "too_large"
  }

  fn bare_lf(&self) -> &'static str {
    "bare_lf"
  }
}

/// Feeds `raw` one byte at a time and returns the decoded metadata.
fn feed_bytewise(raw: &[u8]) -> (usize, usize, usize) {
  let mut scan = HeadScan::new(Probe::default(), raw.len(), 8);
  for end in 1..=raw.len() {
    if let Some(meta) = scan.feed(&raw[..end]).expect("valid head") {
      assert_eq!(meta.0, end, "head completed early");
      return meta;
    }
  }
  panic!("head never completed");
}

#[test]
fn bytewise_feed_matches_one_shot_feed() {
  let raw = b"HTTP/1.1 200 OK\r\nX-A: 1\r\nX-B: 22\r\n\r\n";

  let mut one = HeadScan::new(Probe::default(), raw.len(), 8);
  let one_meta = one
    .feed(raw)
    .expect("valid head")
    .expect("head complete in one call");
  assert_eq!(one_meta, (raw.len(), 1, 2));

  let byte_meta = feed_bytewise(raw);
  assert_eq!(byte_meta, one_meta);
}

#[test]
fn a_long_line_survives_bytewise_feed() {
  let mut raw = Vec::from(&b"HTTP/1.1 200 OK\r\nX-Long: "[..]);
  raw.resize(raw.len() + 512, b'a');
  raw.extend_from_slice(b"\r\n\r\n");

  let (head_len, line_cnt, field_cnt) = feed_bytewise(&raw);
  assert_eq!(head_len, raw.len());
  assert_eq!(line_cnt, 1);
  assert_eq!(field_cnt, 1);
}

#[test]
fn a_crlf_split_across_reads_is_still_one_line() {
  let raw = b"HTTP/1.1 200 OK\r\nX-A: 1\r\n\r\n";
  let mut scan = HeadScan::new(Probe::default(), raw.len(), 8);
  let split = raw.len() - 3;
  assert_eq!(raw[split - 1], b'\r');
  assert!(scan.feed(&raw[..split]).expect("valid prefix").is_none());
  let (head_len, _, field_cnt) = scan
    .feed(raw)
    .expect("valid head")
    .expect("head completes once the LF arrives");
  assert_eq!(head_len, raw.len());
  assert_eq!(field_cnt, 1);
}

#[test]
fn a_bare_lf_is_rejected_after_a_resumed_scan() {
  let raw = b"HTTP/1.1 200 OK\r\nX-A: 1\n\r\n";
  let mut scan = HeadScan::new(Probe::default(), raw.len(), 8);
  let split = raw.len() - 3;
  assert_eq!(raw[split], b'\n');
  assert!(scan.feed(&raw[..split]).expect("valid prefix").is_none());
  assert_eq!(scan.feed(raw), Err("bare_lf"));
}
