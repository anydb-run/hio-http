//! Chunked transfer decoder shared by the client and server connections.

use std::time::Duration;

use hio_http_base::grammar::has_bad_field_ctl;
use hio_trait::AsyncReadRent;

use crate::{FrameErr, Recv, check_trailer, find_lf};

/// Text of a malformed chunk-size line.
const TXT_BAD_CHUNK_SIZE: &str = "malformed chunk size";
/// Text of a chunk size that does not fit `u64`.
const TXT_CHUNK_OVERFLOW: &str = "chunk size overflows u64";
/// Text of a control byte inside a chunk extension.
const TXT_BAD_CHUNK_EXT: &str = "control byte in a chunk extension";
/// Text of a chunk that is not followed by CRLF.
const TXT_BAD_CHUNK_END: &str = "missing CRLF after chunk data";

/// One step of the chunked decoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChunkState {
  /// Reading the chunk-size line.
  Size,
  /// Emitting the given number of chunk-data bytes.
  Data(u64),
  /// Expecting the CRLF that closes chunk data.
  DataEnd,
  /// Reading field lines up to the blank line.
  Trailer,
  /// The terminating chunk and its trailer section were consumed.
  Done,
}

/// Read limits the connection supplies to the chunk decoder.
#[derive(Debug, Clone, Copy)]
pub struct ChunkCfg {
  /// Largest accepted chunk-size line or trailer section.
  pub max_head_len: usize,
  /// Largest accepted field count of one trailer section.
  pub max_header_cnt: usize,
  /// Bytes requested from the transport per read.
  pub read_chunk: usize,
  /// Per-read idle timeout, `None` waits indefinitely.
  pub read_timeout: Option<Duration>,
}

/// Chunked framing state over one [`Recv`] window.
///
/// The decoder owns only the state machine and the trailer limits; the read
/// window, transport and timeouts are supplied by the connection, so both
/// protocol directions share one decoder without owning a transport.
#[derive(Debug, Clone, Copy)]
pub struct ChunkDecoder {
  /// Current decoder step.
  state: ChunkState,
  /// Field count of the current trailer section.
  trailer_cnt: usize,
  /// Bytes consumed by the current trailer section.
  trailer_len: usize,
  /// End of the searched prefix of the pending line, relative to the start of
  /// the read window: `0..line_scan` holds no line feed.
  ///
  /// Invariant: `line_scan <= recv.data().len()`; it resets to zero when a line
  /// completes and when the decoder restarts.
  line_scan: usize,
}

impl ChunkDecoder {
  /// Creates a decoder that expects no chunked body.
  #[inline]
  pub const fn new() -> Self {
    Self {
      state: ChunkState::Done,
      trailer_cnt: 0,
      trailer_len: 0,
      line_scan: 0,
    }
  }

  /// Resets to the state that expects no chunked body.
  #[inline]
  pub fn reset(&mut self) {
    self.state = ChunkState::Done;
    self.trailer_cnt = 0;
    self.trailer_len = 0;
    self.line_scan = 0;
  }

  /// Starts a chunked body, expecting the first chunk-size line.
  #[inline]
  pub fn start_chunked(&mut self) {
    self.state = ChunkState::Size;
    self.trailer_cnt = 0;
    self.trailer_len = 0;
    self.line_scan = 0;
  }

  /// Retires `cnt` bytes of the current chunk body.
  ///
  /// The caller must clamp `cnt` to the bytes it actually handed out, so the
  /// decoder only advances within the current chunk.
  #[inline]
  pub fn consume(&mut self, cnt: u64) {
    if let ChunkState::Data(left) = self.state {
      let left = left.saturating_sub(cnt);
      self.state = if left == 0 {
        ChunkState::DataEnd
      } else {
        ChunkState::Data(left)
      };
    }
  }

