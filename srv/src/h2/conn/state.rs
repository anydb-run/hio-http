//! Stream, connection and header-block state of one HTTP/2 connection.

use core::cell::{Cell, RefCell};
use std::{collections::BTreeMap, rc::Rc};

use hio_buf::LocalBufMut;
use hio_h2::mux::{
  conn::{Conn, Slot},
  send::SendSlot,
};
use hio_sync::GateGuardOwned;
use ihash::{HashMap, HashMapExt};

use crate::{error::SrvError, h1::RequestHead, req_body::H2BodyQueue};

/// Request payload state of one stream.
pub(crate) struct ServerSide {
  /// A detached writer keeps the slot alive after a reset.
  _permit: (GateGuardOwned, GateGuardOwned),
  /// Decoded request head, taken once the request ends.
  pub(crate) head: RefCell<Option<RequestHead>>,
  /// Collected request body.
  pub(crate) body: RefCell<LocalBufMut>,
  /// Flow-controlled streaming request queue when `SrvCfg::stream_body` is set.
  pub(crate) req_queue: RefCell<Option<Rc<H2BodyQueue>>>,
  /// Cumulative decoded payload bytes received on this stream.
  pub(crate) recv_bytes: Cell<usize>,
  /// Declared `content-length`, if any.
  pub(crate) content_len: Cell<Option<u64>>,
  /// Whether the peer ended its side.
  pub(crate) remote_end: Cell<bool>,
  /// Whether local body reception timed out before the peer sent `END_STREAM`.
  pub(crate) body_timed_out: Cell<bool>,
  /// Whether the stream was aborted by the peer or the connection.
  pub(crate) aborted: Cell<bool>,
}

impl ServerSide {
  /// Creates the request payload state of a freshly accepted stream.
  fn new(permit: (GateGuardOwned, GateGuardOwned)) -> Self {
    Self {
      _permit: permit,
      head: RefCell::new(None),
      body: RefCell::new(LocalBufMut::new()),
      req_queue: RefCell::new(None),
      recv_bytes: Cell::new(0),
      content_len: Cell::new(None),
      remote_end: Cell::new(false),
      body_timed_out: Cell::new(false),
      aborted: Cell::new(false),
    }
  }

  /// Marks the stream aborted and releases its request body.
  pub(crate) fn abort(&self) {
    self.aborted.set(true);
    self.body.borrow_mut().clear();
    if let Some(queue) = self.req_queue.borrow_mut().take() {
      queue.fail(SrvError::UnexpectedEof);
    }
  }
}

impl SendSlot for ServerSide {
  fn queued(&self, _off: usize, _data: &hio_buf::LocalBuf) {}
}

/// Per-stream core state shared with the wire state machine.
pub(crate) type StreamSlot = Slot<ServerSide>;

/// Creates a slot for a freshly accepted stream.
pub(crate) fn new_slot(
  id: u32,
  send_win: i64,
  permit: (GateGuardOwned, GateGuardOwned),
) -> StreamSlot {
  Slot::new(id, send_win, ServerSide::new(permit))
}

/// Server-only connection state.
pub(crate) struct ServerExtra {
  /// Whether the peer opened with its mandatory `SETTINGS` frame.
  pub(crate) got_setting: bool,
  /// `last_stream_id` of the first `GOAWAY` this connection sent.
  ///
  /// RFC 9113 section 6.8 forbids a later `GOAWAY` from raising the value, so
  /// the first one is latched and every later failure reports it unchanged.
  pub(crate) goaway_last: Option<u32>,
  /// Stream IDs increase in acceptance order. A fixed body budget gives
  /// the same ordering for deadlines, with no stale entries after a reset.
  pub(crate) deadline: BTreeMap<u32, u64>,
  /// Bytes still in flight on streams this server already reset.
  pub(crate) reset_win: HashMap<u32, i64>,
  /// Nanosecond timestamp starting the active one-second stream-reset window.
  pub(crate) reset_win_ns: u64,
  /// Peer-aborted and local-error stream resets counted in the current window.
  pub(crate) reset_cnt: u32,
}

impl ServerExtra {
  /// Creates empty server state.
  fn new() -> Self {
    Self {
      got_setting: false,
      goaway_last: None,
      deadline: BTreeMap::new(),
      reset_win: HashMap::new(),
      reset_win_ns: 0,
      reset_cnt: 0,
    }
  }
}

/// Connection state behind the `RefCell`.
pub(crate) type State = Conn<ServerSide, ServerExtra>;

/// Creates a connection state with default windows and empty queues.
pub(crate) fn new_state() -> State {
  Conn::new(ServerExtra::new())
}

/// Whether an idle read must be bounded by the connection read timeout.
///
/// A stream whose request already ended may still be served by a slow handler
/// or a streamed response, so waiting for its write window or its client is not
/// idleness and must not trip the timeout. An idle connection and a partially
/// received request stay bounded.
pub(crate) fn read_watchdog(st: &State) -> bool {
  st.stream_map.is_empty() || st.has_pending_head() || !st.extra.deadline.is_empty()
}

/// Marks the request side of `slot` as ended.
pub(crate) fn end_recv(st: &mut State, slot: &StreamSlot) {
  if !slot.extra.remote_end.replace(true) {
    st.extra.deadline.remove(&slot.id);
  }
}
