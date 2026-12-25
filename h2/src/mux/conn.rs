//! Connection state machine shared by the client and the server.
//!
//! Frame validation, control-frame handling, header-block assembly and
//! connection-level flow control live here once. The two endpoints only supply
//! the request/response semantics through [`Role`], which owns the per-stream
//! payload state and the error type of its layer.

use core::{cell::Cell, mem, ops::Range};
use std::rc::Rc;

use hio_buf::LocalBuf;
use hio_trait::{ErrorKind, IoError, IoResult};
use ihash::{HashMap, HashMapExt};
use smallvec::SmallVec;

use crate::{
  frame::{
    CODE_CALM, CODE_FLOW, CODE_FRAME_SIZE, CODE_PROTOCOL, FLAG_ACK, FLAG_END_HEADER,
    FLAG_END_STREAM, FLAG_PADDED, FLAG_PRIORITY, FRAME_CONTINUATION, FRAME_DATA, FRAME_GOAWAY,
    FRAME_HEADER, FRAME_PING, FRAME_PRIORITY, FRAME_PUSH_PROMISE, FRAME_RST_STREAM, FRAME_SETTING,
    FRAME_WINDOW_UPDATE, Frame, FrameReader, INITIAL_WINDOW, MAX_FRAME_SIZE, MAX_HEADER_BLOCK,
    MAX_STREAM_ID, MAX_WINDOW, SETTING_ENABLE_PUSH, SETTING_HEADER_TABLE, SETTING_INITIAL_WINDOW,
    SETTING_MAX_FRAME, SETTING_MAX_HEAD, SETTING_MAX_STREAM, body_range, goaway_payload, read_u32,
    setting_frame, valid_max_frame_size,
  },
  gate::Gate,
  head::{HeadFragErr, PendingHead},
  hpack::{HpackDecoder, HpackEncoder},
  mux::{
    flow::{ConnFlow, StreamFlow},
    id::StreamId,
    out::{MAX_PENDING_CTRL, Out},
  },
};

/// Frame header announcing more bytes than the peer accepts.
pub const TXT_FRAME_SIZE: &str = "frame exceeds the advertised maximum size";
/// Malformed padding of a `DATA` or `HEADERS` frame.
pub const TXT_PADDING: &str = "invalid frame padding";
/// Frame that a stream zero must not carry.
pub const TXT_STREAM_ZERO: &str = "frame requires a non-zero stream";
/// Header block spread across too many bytes.
pub const TXT_HEAD_BLOCK: &str = "header block exceeds the assembly limit";
/// Header block assembled from too many `CONTINUATION` fragments.
pub const TXT_HEAD_FRAG: &str = "header block spans too many fragments";
/// Frame addressed to a stream that was never opened.
pub const TXT_IDLE_STREAM: &str = "frame on an idle stream";
/// Peer announced push although the endpoint disabled it.
pub const TXT_PUSH_OFF: &str = "PUSH_PROMISE received with push disabled";
/// `CONTINUATION` arrived without an open header block.
pub const TXT_NO_PENDING: &str = "CONTINUATION without a pending header block";
/// Two header frames were interleaved on one connection.
pub const TXT_INTERLEAVE: &str = "header block interleaved with another frame";
/// Flow-control window that would overflow a 31-bit window.
pub const TXT_WINDOW_OVER: &str = "flow-control window overflow";
/// Zero increment in a `WINDOW_UPDATE` frame.
pub const TXT_WINDOW_ZERO: &str = "zero WINDOW_UPDATE increment";
/// `SETTINGS` payload whose length is not a multiple of six.
pub const TXT_SETTING_LEN: &str = "SETTINGS payload length is not a multiple of six";
/// Peer sent a frame type that must not appear on the wire.
pub const TXT_PEER_SETTING: &str = "peer sent an illegal setting";
/// Peer kept the writer blocked behind a pile of control replies.
pub const TXT_CTRL_FLOOD: &str = "peer control-frame flood";
/// Peer opened and reset streams faster than the reset budget permits.
pub const TXT_RESET_FLOOD: &str = "peer stream reset flood";

