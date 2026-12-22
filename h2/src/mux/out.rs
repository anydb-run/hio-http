//! Outbound frame queue shared by the client and the server.

use std::collections::VecDeque;

use hio_buf::LocalBuf;

use crate::frame::{
  FLAG_END_HEADER, FLAG_END_STREAM, FRAME_CONTINUATION, FRAME_DATA, FRAME_HEAD_LEN, FRAME_HEADER,
  FRAME_WINDOW_UPDATE, MAX_STREAM_ID, data_head, frame_buf, head_buf,
};

/// Control frames that may wait for the writer before the peer is flooding.
///
/// Every inbound frame adds at most a constant number of control replies, so
/// this bound also caps the memory a peer that never reads can pin down.
pub const MAX_PENDING_CTRL: usize = 1024;

/// One queued frame and whether it counts against the control backlog.
#[derive(Debug)]
struct Queued {
  /// Wire bytes handed to the writer.
  buf: LocalBuf,
  /// Set for control frames, cleared for `DATA` and header blocks.
  ctrl: bool,
}

/// Frames waiting for the writer task.
///
/// Every control frame is built here, so the client and the server queue
/// identical wire bytes. The queue itself carries no wakeup: a caller that
/// queued one logical write bumps its writer gate once, after the whole batch
/// is in place.
#[derive(Debug)]
pub struct Out {
  /// Queued frames in write order.
  queue: VecDeque<Queued>,
  /// Control frames still queued.
  ctrl_pending: usize,
}

impl Out {
  /// Creates an empty queue.
  #[must_use]
  pub fn new() -> Self {
    Self {
      queue: VecDeque::new(),
      ctrl_pending: 0,
    }
  }

  /// Queues one buffer without waking the writer.
  #[inline]
  pub fn push(&mut self, buf: LocalBuf) {
    self.queue.push_back(Queued { buf, ctrl: false });
  }

  /// Queues a single pre-framed `DATA` or header buffer that already starts
  /// with its nine-byte HTTP/2 frame header.
  ///
  /// When the writer drains this queue with one frame ready, `write_pump`
  /// sends the single [`LocalBuf`] via `write_all` directly (`batch.len() == 1`)
  /// without copying into the coalescing `scratch` buffer.
  #[inline]
  pub fn push_framed(&mut self, buf: LocalBuf) {
    debug_assert!(
      buf.len() >= FRAME_HEAD_LEN,
      "pre-framed buffer shorter than 9-byte HTTP/2 header"
    );
    self.queue.push_back(Queued { buf, ctrl: false });
  }

  /// Queues one control frame built from `payload`.
  #[inline]
  pub fn push_frame(&mut self, kind: u8, flag: u8, id: u32, payload: &[u8]) {
    self.queue.push_back(Queued {
      buf: frame_buf(kind, flag, id, payload),
      ctrl: true,
    });
    self.ctrl_pending += 1;
  }

  /// Queues a `WINDOW_UPDATE` for `id`, clamping increments to 31 bits.
  #[inline]
  pub fn push_window(&mut self, id: u32, inc: usize) {
    let inc = inc.min(MAX_STREAM_ID as usize) as u32;
    self.push_frame(FRAME_WINDOW_UPDATE, 0, id, &inc.to_be_bytes());
  }

  /// Queues a `DATA` frame head and the payload view it announces.
  ///
  /// Very short payloads that fit inline alongside the 9-byte header are packed
  /// into a single stack-inline buffer; larger payloads queue head and slice
  /// without copying body bytes.
  #[inline]
  pub fn push_data(&mut self, id: u32, data: &LocalBuf, off: usize, len: usize, flag: u8) {
    if FRAME_HEAD_LEN + len <= LocalBuf::INLINE_CAP {
      self.push(frame_buf(
        FRAME_DATA,
        flag,
        id,
        &data.as_slice()[off..off + len],
      ));
      return;
    }
    self.push(data_head(len, flag, id));
    self.push(data.slice(off..off + len));
  }

  /// Queues one header block, split across `HEADERS` and `CONTINUATION`.
  ///
  /// Each frame head is queued apart from its fragment, so the block is never
  /// copied; `END_STREAM` stays on the first frame and `END_HEADERS` on the
  /// last.
  pub fn push_head(&mut self, id: u32, block: &LocalBuf, end_stream: bool, max_frame: usize) {
    let total = block.len();
    if total == 0 {
      let mut flag = FLAG_END_HEADER;
      if end_stream {
        flag |= FLAG_END_STREAM;
      }
      self.push(frame_buf(FRAME_HEADER, flag, id, &[]));
      return;
    }
    let mut off = 0usize;
    let mut first = true;
    while off < total {
      let take = max_frame.min(total - off);
      let last = off + take == total;
      let mut flag = 0u8;
      if last {
        flag |= FLAG_END_HEADER;
      }
      if first && end_stream {
        flag |= FLAG_END_STREAM;
      }
      let kind = if first {
        FRAME_HEADER
      } else {
        FRAME_CONTINUATION
      };
      self.push(head_buf(take, kind, flag, id));
      self.push(block.slice(off..off + take));
      off += take;
      first = false;
    }
  }

  /// Removes the frame at the front of the queue.
  #[inline]
  pub fn pop(&mut self) -> Option<LocalBuf> {
    let queued = self.queue.pop_front()?;
    if queued.ctrl {
      self.ctrl_pending -= 1;
    }
    Some(queued.buf)
  }

  /// Number of control frames still queued.
  #[inline]
  #[must_use]
  pub fn ctrl_pending(&self) -> usize {
    self.ctrl_pending
  }

  /// Drops every queued frame and its backlog count.
  pub fn clear(&mut self) {
    self.queue = VecDeque::new();
    self.ctrl_pending = 0;
  }
}

impl Default for Out {
  #[inline]
  fn default() -> Self {
    Self::new()
  }
}
