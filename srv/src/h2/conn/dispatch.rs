//! Frame dispatch and the server role of the shared state machine.

use core::{cell::RefCell, ops::Range};
use std::{net::SocketAddr, rc::Rc};

use hio_buf::LocalBuf;
use hio_h2::{
  frame::{
    CODE_CANCEL, CODE_FLOW, CODE_PROTOCOL, CODE_STREAM_CLOSED, FLAG_ACK, FLAG_END_STREAM,
    FLAG_PADDED, FRAME_RST_STREAM, FRAME_SETTING, Frame, INITIAL_WINDOW, MAX_FRAME_SIZE,
    SETTING_HEADER_TABLE, SETTING_INITIAL_WINDOW, SETTING_MAX_FRAME, SETTING_MAX_HEAD,
    SETTING_MAX_STREAM, setting_frame,
  },
  gate::Gate,
  hpack::MAX_DYNAMIC_TABLE_SIZE,
  mux::conn::{Fail, Role},
};
use hio_sync::Gate as RequestGate;

use super::{
  lifecycle::{finish_request, note_reset_or_fail, process_head, reset_stream},
  state::{ServerExtra, ServerSide, State, StreamSlot, end_recv, new_state},
};
use crate::{error::SrvError, h2::H2Cfg, layer::Service, server::App};

/// Stream reset by this server.
const TXT_STREAM_RESET: &str = "stream reset";
/// Header block that does not decode.
pub(super) const TXT_BAD_HEAD: &str = "malformed request header list";

/// Per-connection facts one frame handler needs.
pub(crate) struct RequestEnv<S, C> {
  /// Router that serves every accepted request.
  pub(crate) router: Rc<App<S, C>>,
  /// Connection tuning.
  pub(crate) cfg: H2Cfg,
  /// Connected peer.
  pub(crate) peer: SocketAddr,
  /// Value advertised in `Alt-Svc`.
  pub(crate) alt_svc: Option<&'static str>,
}

/// Connection state shared by the reader, writer and every request task.
pub(crate) struct Shared {
  pub(crate) request: Rc<RequestGate>,
  /// Multiplexer state.
  pub(crate) state: RefCell<State>,
  /// Wakes response writers when a window grows or the connection closes.
  pub(crate) send_gate: Gate,
  /// Wakes the writer when a frame is queued or the connection closes.
  pub(crate) write_gate: Gate,
  /// Wakes the drain watcher when the stream table changes.
  pub(crate) drain_gate: Gate,
}

/// Server role of the shared state machine.
pub(crate) struct ServerRole<'a, S, C> {
  /// Connection gates and stream table.
  pub(crate) shared: &'a Rc<Shared>,
  /// Per-connection request facts.
  pub(crate) env: &'a RequestEnv<S, C>,
}

impl Shared {
  /// Creates a connection with the initial server settings queued.
  pub(crate) fn new(cfg: &H2Cfg) -> Self {
    let mut st = new_state();
    st.out.push(setting_frame(&[
      (SETTING_HEADER_TABLE, MAX_DYNAMIC_TABLE_SIZE as u32),
      (SETTING_MAX_STREAM, cfg.max_stream),
      (SETTING_INITIAL_WINDOW, INITIAL_WINDOW as u32),
      (SETTING_MAX_FRAME, MAX_FRAME_SIZE as u32),
      (
        SETTING_MAX_HEAD,
        cfg.max_head_len.min(u32::MAX as usize) as u32,
      ),
    ]));
    Self {
      request: Rc::new(RequestGate::new()),
      state: RefCell::new(st),
      send_gate: Gate::new(),
      write_gate: Gate::new(),
      drain_gate: Gate::new(),
    }
  }

  /// Sends one frame and returns whether the connection stays alive.
  pub(crate) fn handle_frame<S: 'static, C: Service<S> + 'static>(
    self: &Rc<Self>,
    frame: Frame,
    env: &RequestEnv<S, C>,
  ) -> bool {
    let mut st = self.state.borrow_mut();
    let mut role = ServerRole { shared: self, env };
    st.handle_frame(frame, &mut role)
  }

