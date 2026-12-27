//! SIMD scanner, parser, chunked decoder and encoder behaviour of `hio_req`.
//!
//! The transport is an in-memory mock that hands out at most `frag` bytes per
//! read and records every write, so fragmentation and the two-slice encoder are
//! exercised without a socket. Every test runs under Miri's strict provenance.

use core::slice::from_raw_parts;
use std::{
  io::{Error, ErrorKind},
  ptr::copy_nonoverlapping,
};

use hio_http_base::grammar::{has_bad_ctl, has_bad_field_ctl, is_tchar, is_token};
use hio_http1::{BodyMode, FrameErr, H1Cfg, TXT_BARE_LF, find_colon, find_lf};
use hio_req::{H1Conn, Head, ReqError, Version};
use hio_test_support::block_on;
use hio_trait::{
  AsyncReadRent, AsyncReadRentVec, AsyncWriteRent, AsyncWriteRentVec, BufResult, IoBuf, IoBufMut,
  IoError, IoResult, IoSliceRaw, IoVecBuf, IoVecBufMut,
};

/// Every byte the RFC 9110 token grammar accepts, plus the empty case.
const TOKEN_BYTE: &[u8] =
  b"!#$%&'*+-.^_`|~0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// In-memory transport that fragments reads and records writes.
struct MockIo {
  /// Bytes the read half offers.
  src: Vec<u8>,
  /// Bytes already read from `src`.
  pos: usize,
  /// Largest slice one read may return.
  frag: usize,
  /// Bytes the write half accepted.
  out: Vec<u8>,
}

impl MockIo {
  /// Builds a transport over `src` that returns at most `frag` bytes per read.
  fn new(src: &[u8], frag: usize) -> Self {
    Self {
      src: src.to_vec(),
      pos: 0,
      frag,
      out: Vec::new(),
    }
  }
}

impl AsyncReadRent for MockIo {
  async fn read<B: IoBufMut>(&mut self, mut buf: B) -> BufResult<usize, B> {
    let left = self.src.len() - self.pos;
    if left == 0 {
      return (Ok(0), buf);
    }
    let take = left.min(self.frag.max(1)).min(buf.buf_cap());
    if take == 0 {
      return (Ok(0), buf);
    }
    // SAFETY: the copy below initializes exactly the first `take` bytes, which
    // `set_len` publishes.
    let dst = unsafe { buf.as_uninit().as_mut_ptr().cast::<u8>() };
    // SAFETY: `take` readable bytes start at `self.pos` inside `src`, and it
    // does not exceed the writable capacity of `buf`.
    unsafe { copy_nonoverlapping(self.src.as_ptr().add(self.pos), dst, take) };
    // SAFETY: the copy above initialized exactly the first `take` bytes.
    unsafe { buf.set_len(take) };
    self.pos += take;
    (Ok(take), buf)
  }
}

impl AsyncReadRentVec for MockIo {
  async fn read_vec<B: IoVecBufMut>(&mut self, buf: B) -> BufResult<usize, B> {
    (
      Err(IoError::from(Error::new(
        ErrorKind::Unsupported,
        "read_vec",
      ))),
      buf,
    )
  }
}

impl AsyncWriteRent for MockIo {
  async fn write<B: IoBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    self.out.extend_from_slice(buf.as_init());
    (Ok(buf.buf_len()), buf)
  }

  async fn flush(&mut self) -> IoResult<()> {
    Ok(())
  }

  async fn shutdown(&mut self) -> IoResult<()> {
    Ok(())
  }
}

impl AsyncWriteRentVec for MockIo {
  async fn write_vec<B: IoVecBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    let mut entry_li = [IoSliceRaw::EMPTY; 4];
    let (raw, cnt) = buf.into_raw_vec(&mut entry_li);
    let mut total = 0usize;
    for entry in &entry_li[..cnt] {
      if entry.len == 0 {
        continue;
      }
      // SAFETY: the entry came from `IoBuf::into_raw` on a live element whose
      // owner token is `raw`, so it covers `entry.len` readable bytes.
      let part = unsafe { from_raw_parts(entry.ptr, entry.len) };
      self.out.extend_from_slice(part);
      total += entry.len;
    }
    // SAFETY: `raw` came from the matching `into_raw_vec` call on `B` and has
    // not been restored.
    (Ok(total), unsafe { B::from_raw(raw) })
  }
}

