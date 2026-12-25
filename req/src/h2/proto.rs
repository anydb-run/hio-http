//! Client half of the frame state machine: response semantics and wakeups.

use core::ops::Range;
use std::rc::Rc;

use hio_buf::LocalBuf;
use hio_h2::{
  frame::{
    CODE_CALM, CODE_COMPRESSION, CODE_FLOW, CODE_PROTOCOL, CODE_REFUSED, CODE_STREAM_CLOSED,
    FLAG_END_STREAM, FRAME_RST_STREAM, Frame,
  },
  hpack::trailer_ok,
  mux::conn::{Fail, Role, TXT_HEAD_BLOCK, TXT_WINDOW_OVER},
};
use hio_http_base::grammar::{DEFAULT_MAX_FIELD_CNT, bodyless_status};

use super::{
  MAX_HEADER_BLOCK, TXT_BAD_HEAD,
  head::build_head,
  state::{Shared, State, StreamSlot},
};
use crate::{MAX_INFO_CNT, TXT_INFO_FLOOD};

/// Stream reset by the peer.
const TXT_RST_BY_PEER: &str = "stream reset by the peer";
/// Stream the peer left unprocessed before `GOAWAY`.
const TXT_GOAWAY_UNPROCESSED: &str = "stream not processed before GOAWAY";
/// `DATA` that arrives after the peer already ended the stream.
const TXT_DATA_CLOSED: &str = "DATA on a half-closed stream";
/// `DATA` that arrives before the response head.
const TXT_DATA_NO_HEAD: &str = "DATA before the response head";
/// `DATA` that arrives on a response whose status forbids a body.
const TXT_BODY_NOT_ALLOWED: &str = "DATA on a bodyless response";
/// Body that overruns its declared length or ends before reaching it.
const TXT_LENGTH: &str = "response body does not match content-length";
/// Header block that decoded more fields than the budget allows.
const TXT_HEAD_FIELD: &str = "too many header fields";
/// `HEADERS` that arrives after the peer already ended the stream.
const TXT_HEAD_CLOSED: &str = "HEADERS on an ended stream";
/// Trailer section that does not carry `END_STREAM`.
const TXT_TRAILER_END: &str = "trailer section without END_STREAM";
/// Informational `1xx` head that also carries `END_STREAM`.
const TXT_INFO_END: &str = "informational response with END_STREAM";
/// Client role of the shared state machine.
pub(super) struct ClientRole<'a> {
  /// Wakes senders blocked on flow-control windows.
  pub(super) send: &'a super::Gate,
  /// Wakes the writer after queued frames.
  pub(super) write: &'a super::Gate,
}