  /// Drives the decoder until it can hand out data or the body ends.
  ///
  /// The returned slice borrows the read window and never crosses a chunk
  /// boundary; the caller retires its length with [`ChunkDecoder::consume`].
  pub async fn next_chunk<'a, S: AsyncReadRent>(
    &'a mut self,
    recv: &'a mut Recv,
    io: &mut S,
    cfg: ChunkCfg,
  ) -> Result<Option<&'a [u8]>, FrameErr> {
    loop {
      match self.state {
        ChunkState::Done => return Ok(None),
        ChunkState::Size => {
          let lf = ensure_line(recv, io, cfg, &mut self.line_scan).await?;
          let size = parse_chunk_size(&recv.data()[..lf - 1])?;
          recv.consume(lf + 1);
          self.state = if size == 0 {
            ChunkState::Trailer
          } else {
            ChunkState::Data(size)
          };
        }
        ChunkState::Data(left) => {
          return Ok(Some(
            recv
              .body_view(io, left, cfg.read_chunk, cfg.read_timeout)
              .await?,
          ));
        }
        ChunkState::DataEnd => {
          while recv.avail() < 2 {
            if recv.eof() {
              return Err(FrameErr::UnexpectedEof);
            }
            recv.compact();
            recv.fill(io, cfg.read_chunk, cfg.read_timeout).await?;
          }
          if &recv.data()[..2] != b"\r\n" {
            return Err(FrameErr::Protocol(TXT_BAD_CHUNK_END));
          }
          recv.consume(2);
          self.state = ChunkState::Size;
        }
        ChunkState::Trailer => {
          let lf = ensure_line(recv, io, cfg, &mut self.line_scan).await?;
          let empty = {
            let line = &recv.data()[..lf - 1];
            if line.is_empty() {
              true
            } else {
              check_trailer(line)?;
              false
            }
          };
          self.trailer_len = self.trailer_len.saturating_add(lf + 1);
          if self.trailer_len > cfg.max_head_len {
            return Err(FrameErr::TooLarge);
          }
          recv.consume(lf + 1);
          if empty {
            self.state = ChunkState::Done;
            return Ok(None);
          }
          self.trailer_cnt += 1;
          if self.trailer_cnt > cfg.max_header_cnt {
            return Err(FrameErr::TooLarge);
          }
        }
      }
    }
  }
}

impl Default for ChunkDecoder {
  #[inline]
  fn default() -> Self {
    Self::new()
  }
}

/// Ensures the window holds one complete CRLF-terminated line and returns the
/// offset of its line feed.
///
/// `scan` tracks how far the pending line was already searched for a line feed,
/// relative to the start of the window. Compacting the window keeps the
/// remaining bytes at the same offset, and retiring bytes only happens after a
/// line completes and resets `scan`, so a line that arrives one byte per read is
/// searched once.
async fn ensure_line<S: AsyncReadRent>(
  recv: &mut Recv,
  io: &mut S,
  cfg: ChunkCfg,
  scan: &mut usize,
) -> Result<usize, FrameErr> {
  loop {
    let raw = recv.data();
    let from = *scan;
    debug_assert!(from <= raw.len());
    if let Some(rel) = find_lf(&raw[from..]) {
      let lf = from + rel;
      *scan = 0;
      if lf == 0 || raw[lf - 1] != b'\r' {
        return Err(FrameErr::Smuggling(crate::TXT_BARE_LF));
      }
      // The whole line including its CRLF must fit the head budget even when
      // the read window has already grown past it for a previous body read.
      if lf + 1 > cfg.max_head_len {
        return Err(FrameErr::TooLarge);
      }
      return Ok(lf);
    }
    *scan = raw.len();
    if raw.len() > cfg.max_head_len {
      return Err(FrameErr::TooLarge);
    }
    if recv.eof() {
      return Err(FrameErr::UnexpectedEof);
    }
    recv.compact();
    recv.fill(io, cfg.read_chunk, cfg.read_timeout).await?;
  }
}

/// Parses a chunk-size line with an optional chunk extension.
pub fn parse_chunk_size(line: &[u8]) -> Result<u64, FrameErr> {
  let (hex, ext) = match crate::find_byte(line, b';') {
    Some(idx) => (&line[..idx], Some(&line[idx + 1..])),
    None => (line, None),
  };
  if hex.is_empty() {
    return Err(FrameErr::Protocol(TXT_BAD_CHUNK_SIZE));
  }
  let mut size = 0u64;
  for &byte in hex {
    let digit = match byte {
      b'0'..=b'9' => byte - b'0',
      b'a'..=b'f' => byte - b'a' + 10,
      b'A'..=b'F' => byte - b'A' + 10,
      _ => return Err(FrameErr::Protocol(TXT_BAD_CHUNK_SIZE)),
    };
    size = size
      .checked_mul(16)
      .and_then(|cur| cur.checked_add(u64::from(digit)))
      .ok_or(FrameErr::Protocol(TXT_CHUNK_OVERFLOW))?;
  }
  if let Some(ext) = ext
    && has_bad_field_ctl(ext)
  {
    return Err(FrameErr::Smuggling(TXT_BAD_CHUNK_EXT));
  }
  Ok(size)
}

#[cfg(test)]
#[path = "../tests/unit/chunk.rs"]
mod test;