/// Copyable failure of one stream or of the whole connection.
#[derive(Debug, Clone, Copy)]
pub struct Fail {
  /// HTTP/2 error code.
  pub code: u32,
  /// Violated rule.
  pub detail: &'static str,
  /// Whether the transport ended before the peer sent any response byte.
  pub link_eof: bool,
}

/// Per-stream state both endpoints track.
pub struct Slot<E> {
  /// Stream identifier.
  pub id: u32,
  /// Wakes the stream owner when an event arrives.
  pub gate: Gate,
  /// Stream flow-control windows and pending credit.
  pub flow: StreamFlow,
  /// Whether this side sent `END_STREAM`.
  pub local_end: Cell<bool>,
  /// Whether the stream left the connection map.
  pub removed: Cell<bool>,
  /// Endpoint-specific payload state.
  pub extra: E,
}

impl<E> Slot<E> {
  /// Creates a slot for a freshly opened stream.
  pub fn new(id: u32, send_win: i64, extra: E) -> Self {
    Self {
      id,
      gate: Gate::new(),
      flow: StreamFlow::new(send_win),
      local_end: Cell::new(false),
      removed: Cell::new(false),
      extra,
    }
  }

  /// Creates a slot for a freshly opened stream with an explicit receive window.
  pub fn with_recv_win(id: u32, send_win: i64, recv_win: i64, extra: E) -> Self {
    Self {
      id,
      gate: Gate::new(),
      flow: StreamFlow::with_recv_win(send_win, recv_win),
      local_end: Cell::new(false),
      removed: Cell::new(false),
      extra,
    }
  }
}

/// Connection state both endpoints track.
pub struct Conn<E, X> {
  /// Whether the connection failed or was closed.
  pub closed: bool,
  /// Whether a `GOAWAY` frame arrived or a local drain started.
  pub goaway: bool,
  /// Stream identifier space.
  pub ids: StreamId,
  /// Connection flow-control windows and pending credit.
  pub flow: ConnFlow,
  /// Initial send window announced by the peer for new streams.
  pub peer_win: i64,
  /// Largest frame the peer accepts.
  pub peer_max_frame: usize,
  /// Largest inbound frame payload this endpoint accepts and advertises via
  /// `SETTINGS_MAX_FRAME_SIZE`.
  pub max_frame_size: usize,
  /// Largest header list the peer accepts.
  pub peer_max_head: usize,
  /// Largest inbound header block this endpoint assembles.
  pub max_header_block: usize,
  /// Concurrent streams the peer accepts.
  pub peer_max_stream: u32,
  /// Decoder of header blocks.
  pub decoder: HpackDecoder,
  /// Encoder of header blocks.
  pub encoder: HpackEncoder,
  /// Active streams.
  pub stream_map: HashMap<u32, Rc<Slot<E>>>,
  /// Frames waiting for the writer task.
  pub out: Out,
  /// Partially assembled header block.
  pub(crate) pending_head: Option<PendingHead>,
  /// Endpoint-specific connection state.
  pub extra: X,
}

/// Endpoint-specific half of the state machine.
pub trait Role<E, X> {
  /// Extra validation before a frame is dispatched.
  ///
  /// The server uses it to require the peer preface `SETTINGS`; the client
  /// accepts any first frame.
  fn begin(&mut self, conn: &mut Conn<E, X>, frame: &Frame) -> bool {
    let _ = (conn, frame);
    true
  }

  /// Delivers one `DATA` payload whose bytes the connection window already
  /// accounted for.
  fn on_data(
    &mut self,
    conn: &mut Conn<E, X>,
    frame: Frame,
    full: i64,
    range: Range<usize>,
  ) -> bool;

  /// Handles one complete header block.
  fn on_head(&mut self, conn: &mut Conn<E, X>, id: u32, block: LocalBuf, end: bool) -> bool;

  /// Fails one stream after a protocol violation and queues `RST_STREAM`.
  ///
  /// Returns `false` if the reset escalated into a connection failure.
  fn reset(
    &mut self,
    conn: &mut Conn<E, X>,
    slot: &Rc<Slot<E>>,
    code: u32,
    detail: &'static str,
  ) -> bool;

  /// Aborts one stream the peer reset; returns `false` if the connection failed.
  fn abort(&mut self, conn: &mut Conn<E, X>, slot: &Rc<Slot<E>>, code: u32) -> bool;

