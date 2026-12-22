//! Header-block continuation assembly shared by the client and the server.

use hio_buf::{LocalBuf, LocalBufMut};

use crate::frame::{FRAME_HEAD_LEN, MAX_HEADER_BLOCK};

/// Largest number of empty fragments one header block may spend under
/// [`MAX_HEADER_BLOCK`].
///
/// RFC 9113 lets a sender split a header block across frames of any size, so a
/// fragment count says nothing about a well-behaved peer. Only zero-length
/// fragments can spin without consuming the byte budget, and each costs a
/// nine-byte frame head on the wire, so the wire budget bounds them.
pub const MAX_EMPTY_FRAG: usize = (MAX_HEADER_BLOCK / FRAME_HEAD_LEN) + 4;

/// Why one continuation payload was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadFragErr {
  /// The block spent its whole budget of zero-length fragments.
  Empty,
  /// Appending the payload would exceed the header-block byte limit.
  Block,
}

/// Header block that waits for its `CONTINUATION` frames.
pub struct PendingHead {
  /// Stream the block belongs to.
  pub id: u32,
  /// Whether the `HEADERS` frame carried `END_STREAM`.
  pub end_stream: bool,
  /// Zero-length fragments accepted so far, counting an empty `HEADERS` frame.
  empty_frag_cnt: usize,
  /// Largest number of zero-length fragments permitted for this block.
  max_empty_frag: usize,
  /// Byte cap of the assembled header block.
  max_block: usize,
  /// Bytes assembled so far; every fragment appends in place.
  block: LocalBufMut,
}

impl PendingHead {
  /// Starts assembly from the first `HEADERS` fragment under [`MAX_HEADER_BLOCK`].
  #[must_use]
  pub fn new(id: u32, end_stream: bool, block: LocalBuf) -> Self {
    Self::with_limit(id, end_stream, block, MAX_HEADER_BLOCK)
  }

  /// Starts assembly from the first `HEADERS` fragment with an explicit byte limit.
  #[must_use]
  pub fn with_limit(id: u32, end_stream: bool, block: LocalBuf, max_block: usize) -> Self {
    let cap = block
      .len()
      .saturating_mul(2)
      .max(4096)
      .min(max_block)
      .max(block.len());
    let mut buf = LocalBufMut::with_cap(cap);
    buf.put_slice(block.as_slice());
    Self {
      id,
      end_stream,
      empty_frag_cnt: usize::from(block.is_empty()),
      max_empty_frag: (max_block / FRAME_HEAD_LEN) + 4,
      max_block,
      block: buf,
    }
  }

  /// Appends one `CONTINUATION` payload.
  ///
  /// # Errors
  ///
  /// Returns [`HeadFragErr::Empty`] once zero-length fragments exceed the wire
  /// budget and [`HeadFragErr::Block`] when the block would pass its byte cap.
  pub fn push(&mut self, payload: &[u8]) -> Result<(), HeadFragErr> {
    if payload.is_empty() {
      if self.empty_frag_cnt >= self.max_empty_frag {
        return Err(HeadFragErr::Empty);
      }
      self.empty_frag_cnt += 1;
      return Ok(());
    }
    let Some(total) = self.block.len().checked_add(payload.len()) else {
      return Err(HeadFragErr::Block);
    };
    if total > self.max_block {
      return Err(HeadFragErr::Block);
    }
    self.block.put_slice(payload);
    Ok(())
  }

  /// Consumes the assembly into the completed block.
  #[must_use]
  pub fn finish(self) -> (u32, bool, LocalBuf) {
    (self.id, self.end_stream, self.block.freeze())
  }
}