/// Parses one complete head with the default limits.
fn parse_with(raw: &[u8], is_head: bool) -> hio_req::Result<Head> {
  let frag = raw.len().max(1);
  let mut conn = H1Conn::new(MockIo::new(raw, frag));
  block_on(conn.read_head(is_head))
}

/// Parses one complete response head with the default limits.
fn parse(raw: &[u8]) -> hio_req::Result<Head> {
  parse_with(raw, false)
}

/// Asserts that `raw` is rejected as a smuggling attempt.
#[track_caller]
fn assert_smuggle(raw: &[u8]) {
  assert!(
    matches!(parse(raw), Err(ReqError::Smuggling(_))),
    "not rejected: {}",
    String::from_utf8_lossy(raw)
  );
}

/// Reads a whole body through the streaming interface.
fn drain_body(conn: &mut H1Conn<MockIo>) -> Vec<u8> {
  let mut out = Vec::new();
  while let Some(part) = block_on(conn.read_body_chunk()).expect("body step") {
    let cnt = part.len();
    out.extend_from_slice(part);
    conn.consume_body(cnt);
  }
  out
}

// ---------------------------------------------------------------------------
// SIMD scanner kernel
// ---------------------------------------------------------------------------

#[test]
fn find_byte_matches_oracle_for_every_byte() {
  for val in 0u8..=255 {
    let raw = [val; 41];
    let lf = if val == b'\n' { Some(0) } else { None };
    assert_eq!(find_lf(&raw), lf, "byte {val:#04x}");
    let colon = if val == b':' { Some(0) } else { None };
    assert_eq!(find_colon(&raw), colon, "byte {val:#04x}");
  }
}

#[test]
fn find_byte_matches_oracle_at_every_offset() {
  for off in 0..=64usize {
    for tail in 0..=16usize {
      let mut raw = vec![0xA5u8; off + 1 + 13 + tail];
      raw[off + 13] = b'\n';
      assert_eq!(find_lf(&raw[off..]), Some(13), "off {off} tail {tail}");
      assert_eq!(find_lf(&raw[off..off + 13]), None);
      raw[off + 13] = b':';
      assert_eq!(find_colon(&raw[off..]), Some(13));
      assert_eq!(find_colon(&raw[off..off + 13]), None);
    }
  }
}

#[test]
fn find_byte_matches_oracle_with_noise_lane() {
  for val in 0u8..=255 {
    for off in 0..8usize {
      let mut raw = [val; 32];
      raw[off + 8] = b'\n';
      let expect = if val == b'\n' { 0 } else { off + 8 };
      assert_eq!(find_lf(&raw), Some(expect), "byte {val:#04x} off {off}");
      raw[off + 8] = b':';
      let expect = if val == b':' { 0 } else { off + 8 };
      assert_eq!(find_colon(&raw), Some(expect), "byte {val:#04x} off {off}");
    }
  }
}

#[test]
fn ctl_scan_matches_oracle_for_every_byte() {
  for val in 0u8..=255 {
    let raw = [val; 29];
    let expect = val < 0x20 || val == 0x7F;
    assert_eq!(has_bad_ctl(&raw), expect, "byte {val:#04x}");
    let expect_field = (val < 0x20 && val != b'\t') || val == 0x7F;
    assert_eq!(has_bad_field_ctl(&raw), expect_field, "byte {val:#04x}");
  }
}

#[test]
fn ctl_scan_catches_one_bad_lane() {
  for pos in 0..24usize {
    let mut raw = [b'a'; 24];
    raw[pos] = b'\r';
    assert!(has_bad_ctl(&raw), "pos {pos}");
    assert!(has_bad_field_ctl(&raw), "pos {pos}");
    raw[pos] = b'\t';
    assert!(has_bad_ctl(&raw), "pos {pos}");
    assert!(!has_bad_field_ctl(&raw), "pos {pos}");
    raw[pos] = 0x7F;
    assert!(has_bad_field_ctl(&raw), "pos {pos}");
  }
}

#[test]
fn token_matches_oracle_for_every_byte() {
  for val in 0u8..=255 {
    let expect = TOKEN_BYTE.contains(&val);
    assert_eq!(is_tchar(val), expect, "byte {val:#04x}");
    assert_eq!(is_token(&[val]), expect, "byte {val:#04x}");
  }
  assert!(!is_token(b""));
}