  /// Observes a peer `RST_STREAM` naming an already-closed stream; returns
  /// `false` if the connection failed.
  fn on_closed_rst(&mut self, conn: &mut Conn<E, X>, id: u32, code: u32) -> bool {
    let _ = (conn, id, code);
    true
  }

  /// Marks every stream of a broken connection.
  fn fail_all(&mut self, conn: &mut Conn<E, X>, fail: Fail);

  /// Validates `SETTINGS_ENABLE_PUSH`; `false` rejects the value.
  fn accept_push(&mut self, conn: &mut Conn<E, X>, val: u32) -> bool {
    let _ = (conn, val);
    true
  }

  /// Peer `GOAWAY` carrying its last processed identifier and error code.
  fn peer_goaway(&mut self, conn: &mut Conn<E, X>, last: u32, code: u32) -> bool {
    let _ = (conn, last, code);
    true
  }

  /// Last identifier a local `GOAWAY` reports.
  fn goaway_last(&self, conn: &Conn<E, X>) -> u32 {
    let _ = conn;
    0
  }

  /// Wakes senders blocked on flow-control windows.
  fn wake_send(&self);

  /// Wakes the writer after queued frames.
  fn wake_write(&self);

  /// Whether a `HEADERS` frame may open a new stream.
  const HEAD_OPENS_STREAM: bool;
}

impl<E, X> Conn<E, X> {
  /// Creates a connection with default windows and empty queues.
  pub fn new(extra: X) -> Self {
    Self::with_cfg(extra, INITIAL_WINDOW, MAX_HEADER_BLOCK)
  }

  /// Creates a connection with explicit initial receive window and header-block cap.
  pub fn with_cfg(extra: X, conn_recv_win: i64, max_header_block: usize) -> Self {
    Self {
      closed: false,
      goaway: false,
      ids: StreamId::new(),
      flow: ConnFlow::with_recv_win(conn_recv_win),
      peer_win: INITIAL_WINDOW,
      peer_max_frame: MAX_FRAME_SIZE,
      max_frame_size: MAX_FRAME_SIZE,
      peer_max_head: usize::MAX,
      max_header_block,
      peer_max_stream: u32::MAX,
      decoder: HpackDecoder::new(),
      encoder: HpackEncoder::new(),
      stream_map: HashMap::new(),
      out: Out::new(),
      pending_head: None,
      extra,
    }
  }

  /// Configures the inbound `SETTINGS_MAX_FRAME_SIZE` this endpoint accepts.
  ///
  /// # Errors
  ///
  /// Returns [`ErrorKind::InvalidInput`] when `max_frame_size` is outside
  /// `MAX_FRAME_SIZE..=MAX_FRAME_SIZE_LIMIT`.
  pub fn with_max_frame_size(mut self, max_frame_size: usize) -> IoResult<Self> {
    self.set_max_frame_size(max_frame_size)?;
    Ok(self)
  }

  /// Updates the inbound `SETTINGS_MAX_FRAME_SIZE` this endpoint accepts.
  ///
  /// # Errors
  ///
  /// Returns [`ErrorKind::InvalidInput`] when `max_frame_size` is outside
  /// `MAX_FRAME_SIZE..=MAX_FRAME_SIZE_LIMIT`.
  pub fn set_max_frame_size(&mut self, max_frame_size: usize) -> IoResult<()> {
    if !valid_max_frame_size(max_frame_size) {
      return Err(IoError::new(ErrorKind::InvalidInput));
    }
    self.max_frame_size = max_frame_size;
    Ok(())
  }

  /// Synchronizes `fr` with this connection's configured `max_frame_size`.
  ///
  /// # Errors
  ///
  /// Returns [`ErrorKind::InvalidInput`] when the configured limit is outside
  /// the RFC 9113 range.
  pub fn sync_reader(&self, fr: &mut FrameReader) -> IoResult<()> {
    fr.set_max_frame_size(self.max_frame_size)
  }