  /// Fails the whole connection with `code` and queues a `GOAWAY`.
  pub(crate) fn fail_conn<S: 'static, C: Service<S> + 'static>(
    self: &Rc<Self>,
    env: &RequestEnv<S, C>,
    code: u32,
  ) -> bool {
    let mut st = self.state.borrow_mut();
    let mut role = ServerRole { shared: self, env };
    st.fail_conn(&mut role, code, TXT_STREAM_RESET)
  }

  /// Fails every stream after the transport ended, without a `GOAWAY`.
  pub(crate) fn fail_link(self: &Rc<Self>) {
    let mut st = self.state.borrow_mut();
    if st.closed {
      return;
    }
    st.closed = true;
    self.abort_all(&mut st);
    drop(st);
    self.write_gate.bump();
  }

  /// Aborts every tracked stream and wakes the drain watcher.
  pub(crate) fn abort_all(&self, st: &mut State) {
    st.take_slot(|slot| {
      slot.extra.abort();
      slot.gate.bump();
    });
    st.extra.deadline.clear();
    self.send_gate.bump();
    self.drain_gate.bump();
  }

  /// Credits consumed payload bytes back to the stream RX window.
  pub(crate) fn credit_stream_rx(&self, stream_id: u32, len: usize) {
    if len == 0 {
      return;
    }
    let mut st = self.state.borrow_mut();
    if st.closed {
      return;
    }
    let Some(slot) = st.stream_map.get(&stream_id).cloned() else {
      return;
    };
    if let Some(inc) = slot.flow.consume(len) {
      st.out.push_window(stream_id, inc);
      drop(st);
      self.write_gate.bump();
    }
  }
}