impl Role<super::state::RecvSide, ()> for ClientRole<'_> {
  const HEAD_OPENS_STREAM: bool = false;

  fn on_data(&mut self, conn: &mut State, frame: Frame, full: i64, range: Range<usize>) -> bool {
    let data = frame.payload.slice(range);
    let Some(slot) = conn.stream_map.get(&frame.id).cloned() else {
      // DATA for a closed stream already charged the connection window in
      // `Conn::on_data`. Returning that credit through the half-window batch
      // path keeps a burst of tiny frames from queuing one `WINDOW_UPDATE`
      // each and flooding `ctrl_pending`.
      conn.maybe_flush_credit(self);
      return true;
    };
    if !slot.flow.spend(full) {
      // The stream overran its own window, but the peer still spent these bytes
      // of the connection window, whose credit is already queued.
      self.reset(conn, &slot, CODE_FLOW, TXT_WINDOW_OVER);
      return true;
    }
    let end = frame.flag & FLAG_END_STREAM != 0;
    let (failed, ended) = {
      let recv = slot.extra.recv.borrow();
      (recv.fail.is_some(), recv.end)
    };
    if failed || ended {
      // The payload dies with the stream, but the bytes were received, so the
      // connection window still owes the peer its credit.
      if ended && !failed {
        self.reset(conn, &slot, CODE_STREAM_CLOSED, TXT_DATA_CLOSED);
      }
      conn.maybe_flush_credit(self);
      return true;
    }
    // RFC 9113 section 8.1: a HEADERS frame must precede any DATA frame, so a
    // body byte can never reach the application before its response head.
    if !slot.extra.recv.borrow().head_done {
      self.reset(conn, &slot, CODE_PROTOCOL, TXT_DATA_NO_HEAD);
      return true;
    }
    // RFC 9113 section 8.1: a 204, 205 or 304 response, or any response to a
    // HEAD request, never carries content, so a non-empty DATA frame is a
    // protocol error. An empty DATA frame is legal.
    if !data.is_empty() && !slot.extra.recv.borrow().body_allowed {
      self.reset(conn, &slot, CODE_PROTOCOL, TXT_BODY_NOT_ALLOWED);
      return true;
    }
    // Padding never reaches the application, so its share of the stream window
    // returns through the same batched credit path as consumed bytes.
    let pad = frame.payload.len() - data.len();
    {
      let mut recv = slot.extra.recv.borrow_mut();
      if !recv.accept_frame(data.len(), end) {
        drop(recv);
        self.reset(conn, &slot, CODE_PROTOCOL, TXT_LENGTH);
        return true;
      }
      recv.chunk_li.push_back(data);
    }
    conn.credit_stream(self, &slot, pad);
    if end {
      maybe_remove(conn, &slot, self.send);
    }
    conn.maybe_flush_credit(self);
    slot.gate.bump();
    true
  }

  fn on_head(&mut self, conn: &mut State, id: u32, block: LocalBuf, end: bool) -> bool {
    let slot = conn.stream_map.get(&id).cloned();
    self.apply_head(conn, slot.as_ref(), block, end)
  }

  fn reset(
    &mut self,
    conn: &mut State,
    slot: &Rc<StreamSlot>,
    code: u32,
    detail: &'static str,
  ) -> bool {
    self.fail_slot(
      conn,
      slot,
      Fail {
        code,
        detail,
        link_eof: false,
      },
    );
    conn.push_frame(self, FRAME_RST_STREAM, 0, slot.id, &code.to_be_bytes());
    true
  }

  fn abort(&mut self, conn: &mut State, slot: &Rc<StreamSlot>, code: u32) -> bool {
    self.fail_slot(
      conn,
      slot,
      Fail {
        code,
        detail: TXT_RST_BY_PEER,
        link_eof: false,
      },
    );
    true
  }

  fn fail_all(&mut self, conn: &mut State, fail: Fail) {
    conn.take_slot(|slot| {
      slot.extra.fail(fail);
      slot.removed.set(true);
      slot.gate.bump();
    });
    self.send.bump();
  }

  fn accept_push(&mut self, _conn: &mut State, val: u32) -> bool {
    // RFC 9113 section 6.5.2: a server may include this setting only with a
    // value of zero, so anything else is a connection error.
    val == 0
  }

  fn peer_goaway(&mut self, conn: &mut State, last: u32, _code: u32) -> bool {
    conn.goaway = true;
    // No slot may free once `goaway` is set, so a waiter on the send gate must
    // wake even when `last` covers every in-flight stream and none is failed.
    self.send.bump();
    let id_li: Vec<u32> = conn
      .stream_map
      .keys()
      .copied()
      .filter(|&id| id > last)
      .collect();
    for id in id_li {
      if let Some(slot) = conn.stream_map.get(&id).cloned() {
        self.fail_slot(
          conn,
          &slot,
          Fail {
            code: CODE_REFUSED,
            detail: TXT_GOAWAY_UNPROCESSED,
            link_eof: false,
          },
        );
      }
    }
    true
  }

  fn wake_send(&self) {
    self.send.bump();
  }

  fn wake_write(&self) {
    self.write.bump();
  }
}