  /// Queues a `SETTINGS` frame combining `pair_li` with this connection's
  /// configured `SETTINGS_MAX_FRAME_SIZE`.
  ///
  /// Any `SETTING_MAX_FRAME` entry already in `pair_li` is replaced by
  /// `self.max_frame_size` so the advertised value stays consistent.
  pub fn push_init_settings(&mut self, pair_li: &[(u16, u32)]) {
    let mut out_li: SmallVec<[(u16, u32); 8]> = SmallVec::with_capacity(pair_li.len() + 1);
    for &pair in pair_li {
      if pair.0 != SETTING_MAX_FRAME {
        out_li.push(pair);
      }
    }
    out_li.push((SETTING_MAX_FRAME, self.max_frame_size as u32));
    self.out.push(setting_frame(&out_li));
  }

  /// Whether a header block is still waiting for its `CONTINUATION` frames.
  #[inline]
  pub const fn has_pending_head(&self) -> bool {
    self.pending_head.is_some()
  }

  /// Dispatches one frame and returns whether the connection stays alive.
  pub fn handle_frame<R: Role<E, X>>(&mut self, frame: Frame, role: &mut R) -> bool {
    if self.closed {
      return false;
    }
    // A peer that never reads lets every control reply stay queued. Once the
    // backlog reaches the bound the transport is flooded, so the connection
    // fails before the next frame can add to it.
    if self.out.ctrl_pending() >= MAX_PENDING_CTRL {
      self.out.clear();
      return self.fail_conn(role, CODE_CALM, TXT_CTRL_FLOOD);
    }
    if !role.begin(self, &frame) {
      return false;
    }
    // RFC 9113 section 4.3: no frame other than CONTINUATION may interleave
    // with an open header block.
    if self.pending_head.is_some() && frame.kind != FRAME_CONTINUATION {
      return self.fail_conn(role, CODE_PROTOCOL, TXT_INTERLEAVE);
    }
    match frame.kind {
      FRAME_DATA => self.on_data(frame, role),
      FRAME_HEADER => self.on_head(frame, role),
      FRAME_PRIORITY => self.on_priority(frame, role),
      FRAME_RST_STREAM => self.on_rst(frame, role),
      FRAME_SETTING => self.on_setting(frame, role),
      FRAME_PUSH_PROMISE => self.on_push(frame, role),
      FRAME_PING => self.on_ping(frame, role),
      FRAME_GOAWAY => self.on_goaway(frame, role),
      FRAME_WINDOW_UPDATE => self.on_window(frame, role),
      FRAME_CONTINUATION => self.on_continuation(frame, role),
      _ => true,
    }
  }

  /// Queues a `WINDOW_UPDATE` for `id` and wakes the writer.
  pub fn push_window<R: Role<E, X>>(&mut self, role: &mut R, id: u32, inc: usize) {
    self.out.push_window(id, inc);
    role.wake_write();
  }

  /// Queues a control frame and wakes the writer.
  pub fn push_frame<R: Role<E, X>>(
    &mut self,
    role: &mut R,
    kind: u8,
    flag: u8,
    id: u32,
    payload: &[u8],
  ) {
    self.out.push_frame(kind, flag, id, payload);
    role.wake_write();
  }

  /// Sends a connection `WINDOW_UPDATE` for every pending credit.
  pub fn flush_credit<R: Role<E, X>>(&mut self, role: &mut R) {
    if self.closed {
      return;
    }
    if let Some(inc) = self.flow.take() {
      self.push_window(role, 0, inc);
    }
  }

  /// Flushes the connection credit once it reaches half a window.
  pub fn maybe_flush_credit<R: Role<E, X>>(&mut self, role: &mut R) {
    if self.flow.due() {
      self.flush_credit(role);
    }
  }

  /// Accumulates `len` consumed bytes into the stream credit of `slot`.
  pub fn credit_stream<R: Role<E, X>>(&mut self, role: &mut R, slot: &Rc<Slot<E>>, len: usize) {
    if let Some(inc) = slot.flow.consume(len) {
      self.push_window(role, slot.id, inc);
    }
  }

