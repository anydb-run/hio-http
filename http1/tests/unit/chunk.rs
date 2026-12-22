//! Chunk-size line grammar and limits.
//!
//! A chunk-size line must fit the head budget including its CRLF even when the
//! whole line already sits in the read window, so a window grown by a previous
//! body read cannot smuggle an oversized line past the limit.

use std::{collections::VecDeque, future::Future, ptr::copy_nonoverlapping};

use hio_exec::Executor;
use hio_mock::MockDriver;
use hio_trait::{AsyncReadRent, BufResult, DriverCfg, ErrorKind, IoBufMut, IoError};

use super::{ChunkCfg, ChunkDecoder, parse_chunk_size};
use crate::{FrameErr, Recv};

/// One scripted read outcome.
enum Step {
  /// Return these bytes.
  Bytes(Vec<u8>),
  /// Fail with this kind.
  Fail(ErrorKind),
}

/// Transport that replays its script one read at a time.
struct ScriptIo {
  /// Remaining read outcomes.
  step_li: VecDeque<Step>,
}

impl ScriptIo {
  /// Builds a source over the given script.
  fn new(step_li: impl IntoIterator<Item = Step>) -> Self {
    Self {
      step_li: step_li.into_iter().collect(),
    }
  }
}

impl AsyncReadRent for ScriptIo {
  fn read<'a, B: IoBufMut>(
    &'a mut self,
    mut buf: B,
  ) -> impl Future<Output = BufResult<usize, B>> + use<'a, B> {
    let step = self
      .step_li
      .pop_front()
      .unwrap_or(Step::Fail(ErrorKind::UnexpectedEof));
    async move {
      match step {
        Step::Bytes(src) => {
          let cnt = src.len().min(buf.buf_cap());
          // SAFETY: the destination offers `cnt` writable bytes and the source
          // holds at least `cnt` readable bytes.
          unsafe {
            copy_nonoverlapping(src.as_ptr(), buf.as_uninit().as_mut_ptr().cast(), cnt);
            buf.set_len(cnt);
          }
          (Ok(cnt), buf)
        }
        Step::Fail(kind) => (Err(IoError::new(kind)), buf),
      }
    }
  }
}

/// Runs `fut` on a deterministic executor.
fn block_on<F: Future>(fut: F) -> F::Output {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  Executor::with_driver_clock(driver).block_on(fut)
}

/// Chunk config with a 64-byte head budget for the scripted cases.
fn cfg() -> ChunkCfg {
  ChunkCfg {
    max_head_len: 64,
    max_header_cnt: 8,
    read_chunk: 256,
    read_timeout: None,
  }
}

#[test]
fn chunk_size_grammar() {
  assert_eq!(parse_chunk_size(b"1a").unwrap(), 26);
  assert_eq!(parse_chunk_size(b"1A").unwrap(), 26);
  assert_eq!(parse_chunk_size(b"10;name=value").unwrap(), 16);
}

#[test]
fn chunk_size_rejects_bad_input() {
  assert!(matches!(parse_chunk_size(b""), Err(FrameErr::Protocol(_))));
  assert!(matches!(parse_chunk_size(b"g"), Err(FrameErr::Protocol(_))));
  assert!(matches!(
    parse_chunk_size(b"10000000000000000"),
    Err(FrameErr::Protocol(_))
  ));
}

#[test]
fn oversized_chunk_size_line_is_rejected() {
  // 98 hex-ish bytes plus CRLF, well over the 64-byte budget.
  let mut line = vec![b'a'; 98];
  line.extend_from_slice(b"\r\n");
  let mut io = ScriptIo::new([Step::Bytes(line)]);
  let mut recv = Recv::new();
  let mut dec = ChunkDecoder::new();
  dec.start_chunked();

  let err = block_on(dec.next_chunk(&mut recv, &mut io, cfg())).expect_err("line too long");
  assert!(matches!(err, FrameErr::TooLarge));
}

#[test]
fn in_budget_chunk_size_line_is_accepted() {
  // A 60-byte line (1-byte hex size, 56-byte extension and CRLF) plus its body.
  let mut wire = Vec::with_capacity(61);
  wire.extend_from_slice(b"1;");
  wire.extend_from_slice(&[b'a'; 56]);
  wire.extend_from_slice(b"\r\nx");
  let mut io = ScriptIo::new([Step::Bytes(wire)]);
  let mut recv = Recv::new();
  let mut dec = ChunkDecoder::new();
  dec.start_chunked();

  let body = block_on(dec.next_chunk(&mut recv, &mut io, cfg()))
    .expect("valid line")
    .expect("data chunk");
  assert_eq!(body, b"x");
}

/// Returns the first data chunk of `wire` delivered in `frag`-byte reads.
fn first_chunk(wire: &[u8], frag: usize) -> Vec<u8> {
  let step_li = wire.chunks(frag).map(|part| Step::Bytes(part.to_vec()));
  let mut io = ScriptIo::new(step_li);
  let mut recv = Recv::new();
  let mut dec = ChunkDecoder::new();
  dec.start_chunked();
  block_on(dec.next_chunk(&mut recv, &mut io, cfg()))
    .expect("valid line")
    .expect("data chunk")
    .to_vec()
}

#[test]
fn a_long_chunk_size_line_survives_one_byte_reads() {
  // The size line is 43 bytes; feeding it one byte per read must land on the
  // same chunk boundary as feeding it whole.
  let mut wire = Vec::from(&b"1;"[..]);
  wire.extend_from_slice(&[b'a'; 40]);
  wire.extend_from_slice(b"\r\nx");

  let whole = first_chunk(&wire, wire.len());
  let bytewise = first_chunk(&wire, 1);
  assert_eq!(whole, bytewise);
  assert_eq!(whole, b"x");
}