// ---------------------------------------------------------------------------
// Head grammar and smuggling prevention
// ---------------------------------------------------------------------------

#[test]
fn status_line_grammar() {
  let head = parse(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").expect("baseline head");
  assert_eq!(head.status(), 200);
  assert_eq!(head.version(), Version::Http11);
  assert!(head.keep_alive());
  assert_eq!(head.body_mode(), BodyMode::Empty);

  let head = parse(b"HTTP/1.1 200 OK\r\n\r\n").expect("close-delimited head");
  assert_eq!(head.body_mode(), BodyMode::Eof);
  assert!(!head.keep_alive());

  let head = parse(b"HTTP/1.0 200\r\n\r\n").expect("reasonless head");
  assert_eq!(head.version(), Version::Http10);
  assert!(!head.keep_alive());

  let head = parse(b"HTTP/1.0 200 OK\r\nConnection: keep-alive\r\nContent-Length: 3\r\n\r\n")
    .expect("persistent 1.0 head");
  assert!(head.keep_alive());
  assert_eq!(head.body_mode(), BodyMode::Length(3));

  assert!(matches!(
    parse(b"HTTP/1.1 999 Nope\r\n\r\n"),
    Err(ReqError::InvalidStatus)
  ));
  assert!(matches!(
    parse(b"HTTP/1.1 099 Nope\r\n\r\n"),
    Err(ReqError::InvalidStatus)
  ));
  assert!(matches!(
    parse(b"HTTP/1.1 2000 Nope\r\n\r\n"),
    Err(ReqError::H1(_))
  ));
  assert!(matches!(
    parse(b"HTTP/2.0 200 OK\r\n\r\n"),
    Err(ReqError::H1(_))
  ));
}

#[test]
fn header_view_is_trimmed_and_case_insensitive() {
  let head =
    parse(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nX-Test:\t hello \t\r\nX-Test: two\r\n\r\n")
      .expect("head with fields");
  assert_eq!(head.header("x-test"), Some("hello"));
  assert_eq!(head.header("X-TEST"), Some("hello"));
  assert_eq!(head.header("missing"), None);
  let val_li: Vec<_> = head.header_all("x-test").collect();
  assert_eq!(val_li, ["hello", "two"]);
  let ref_li: Vec<_> = head.header_ref_li().collect();
  assert_eq!(ref_li[0].name, "Content-Length");
  assert_eq!(ref_li[1].name, "X-Test");
  assert_eq!(ref_li[1].val, "hello");
  assert_eq!(head.body_mode(), BodyMode::Length(5));
}

#[test]
fn smuggling_attack_is_rejected() {
  // Both framing fields make the body boundary ambiguous.
  assert_smuggle(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n");
  // Two different lengths.
  assert_smuggle(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Length: 6\r\n\r\n");
  // Observed line folding.
  assert_smuggle(b"HTTP/1.1 200 OK\r\nX: a\r\n b\r\n\r\n");
  // A carriage return inside a value.
  assert_smuggle(b"HTTP/1.1 200 OK\r\nX: a\rb\r\n\r\n");
  // A line feed without a carriage return.
  assert_smuggle(b"HTTP/1.1 200 OK\n");
  // A NUL byte inside a value.
  assert_smuggle(b"HTTP/1.1 200 OK\r\nX: a\0b\r\n\r\n");
  // Whitespace between the name and the colon.
  assert_smuggle(b"HTTP/1.1 200 OK\r\nX : a\r\n\r\n");
  // A tab before the colon.
  assert_smuggle(b"HTTP/1.1 200 OK\r\nX\t: a\r\n\r\n");
  // An empty name.
  assert_smuggle(b"HTTP/1.1 200 OK\r\n: a\r\n\r\n");
  // Malformed lengths.
  for raw in [
    &b"HTTP/1.1 200 OK\r\nContent-Length: abc\r\n\r\n"[..],
    &b"HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n"[..],
    &b"HTTP/1.1 200 OK\r\nContent-Length: +1\r\n\r\n"[..],
    &b"HTTP/1.1 200 OK\r\nContent-Length: 99999999999999999999999\r\n\r\n"[..],
    &b"HTTP/1.1 200 OK\r\nContent-Length:\r\n\r\n"[..],
  ] {
    assert_smuggle(raw);
  }
  // Duplicate transfer codings.
  assert_smuggle(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked, chunked\r\n\r\n");
  assert_smuggle(
    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n\r\n",
  );
  // A coding after `chunked` would move the message boundary.
  assert_smuggle(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked, gzip\r\n\r\n");
}

#[test]
fn foreign_transfer_coding_is_unsupported_not_smuggling() {
  // RFC 9112 section 6.1 allows a coding before `chunked`; the framing is
  // unambiguous, so the head parses far enough to report the missing decoder.
  for raw in [
    &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip, chunked\r\n\r\n"[..],
    &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\n"[..],
    &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: deflate, gzip, chunked\r\n\r\n"[..],
  ] {
    match parse(raw) {
      Err(ReqError::Unsupported(_)) => {}
      other => panic!("expected an unsupported coding, got {other:?}"),
    }
  }
}

#[test]
fn connection_close_wins_over_keep_alive() {
  let head = parse(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 1\r\n\r\n")
    .expect("1.1 close head");
  assert!(!head.keep_alive());

  let head =
    parse(b"HTTP/1.0 200 OK\r\nConnection: keep-alive, close\r\nContent-Length: 1\r\n\r\n")
      .expect("1.0 mixed head");
  assert!(!head.keep_alive());
}

#[test]
fn duplicated_identical_length_is_accepted() {
  let head = parse(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Length: 5\r\n\r\n")
    .expect("same length");
  assert_eq!(head.body_mode(), BodyMode::Length(5));
}

#[test]
fn body_mode_follows_status_and_method() {
  let head = parse(b"HTTP/1.1 204 No Content\r\n\r\n").expect("204 head");
  assert_eq!(head.body_mode(), BodyMode::Empty);
  assert!(head.keep_alive());

  let head = parse(b"HTTP/1.1 205 Reset Content\r\n\r\n").expect("205 head");
  assert_eq!(head.body_mode(), BodyMode::Empty);
  assert!(head.keep_alive());

  let head = parse(b"HTTP/1.1 304 Not Modified\r\nContent-Length: 9\r\n\r\n").expect("304 head");
  assert_eq!(head.body_mode(), BodyMode::Empty);

  let head =
    parse_with(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n", true).expect("head response");
  assert_eq!(head.body_mode(), BodyMode::Empty);

  let head = parse(b"HTTP/1.1 100 Continue\r\n\r\n").expect("1xx head");
  assert_eq!(head.body_mode(), BodyMode::Empty);
}

#[test]
fn configured_limit_is_enforced() {
  let raw = b"HTTP/1.1 200 OK\r\nA: 1\r\nB: 2\r\nC: 3\r\n\r\n";
  let mut conn = H1Conn::with_cfg(MockIo::new(raw, 16), H1Cfg::new().with_max_header_cnt(2));
  assert!(matches!(
    block_on(conn.read_head(false)),
    Err(ReqError::FrameTooLarge)
  ));

  let mut big = Vec::from(&b"HTTP/1.1 200 OK\r\nX: "[..]);
  big.resize(big.len() + 70_000, b'a');
  big.extend_from_slice(b"\r\n\r\n");
  assert!(matches!(parse(&big), Err(ReqError::FrameTooLarge)));
}

// ---------------------------------------------------------------------------
// Streaming bodies and keep-alive reuse
// ---------------------------------------------------------------------------

#[test]
fn one_byte_reads_keep_the_head_cursor_incremental() {
  let raw = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nX-A: 1\r\n\r\nhello";
  let mut conn = H1Conn::new(MockIo::new(raw, 1));
  let head = block_on(conn.read_head(false)).expect("fragmented head");
  assert_eq!(head.header("x-a"), Some("1"));
  assert_eq!(drain_body(&mut conn), b"hello");
  assert!(
    block_on(conn.read_body_chunk())
      .expect("body end")
      .is_none()
  );
}

#[test]
fn one_byte_reads_keep_the_chunk_scan_incremental() {
  let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
5;ext\r\nhello\r\n0\r\nX-T: 1\r\n\r\n";
  let mut conn = H1Conn::new(MockIo::new(raw, 1));
  let head = block_on(conn.read_head(false)).expect("fragmented chunked head");
  assert_eq!(head.body_mode(), BodyMode::Chunked);
  assert_eq!(drain_body(&mut conn), b"hello");
  assert!(
    block_on(conn.read_body_chunk())
      .expect("body end")
      .is_none()
  );
}

#[test]
fn one_byte_reads_still_reject_a_bare_lf() {
  let raw = b"HTTP/1.1 200 OK\nX-A: 1\r\n\r\n";
  let mut conn = H1Conn::new(MockIo::new(raw, 1));
  let Err(ReqError::Smuggling(text)) = block_on(conn.read_head(false)) else {
    panic!("a resumed scan must not accept a bare LF");
  };
  assert_eq!(text, TXT_BARE_LF);
}

#[test]
fn chunked_body_survives_one_byte_read() {
  let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
5;name=val\r\nhello\r\n6\r\n world\r\nA\r\n0123456789\r\n0;end=1\r\nX-Trailer: yes\r\n\r\n";
  let mut conn = H1Conn::new(MockIo::new(raw, 1));
  let head = block_on(conn.read_head(false)).expect("chunked head");
  assert_eq!(head.body_mode(), BodyMode::Chunked);
  assert!(head.keep_alive());
  assert_eq!(drain_body(&mut conn), b"hello world0123456789");
  assert_eq!(conn.body_mode(), BodyMode::Empty);
}

#[test]
fn malformed_chunk_size_is_rejected() {
  let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n";
  let mut conn = H1Conn::new(MockIo::new(raw, 2));
  block_on(conn.read_head(false)).expect("chunked head");
  assert!(matches!(
    block_on(conn.read_body_chunk()),
    Err(ReqError::H1(_))
  ));
}

#[test]
fn overflowing_chunk_size_is_rejected() {
  let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
fffffffffffffffff\r\n";
  let mut conn = H1Conn::new(MockIo::new(raw, 3));
  block_on(conn.read_head(false)).expect("chunked head");
  assert!(matches!(
    block_on(conn.read_body_chunk()),
    Err(ReqError::H1(_))
  ));
}

#[test]
fn missing_chunk_terminator_is_rejected() {
  let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabcX\r\n";
  let mut conn = H1Conn::new(MockIo::new(raw, 64));
  block_on(conn.read_head(false)).expect("chunked head");
  let part = block_on(conn.read_body_chunk())
    .expect("chunk data")
    .expect("one chunk");
  assert_eq!(part, b"abc");
  conn.consume_body(3);
  assert!(matches!(
    block_on(conn.read_body_chunk()),
    Err(ReqError::H1(_))
  ));
}

#[test]
fn framing_field_in_trailer_is_rejected() {
  let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\nContent-Length: 5\r\n\r\n";
  let mut conn = H1Conn::new(MockIo::new(raw, 5));
  block_on(conn.read_head(false)).expect("chunked head");
  assert!(matches!(
    block_on(conn.read_body_chunk()),
    Err(ReqError::Smuggling(_))
  ));
}

#[test]
fn pipelined_response_reuses_leftover() {
  let raw = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc\
HTTP/1.1 201 Created\r\nContent-Length: 2\r\n\r\nxy";
  let mut conn = H1Conn::new(MockIo::new(raw, 64));
  let first = block_on(conn.read_head(false)).expect("first head");
  assert_eq!(first.status(), 200);
  assert_eq!(drain_body(&mut conn), b"abc");
  let second = block_on(conn.read_head(false)).expect("second head");
  assert_eq!(second.status(), 201);
  assert_eq!(drain_body(&mut conn), b"xy");
}

#[test]
fn empty_body_response_keeps_pipeline_aligned() {
  let raw = b"HTTP/1.1 204 No Content\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nz";
  let mut conn = H1Conn::new(MockIo::new(raw, 64));
  let first = block_on(conn.read_head(false)).expect("204 head");
  assert_eq!(first.body_mode(), BodyMode::Empty);
  assert_eq!(drain_body(&mut conn), b"");
  let second = block_on(conn.read_head(false)).expect("second head");
  assert_eq!(second.status(), 200);
  assert_eq!(drain_body(&mut conn), b"z");
}

#[test]
fn chunked_body_keeps_pipeline_aligned() {
  let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhi\r\n0\r\n\r\n\
HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nz";
  let mut conn = H1Conn::new(MockIo::new(raw, 6));
  let first = block_on(conn.read_head(false)).expect("chunked head");
  assert_eq!(first.body_mode(), BodyMode::Chunked);
  assert_eq!(drain_body(&mut conn), b"hi");
  let second = block_on(conn.read_head(false)).expect("second head");
  assert_eq!(second.status(), 200);
  assert_eq!(drain_body(&mut conn), b"z");
}

#[test]
fn close_delimited_body_ends_at_eof() {
  let raw = b"HTTP/1.1 200 OK\r\n\r\nuntil close";
  let mut conn = H1Conn::new(MockIo::new(raw, 5));
  let head = block_on(conn.read_head(false)).expect("eof head");
  assert_eq!(head.body_mode(), BodyMode::Eof);
  assert!(!head.keep_alive());
  assert_eq!(drain_body(&mut conn), b"until close");
}

#[test]
fn interim_head_is_skipped() {
  let raw = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nz";
  let mut conn = H1Conn::new(MockIo::new(raw, 8));
  let head = block_on(conn.read_final_head(false)).expect("final head");
  assert_eq!(head.status(), 200);
  assert_eq!(drain_body(&mut conn), b"z");
}

#[test]
fn the_informational_cap_rejects_a_flood_before_the_final_head() {
  // Eight interim responses are accepted and the final head is returned.
  let mut raw = Vec::new();
  for _ in 0..8 {
    raw.extend_from_slice(b"HTTP/1.1 100 Continue\r\n\r\n");
  }
  raw.extend_from_slice(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nz");
  let mut conn = H1Conn::new(MockIo::new(&raw, 16));
  let head = block_on(conn.read_final_head(false)).expect("final head after eight");
  assert_eq!(head.status(), 200);

  // The ninth interim response fails the read, leaving the following head
  // untouched for the caller to observe.
  let mut raw = Vec::new();
  for _ in 0..9 {
    raw.extend_from_slice(b"HTTP/1.1 100 Continue\r\n\r\n");
  }
  raw.extend_from_slice(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
  let mut conn = H1Conn::new(MockIo::new(&raw, 16));
  assert!(matches!(
    block_on(conn.read_final_head(false)),
    Err(ReqError::H1(_))
  ));
  let next = block_on(conn.read_head(false)).expect("the final head was not consumed");
  assert_eq!(next.status(), 200);
}

#[test]
fn head_limit_is_checked_at_the_status_line() {
  let raw = b"HTTP/1.1 200 OK\r\n\r\n";
  let mut conn = H1Conn::with_cfg(MockIo::new(raw, 64), H1Cfg::new().with_max_head_len(8));
  assert!(matches!(
    block_on(conn.read_head(false)),
    Err(ReqError::FrameTooLarge)
  ));
}

#[test]
fn oversize_start_line_is_never_parsed() {
  // A malformed status line longer than the limit must hit the size check
  // before the status-line grammar, so both directions report the same class.
  let mut raw = Vec::from(&b"HTTP/1.1"[..]);
  raw.resize(64, b'x');
  raw.extend_from_slice(b"\r\n\r\n");
  let mut conn = H1Conn::with_cfg(MockIo::new(&raw, 64), H1Cfg::new().with_max_head_len(32));
  assert!(matches!(
    block_on(conn.read_head(false)),
    Err(ReqError::FrameTooLarge)
  ));
}

#[test]
fn frame_too_large_reuses_the_shared_framing_text() {
  assert_eq!(
    ReqError::FrameTooLarge.to_string(),
    FrameErr::TooLarge.to_string()
  );
}

#[test]
fn zero_read_chunk_still_makes_progress() {
  let raw = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";
  let mut conn = H1Conn::with_cfg(MockIo::new(raw, 64), H1Cfg::new().with_read_chunk(0));
  let head = block_on(conn.read_head(false)).expect("zero read chunk head");
  assert_eq!(head.status(), 200);
  assert_eq!(head.header("content-length"), Some("0"));
  assert_eq!(head.body_mode(), BodyMode::Empty);
}

#[test]
fn head_before_body_drain_is_rejected() {
  let raw = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc\
HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";
  let mut conn = H1Conn::new(MockIo::new(raw, 64));
  block_on(conn.read_head(false)).expect("first head");
  assert!(matches!(
    block_on(conn.read_head(false)),
    Err(ReqError::H1(_))
  ));
}