  /// Handles one `DATA` frame.
  fn on_data<R: Role<E, X>>(&mut self, frame: Frame, role: &mut R) -> bool {
    if frame.id == 0 {
      return self.fail_conn(role, CODE_PROTOCOL, TXT_STREAM_ZERO);
    }
    if self.ids.is_idle(frame.id) {
      return self.fail_conn(role, CODE_PROTOCOL, TXT_IDLE_STREAM);
    }
    let Some(range) = body_range(&frame) else {
      return self.fail_conn(role, CODE_PROTOCOL, TXT_PADDING);
    };
    // RFC 9113 section 6.1: the entire DATA payload spends flow control,
    // including the pad length byte and the padding itself.
    let full = frame.payload.len() as i64;
    if !self.flow.spend(full) {
      return self.fail_conn(role, CODE_FLOW, TXT_WINDOW_OVER);
    }
    role.on_data(self, frame, full, range)
  }

  /// Handles one `HEADERS` frame.
  fn on_head<R: Role<E, X>>(&mut self, frame: Frame, role: &mut R) -> bool {
    if frame.id == 0 {
      return self.fail_conn(role, CODE_PROTOCOL, TXT_STREAM_ZERO);
    }
    if !R::HEAD_OPENS_STREAM && self.ids.is_idle(frame.id) {
      return self.fail_conn(role, CODE_PROTOCOL, TXT_IDLE_STREAM);
    }
    let Some(range) = body_range(&frame) else {
      return self.fail_conn(role, CODE_PROTOCOL, TXT_PADDING);
    };
    let start = if frame.flag & FLAG_PRIORITY != 0 {
      range.start + 5
    } else {
      range.start
    };
    if start > range.end {
      return self.fail_conn(role, CODE_FRAME_SIZE, TXT_PADDING);
    }
    // An unpadded, unprioritized block is the whole payload and moves on
    // without a second view.
    let block = if frame.flag & (FLAG_PADDED | FLAG_PRIORITY) == 0 {
      frame.payload
    } else if start == range.end {
      LocalBuf::new()
    } else {
      frame.payload.slice(start..range.end)
    };
    if block.len() > self.max_header_block {
      return self.fail_conn(role, CODE_CALM, TXT_HEAD_BLOCK);
    }
    let end_stream = frame.flag & FLAG_END_STREAM != 0;
    if frame.flag & FLAG_END_HEADER != 0 {
      return role.on_head(self, frame.id, block, end_stream);
    }
    self.pending_head = Some(PendingHead::with_limit(
      frame.id,
      end_stream,
      block,
      self.max_header_block,
    ));
    true
  }

  /// Handles one `PRIORITY` frame, whose tree is ignored per RFC 9113.
  fn on_priority<R: Role<E, X>>(&mut self, frame: Frame, role: &mut R) -> bool {
    if frame.id == 0 {
      return self.fail_conn(role, CODE_PROTOCOL, TXT_STREAM_ZERO);
    }
    if frame.payload.len() != 5
      && let Some(slot) = self.stream_map.get(&frame.id).cloned()
    {
      return role.reset(self, &slot, CODE_FRAME_SIZE, TXT_FRAME_SIZE);
    }
    true
  }

  /// Handles one `RST_STREAM` frame.
  fn on_rst<R: Role<E, X>>(&mut self, frame: Frame, role: &mut R) -> bool {
    if frame.id == 0 {
      return self.fail_conn(role, CODE_PROTOCOL, TXT_STREAM_ZERO);
    }
    if frame.payload.len() != 4 {
      return self.fail_conn(role, CODE_FRAME_SIZE, TXT_FRAME_SIZE);
    }
    if self.ids.is_idle(frame.id) {
      return self.fail_conn(role, CODE_PROTOCOL, TXT_IDLE_STREAM);
    }
    let code = read_u32(frame.payload.as_slice());
    if let Some(slot) = self.stream_map.get(&frame.id).cloned() {
      return role.abort(self, &slot, code);
    }
    role.on_closed_rst(self, frame.id, code)
  }