impl<S: 'static, C: Service<S> + 'static> Role<ServerSide, ServerExtra> for ServerRole<'_, S, C> {
  const HEAD_OPENS_STREAM: bool = true;

  fn begin(&mut self, conn: &mut State, frame: &Frame) -> bool {
    // RFC 9113 section 3.5: the first frame after the preface must be a
    // non-ACK SETTINGS frame; anything else is a connection error.
    if !conn.extra.got_setting {
      if frame.kind != FRAME_SETTING || frame.flag & FLAG_ACK != 0 {
        return conn.fail_conn(self, CODE_PROTOCOL, TXT_BAD_HEAD);
      }
      conn.extra.got_setting = true;
    }
    true
  }

  fn on_data(&mut self, conn: &mut State, frame: Frame, full: i64, range: Range<usize>) -> bool {
    // A stream this server already reset may still have DATA frames in flight.
    // They die against the recorded allowance instead of drawing another
    // RST_STREAM, which the peer cannot act on anyway.
    if let Some(left) = conn.extra.reset_win.get_mut(&frame.id) {
      *left -= full;
      if *left <= 0 {
        conn.extra.reset_win.remove(&frame.id);
      }
      conn.maybe_flush_credit(self);
      return true;
    }
    let Some(slot) = conn.stream_map.get(&frame.id).cloned() else {
      // DATA for a closed stream still counts against the connection window,
      // and the peer is told the stream is closed rather than silently ignored.
      conn.push_frame(
        self,
        FRAME_RST_STREAM,
        0,
        frame.id,
        &CODE_STREAM_CLOSED.to_be_bytes(),
      );
      conn.maybe_flush_credit(self);
      return true;
    };
    // The connection window was already charged by `Conn::on_data`, so only
    // the stream window can fail here. RFC 9113 section 6.9.1 makes a stream
    // window overrun a stream error, not a connection error.
    if !slot.flow.spend(full) {
      conn.maybe_flush_credit(self);
      return reset_stream(self, conn, &slot, CODE_FLOW);
    }
    if slot.extra.remote_end.get() {
      conn.maybe_flush_credit(self);
      return reset_stream(self, conn, &slot, CODE_STREAM_CLOSED);
    }
    if slot.extra.body_timed_out.get() {
      conn.maybe_flush_credit(self);
      return reset_stream(self, conn, &slot, CODE_CANCEL);
    }
    let data_len = range.len();
    let queue = slot.extra.req_queue.borrow().clone();
    if let Some(queue) = queue {
      let have = slot.extra.recv_bytes.get();
      if data_len > self.env.cfg.max_body_len.saturating_sub(have) {
        conn.maybe_flush_credit(self);
        queue.fail(SrvError::BodyTooLarge);
        return reset_stream(self, conn, &slot, CODE_CANCEL);
      }
      let new_have = have.saturating_add(data_len);
      if let Some(want) = slot.extra.content_len.get()
        && new_have as u64 > want
      {
        conn.maybe_flush_credit(self);
        queue.fail(SrvError::BadRequest("content-length exceeded"));
        return reset_stream(self, conn, &slot, CODE_PROTOCOL);
      }
      slot.extra.recv_bytes.set(new_have);
      if queue.is_closed() {
        // Handler dropped `ReqBody` early; credit RX immediately so remaining
        // inbound frames cannot stall the connection window.
        conn.credit_stream(self, &slot, full as usize);
      } else {
        let pad = (full as usize).saturating_sub(data_len);
        if pad > 0 {
          conn.credit_stream(self, &slot, pad);
        }
        let data = if frame.flag & FLAG_PADDED == 0 {
          frame.payload
        } else {
          frame.payload.slice(range)
        };
        queue.push(data);
      }
      if frame.flag & FLAG_END_STREAM != 0 {
        if let Some(want) = slot.extra.content_len.get()
          && want != new_have as u64
        {
          conn.maybe_flush_credit(self);
          queue.fail(SrvError::UnexpectedEof);
          return reset_stream(self, conn, &slot, CODE_PROTOCOL);
        }
        end_recv(conn, &slot);
        queue.finish();
        slot.extra.req_queue.borrow_mut().take();
      }
      conn.maybe_flush_credit(self);
      return true;
    }
    let have = slot.extra.body.borrow().len();
    // The subtraction saturates, so a body ceiling near `usize::MAX` cannot
    // wrap the comparison into accepting an oversized frame.
    if data_len > self.env.cfg.max_body_len.saturating_sub(have) {
      conn.maybe_flush_credit(self);
      return reset_stream(self, conn, &slot, CODE_CANCEL);
    }
    // A declared `content-length` is a hard boundary: once the received bytes
    // pass it the stream is reset at once instead of buffering up to the body
    // ceiling and failing later.
    if let Some(want) = slot.extra.content_len.get()
      && (have as u64).saturating_add(data_len as u64) > want
    {
      conn.maybe_flush_credit(self);
      return reset_stream(self, conn, &slot, CODE_PROTOCOL);
    }
    // An unpadded payload is the whole frame buffer, so it moves into the body
    // without another view.
    let data = if frame.flag & FLAG_PADDED == 0 {
      frame.payload
    } else {
      frame.payload.slice(range)
    };
    slot.extra.body.borrow_mut().put_slice(data.as_slice());
    // Padding never reaches the application, but every received byte still
    // returns through the same batched credit path.
    conn.credit_stream(self, &slot, full as usize);
    if frame.flag & FLAG_END_STREAM != 0 {
      end_recv(conn, &slot);
      finish_request(self, conn, &slot);
    }
    conn.maybe_flush_credit(self);
    true
  }

  fn on_head(&mut self, conn: &mut State, id: u32, block: LocalBuf, end: bool) -> bool {
    process_head(self, conn, id, block, end)
  }

  fn reset(
    &mut self,
    conn: &mut State,
    slot: &Rc<StreamSlot>,
    code: u32,
    _detail: &'static str,
  ) -> bool {
    reset_stream(self, conn, slot, code)
  }

  fn abort(&mut self, conn: &mut State, slot: &Rc<StreamSlot>, _code: u32) -> bool {
    super::lifecycle::abort_slot(self, conn, slot);
    note_reset_or_fail(self, conn)
  }

  fn on_closed_rst(&mut self, conn: &mut State, _id: u32, _code: u32) -> bool {
    note_reset_or_fail(self, conn)
  }

  fn fail_all(&mut self, conn: &mut State, _fail: Fail) {
    self.shared.abort_all(conn);
  }

  fn accept_push(&mut self, _conn: &mut State, val: u32) -> bool {
    val <= 1
  }

  fn goaway_last(&self, conn: &State) -> u32 {
    // A `GOAWAY` already sent is final; a connection failure before any
    // graceful one reports the current high-water mark.
    conn.extra.goaway_last.unwrap_or_else(|| conn.ids.last())
  }

  fn wake_send(&self) {
    self.shared.send_gate.bump();
  }

  fn wake_write(&self) {
    self.shared.write_gate.bump();
  }
}