impl ClientRole<'_> {
  /// Decodes one complete header block into the stream slot.
  ///
  /// The block is always decoded, even when the stream was already removed, so
  /// the connection-scoped HPACK dynamic table stays in sync. A malformed head
  /// resets only its own stream; a decompression failure is a connection error.
  fn apply_head(
    &mut self,
    conn: &mut State,
    slot: Option<&Rc<StreamSlot>>,
    block: LocalBuf,
    end: bool,
  ) -> bool {
    // The whole block is always decoded so the connection-scoped dynamic table
    // stays in step with the peer; an oversized list fails only its stream.
    // `MAX_HEADER_BLOCK` is a header list size, so it matches the outbound
    // `head_size` accounting byte for byte.
    let decoded = match conn
      .decoder
      .decode_buf(&block, MAX_HEADER_BLOCK, DEFAULT_MAX_FIELD_CNT)
    {
      Ok(decoded) => decoded,
      Err(_) => {
        return conn.fail_conn(self, CODE_COMPRESSION, TXT_BAD_HEAD);
      }
    };
    let Some(slot) = slot else {
      return true;
    };
    if decoded.oversize {
      let detail = if decoded.field_cnt_over {
        TXT_HEAD_FIELD
      } else {
        TXT_HEAD_BLOCK
      };
      self.reset(conn, slot, CODE_CALM, detail);
      return true;
    }
    let field_li = decoded.field_li;
    let (head_done, ended) = {
      let recv = slot.extra.recv.borrow();
      (recv.head_done, recv.end)
    };
    // RFC 9113 section 5.1: any frame other than `RST_STREAM` after the peer
    // ended the stream is a stream error, so the block above was still decoded
    // to keep the connection-scoped dynamic table in sync.
    if ended {
      self.reset(conn, slot, CODE_STREAM_CLOSED, TXT_HEAD_CLOSED);
      return true;
    }
    if head_done {
      // Only a trailer section may follow the final response head, and it must
      // end the stream itself.
      if !end {
        self.reset(conn, slot, CODE_PROTOCOL, TXT_TRAILER_END);
        return true;
      }
      if !trailer_ok(&field_li) {
        self.reset(conn, slot, CODE_PROTOCOL, TXT_BAD_HEAD);
        return true;
      }
      if !slot.extra.recv.borrow_mut().accept_frame(0, true) {
        self.reset(conn, slot, CODE_PROTOCOL, TXT_LENGTH);
        return true;
      }
      maybe_remove(conn, slot, self.send);
      slot.gate.bump();
      return true;
    }
    let (head, content_len) = match build_head(field_li) {
      Ok(head) => head,
      Err(detail) => {
        self.reset(conn, slot, CODE_PROTOCOL, detail);
        return true;
      }
    };
    // RFC 9113 section 8.1: an informational `1xx` head only precedes the final
    // response and never ends the stream. A peer that sets `END_STREAM` on one
    // gets a stream error; a peer that keeps them coming hits the cap instead of
    // spending the connection on blocks the application never sees.
    if (100..200).contains(&head.status()) {
      if end {
        self.reset(conn, slot, CODE_PROTOCOL, TXT_INFO_END);
        return true;
      }
      let cnt = {
        let mut recv = slot.extra.recv.borrow_mut();
        recv.info_cnt += 1;
        recv.info_cnt
      };
      if cnt > MAX_INFO_CNT {
        self.reset(conn, slot, CODE_CALM, TXT_INFO_FLOOD);
      }
      return true;
    }
    {
      let mut recv = slot.extra.recv.borrow_mut();
      recv.body_allowed &= !bodyless_status(head.status());
      // HEAD and 304 can describe a representation without sending it.
      if recv.body_allowed {
        recv.remaining = content_len;
      }
      if !recv.accept_frame(0, end) {
        drop(recv);
        self.reset(conn, slot, CODE_PROTOCOL, TXT_LENGTH);
        return true;
      }
      recv.head = Some(head);
      recv.head_done = true;
    }
    if end {
      maybe_remove(conn, slot, self.send);
    }
    slot.gate.bump();
    true
  }

  /// Fails one stream in place and releases its queued blocks.
  ///
  /// The queued bytes were already credited to the connection window on
  /// arrival, so dropping them needs no credit repair; flushing here returns
  /// whatever credit the half-window threshold had not reached yet.
  fn fail_slot(&mut self, conn: &mut State, slot: &Rc<StreamSlot>, fail: Fail) {
    slot.extra.fail(fail);
    conn.remove_slot(slot);
    slot.gate.bump();
    // A sender blocked on this stream or on the connection window must observe
    // the failure.
    self.send.bump();
    conn.flush_credit(self);
  }
}

/// Removes `slot` once both directions ended.
pub(super) fn maybe_remove(conn: &mut State, slot: &Rc<StreamSlot>, send: &super::Gate) {
  if !slot.local_end.get() {
    return;
  }
  if !slot.extra.recv.borrow().end {
    return;
  }
  if conn.remove_slot(slot) {
    // A request waiting for a concurrency slot can proceed now.
    send.bump();
  }
}

impl Shared {
  /// Client role view of the connection gates.
  pub(super) fn role(&self) -> ClientRole<'_> {
    ClientRole {
      send: &self.send_gate,
      write: &self.write_gate,
    }
  }

  /// Sends one frame and returns whether the connection stays alive.
  pub(super) fn handle_frame(&self, frame: Frame) -> bool {
    let mut role = self.role();
    self.state.borrow_mut().handle_frame(frame, &mut role)
  }

  /// Removes `slot` once both directions ended.
  pub(super) fn maybe_remove(&self, st: &mut State, slot: &Rc<StreamSlot>) {
    maybe_remove(st, slot, &self.send_gate);
  }

  /// Sends a connection `WINDOW_UPDATE` for every pending credit.
  pub(super) fn flush_conn_credit(&self, st: &mut State) {
    let mut role = self.role();
    st.flush_credit(&mut role);
  }

  /// Accumulates `len` into the stream credit of `slot`.
  pub(super) fn credit_stream(&self, st: &mut State, slot: &Rc<StreamSlot>, len: usize) {
    let mut role = self.role();
    st.credit_stream(&mut role, slot, len);
  }

  /// Fails the connection with `code` and queues a `GOAWAY`.
  ///
  /// Used when the peer broke the framing but the transport can still carry the
  /// final `GOAWAY`; a transport failure goes through [`Shared::fail_link`]
  /// instead.
  pub(super) fn fail_conn(&self, code: u32, detail: &'static str) {
    let mut role = self.role();
    self.state.borrow_mut().fail_conn(&mut role, code, detail);
  }

  /// Fails every stream after the transport ended, without a `GOAWAY`.
  pub(super) fn fail_link(&self, fail: Fail) {
    let mut role = self.role();
    self.state.borrow_mut().fail_link(&mut role, fail);
  }
}