  /// Handles one `SETTINGS` frame and acknowledges a non-ACK one.
  fn on_setting<R: Role<E, X>>(&mut self, frame: Frame, role: &mut R) -> bool {
    if frame.id != 0 {
      return self.fail_conn(role, CODE_PROTOCOL, TXT_STREAM_ZERO);
    }
    let raw = frame.payload.as_slice();
    if frame.flag & FLAG_ACK != 0 {
      if !raw.is_empty() {
        return self.fail_conn(role, CODE_FRAME_SIZE, TXT_FRAME_SIZE);
      }
      return true;
    }
    if raw.len() % 6 != 0 {
      return self.fail_conn(role, CODE_FRAME_SIZE, TXT_SETTING_LEN);
    }
    for pair in raw.as_chunks::<6>().0 {
      let key = u16::from_be_bytes([pair[0], pair[1]]);
      let val = read_u32(&pair[2..6]);
      if !self.apply_setting(role, key, val) {
        return false;
      }
    }
    self.push_frame(role, FRAME_SETTING, FLAG_ACK, 0, &[]);
    true
  }

  /// Applies one setting pair, returning whether the connection stays alive.
  fn apply_setting<R: Role<E, X>>(&mut self, role: &mut R, key: u16, val: u32) -> bool {
    match key {
      SETTING_HEADER_TABLE => {
        self.encoder.set_max_size(val as usize);
        true
      }
      SETTING_ENABLE_PUSH => {
        if !role.accept_push(self, val) {
          return self.fail_conn(role, CODE_PROTOCOL, TXT_PEER_SETTING);
        }
        true
      }
      SETTING_MAX_STREAM => {
        self.peer_max_stream = val;
        role.wake_send();
        true
      }
      SETTING_INITIAL_WINDOW => {
        if i64::from(val) > MAX_WINDOW {
          return self.fail_conn(role, CODE_FLOW, TXT_WINDOW_OVER);
        }
        let next = i64::from(val);
        let delta = next - self.peer_win;
        if self
          .stream_map
          .values()
          .any(|slot| slot.flow.send.get() + delta > MAX_WINDOW)
        {
          return self.fail_conn(role, CODE_FLOW, TXT_WINDOW_OVER);
        }
        self.peer_win = next;
        for slot in self.stream_map.values() {
          slot.flow.send.set(slot.flow.send.get() + delta);
        }
        role.wake_send();
        true
      }
      SETTING_MAX_FRAME => {
        if !valid_max_frame_size(val as usize) {
          return self.fail_conn(role, CODE_PROTOCOL, TXT_FRAME_SIZE);
        }
        self.peer_max_frame = val as usize;
        true
      }
      SETTING_MAX_HEAD => {
        self.peer_max_head = val as usize;
        true
      }
      _ => true,
    }
  }

  /// Handles one `PUSH_PROMISE` frame, which this stack never allows.
  fn on_push<R: Role<E, X>>(&mut self, frame: Frame, role: &mut R) -> bool {
    if frame.id == 0 {
      return self.fail_conn(role, CODE_PROTOCOL, TXT_STREAM_ZERO);
    }
    self.fail_conn(role, CODE_PROTOCOL, TXT_PUSH_OFF)
  }

  /// Handles one `PING` frame and acknowledges a non-ACK one.
  fn on_ping<R: Role<E, X>>(&mut self, frame: Frame, role: &mut R) -> bool {
    if frame.id != 0 {
      return self.fail_conn(role, CODE_PROTOCOL, TXT_STREAM_ZERO);
    }
    if frame.payload.len() != 8 {
      return self.fail_conn(role, CODE_FRAME_SIZE, TXT_FRAME_SIZE);
    }
    if frame.flag & FLAG_ACK == 0 {
      self.push_frame(role, FRAME_PING, FLAG_ACK, 0, frame.payload.as_slice());
    }
    true
  }

  /// Handles one `GOAWAY` frame.
  fn on_goaway<R: Role<E, X>>(&mut self, frame: Frame, role: &mut R) -> bool {
    if frame.id != 0 {
      return self.fail_conn(role, CODE_PROTOCOL, TXT_STREAM_ZERO);
    }
    let raw = frame.payload.as_slice();
    if raw.len() < 8 {
      return self.fail_conn(role, CODE_FRAME_SIZE, TXT_FRAME_SIZE);
    }
    let last = read_u32(raw) & MAX_STREAM_ID;
    let code = read_u32(&raw[4..8]);
    role.peer_goaway(self, last, code)
  }

