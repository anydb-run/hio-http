//! Connection, stream and flow-control state shared by the multiplexer.

use core::cell::{Cell, RefCell};
use std::collections::VecDeque;

use hio_buf::LocalBuf;
/// Copyable stream failure turned into [`ReqError::H2`] on demand.
pub(super) use hio_h2::mux::conn::Fail as StreamFail;
use hio_h2::mux::{
  conn::{Conn, Fail, Slot},
  send::SendSlot,
};

use super::{Gate, head::H2Head};
use crate::error::ReqError;

/// Error conversion of the shared failure value.
pub(super) trait FailExt {
  /// Builds the public error value.
  fn err(self) -> ReqError;
}

impl FailExt for StreamFail {
  #[inline]
  fn err(self) -> ReqError {
    if self.link_eof {
      ReqError::UnexpectedEof
    } else {
      ReqError::H2 {
        code: self.code,
        detail: self.detail,
      }
    }
  }
}

/// Receive state of one stream.
pub(super) struct RecvBuf {
  /// Decoded response head, taken once by the caller.
  pub(super) head: Option<H2Head>,
  /// Whether the final response head arrived, even after the caller took it.
  pub(super) head_done: bool,
  /// Informational `1xx` heads dropped so far.
  pub(super) info_cnt: usize,
  /// Body chunks in arrival order.
  pub(super) chunk_li: VecDeque<LocalBuf>,
  /// Whether the peer sent `END_STREAM`.
  pub(super) end: bool,
  /// Whether the response permits a body.
  pub(super) body_allowed: bool,
  /// Unpadded DATA bytes still owed after the final response head.
  pub(super) remaining: Option<u64>,
  /// Failure, which the reader turns into an error.
  pub(super) fail: Option<Fail>,
}

impl RecvBuf {
  /// Creates an empty receive side.
  const fn new(body_allowed: bool) -> Self {
    Self {
      head: None,
      head_done: false,
      info_cnt: 0,
      chunk_li: VecDeque::new(),
      end: false,
      body_allowed,
      remaining: None,
      fail: None,
    }
  }

  /// Charges unpadded content and accepts END_STREAM only at the boundary.
  pub(super) fn accept_frame(&mut self, len: usize, end: bool) -> bool {
    if let Some(left) = self.remaining {
      let Some(next) = left.checked_sub(len as u64) else {
        return false;
      };
      if end && next != 0 {
        return false;
      }
      self.remaining = Some(next);
    }
    self.end = end;
    true
  }
}

/// Result of one non-blocking look at a stream receive side.
pub(super) enum ChunkPoll {
  /// A chunk is ready.
  Chunk(LocalBuf),
  /// The peer ended the stream and every chunk was consumed.
  End,
  /// The stream failed.
  Fail(Fail),
  /// Nothing is ready yet.
  Wait,
}

/// Client half of one stream.
pub(super) struct RecvSide {
  /// Receive side.
  pub(super) recv: RefCell<RecvBuf>,
  /// Bytes of the in-progress body the local side already queued.
  pub(super) send_off: Cell<usize>,
  /// Body a cancelled send queued its prefix from, held to compare the resume.
  pub(super) send_buf: RefCell<Option<LocalBuf>>,
}

impl RecvSide {
  /// Creates the client payload state of a fresh stream.
  fn new(body_allowed: bool) -> Self {
    Self {
      recv: RefCell::new(RecvBuf::new(body_allowed)),
      send_off: Cell::new(0),
      send_buf: RefCell::new(None),
    }
  }
}

/// Shared state of one stream, referenced by the map and the handle.
pub(super) type StreamSlot = Slot<RecvSide>;

/// Creates a slot for a freshly opened stream.
pub(super) fn new_slot(id: u32, send_win: i64, body_allowed: bool) -> StreamSlot {
  Slot::new(id, send_win, RecvSide::new(body_allowed))
}

impl RecvSide {
  /// Marks the stream failed and releases its queued blocks.
  pub(super) fn fail(&self, fail: Fail) {
    let mut recv = self.recv.borrow_mut();
    recv.chunk_li.clear();
    recv.end = true;
    if recv.fail.is_none() {
      recv.fail = Some(fail);
    }
  }
}

impl SendSlot for RecvSide {
  fn queued(&self, off: usize, data: &LocalBuf) {
    self.send_off.set(off);
    // The body handle is retained alongside the offset so a resumed send can
    // prove it repeats that prefix; the clone only bumps the owner count.
    if self.send_buf.borrow().is_none() {
      self.send_buf.replace(Some(data.clone()));
    }
  }
}

/// Connection state behind the `RefCell`.
pub(super) type State = Conn<RecvSide, ()>;

/// Creates a connection state with default windows and empty queues.
pub(super) fn new_state() -> State {
  Conn::new(())
}

/// Connection state shared by the reader, the writer and every stream handle.
pub(super) struct Shared {
  /// Multiplexer state.
  pub(super) state: RefCell<State>,
  /// Monotonic count of decoded wire frames received on this connection.
  pub(super) rx_seq: Cell<u64>,
  /// Wakes senders when connection or stream windows grow.
  pub(super) send_gate: Gate,
  /// Wakes the writer when a frame is queued or the connection closes.
  pub(super) write_gate: Gate,
}