  /// Handles one `WINDOW_UPDATE` frame.
  fn on_window<R: Role<E, X>>(&mut self, frame: Frame, role: &mut R) -> bool {
    // RFC 9113 section 6.9 makes a wrong payload length a connection error
    // regardless of the stream the frame names.
    if frame.payload.len() != 4 {
      return self.fail_conn(role, CODE_FRAME_SIZE, TXT_FRAME_SIZE);
    }
    if frame.id != 0 && self.ids.is_idle(frame.id) {
      return self.fail_conn(role, CODE_PROTOCOL, TXT_IDLE_STREAM);
    }
    let inc = read_u32(frame.payload.as_slice()) & MAX_STREAM_ID;
    if inc == 0 {
      if frame.id == 0 {
        return self.fail_conn(role, CODE_PROTOCOL, TXT_WINDOW_ZERO);
      }
      if let Some(slot) = self.stream_map.get(&frame.id).cloned() {
        return role.reset(self, &slot, CODE_PROTOCOL, TXT_WINDOW_ZERO);
      }
      return true;
    }
    if frame.id == 0 {
      if !self.flow.grant(inc) {
        return self.fail_conn(role, CODE_FLOW, TXT_WINDOW_OVER);
      }
    } else if let Some(slot) = self.stream_map.get(&frame.id)
      && !slot.flow.grant(inc)
    {
      let slot = Rc::clone(slot);
      return role.reset(self, &slot, CODE_FLOW, TXT_WINDOW_OVER);
    }
    role.wake_send();
    true
  }

  /// Handles one `CONTINUATION` frame.
  fn on_continuation<R: Role<E, X>>(&mut self, frame: Frame, role: &mut R) -> bool {
    let Some(mut pending) = self.pending_head.take() else {
      return self.fail_conn(role, CODE_PROTOCOL, TXT_NO_PENDING);
    };
    if pending.id != frame.id {
      return self.fail_conn(role, CODE_PROTOCOL, TXT_NO_PENDING);
    }
    if let Err(err) = pending.push(frame.payload.as_slice()) {
      return match err {
        HeadFragErr::Empty => self.fail_conn(role, CODE_FRAME_SIZE, TXT_HEAD_FRAG),
        HeadFragErr::Block => self.fail_conn(role, CODE_CALM, TXT_HEAD_BLOCK),
      };
    }
    if frame.flag & FLAG_END_HEADER == 0 {
      self.pending_head = Some(pending);
      return true;
    }
    let (id, end_stream, block) = pending.finish();
    role.on_head(self, id, block, end_stream)
  }

  /// Fails the whole connection with `code` and queues a `GOAWAY`.
  pub fn fail_conn<R: Role<E, X>>(
    &mut self,
    role: &mut R,
    code: u32,
    detail: &'static str,
  ) -> bool {
    if self.closed {
      return false;
    }
    let fail = Fail {
      code,
      detail,
      link_eof: false,
    };
    self.closed = true;
    role.fail_all(self, fail);
    let payload = goaway_payload(role.goaway_last(self), code);
    self.out.push_frame(FRAME_GOAWAY, 0, 0, &payload);
    role.wake_write();
    false
  }

  /// Fails every stream after the transport ended, without a `GOAWAY`.
  pub fn fail_link<R: Role<E, X>>(&mut self, role: &mut R, fail: Fail) {
    if self.closed {
      return;
    }
    self.closed = true;
    role.fail_all(self, fail);
    role.wake_write();
  }

  /// Drains the stream map, applying `f` to every slot.
  ///
  /// The caller owns the endpoint-specific bookkeeping that follows, such as
  /// waking its gates; the shared map is empty afterwards.
  pub fn take_slot(&mut self, mut f: impl FnMut(&Rc<Slot<E>>)) {
    for (_, slot) in mem::take(&mut self.stream_map) {
      f(&slot);
    }
  }

  /// Removes `slot` once both directions ended.
  ///
  /// The endpoint decides when the remote side ended, so the caller checks
  /// that before removing.
  pub fn remove_slot(&mut self, slot: &Rc<Slot<E>>) -> bool {
    if !slot.removed.replace(true) {
      self.stream_map.remove(&slot.id);
      return true;
    }
    false
  }
}
