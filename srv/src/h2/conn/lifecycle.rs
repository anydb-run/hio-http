//! Request startup and stream lifecycle of the server role.

use core::mem;
use std::rc::Rc;

use hio_buf::LocalBuf;
use hio_exec::{Either, now_ns, select, spawn_local};
use hio_h2::{
  frame::{
    CODE_CALM, CODE_CANCEL, CODE_COMPRESSION, CODE_PROTOCOL, CODE_REFUSED, CODE_STREAM_CLOSED,
    FRAME_RST_STREAM,
  },
  hpack::trailer_ok,
  mux::conn::TXT_RESET_FLOOD,
};
use hio_trait::NS_PER_SEC;

use super::{
  RESET_WIN_CAP,
  dispatch::{ServerRole, TXT_BAD_HEAD},
  state::{State, StreamSlot, end_recv, new_slot},
};
#[cfg(feature = "compress")]
use crate::compress::decompress_request_body;
#[cfg(feature = "compress")]
use crate::response::Response;
use crate::{
  ctx::{Ctx, PeerAddr},
  error::SrvError,
  h1::RequestHead,
  h2::{head::build_request, stream::write_response},
  http::RespCompress,
  layer::Service,
  req_body::{H2BodyQueue, ReqBody},
  server::dur_to_ns,
};

/// Decodes one complete header block and folds it into the stream table.
pub(super) fn process_head<S: 'static, C: Service<S> + 'static>(
  role: &mut ServerRole<'_, S, C>,
  conn: &mut State,
  id: u32,
  block: LocalBuf,
  end_stream: bool,
) -> bool {
  // The block is always decoded, even when the stream is already gone, so the
  // connection-scoped HPACK dynamic table stays in sync. A decoded list above
  // the configured header list size is a stream error, not a compression
  // failure.
  let decoded = match conn.decoder.decode_buf(
    &block,
    role.env.cfg.max_head_len,
    role.env.cfg.max_header_cnt,
  ) {
    Ok(decoded) => decoded,
    Err(_) => return conn.fail_conn(role, CODE_COMPRESSION, TXT_BAD_HEAD),
  };
  let field_li = decoded.field_li;
  if let Some(slot) = conn.stream_map.get(&id).cloned() {
    if slot.extra.remote_end.get() {
      return reset_stream(role, conn, &slot, CODE_STREAM_CLOSED);
    }
    if slot.extra.body_timed_out.get() {
      return reset_stream(role, conn, &slot, CODE_CANCEL);
    }
    if decoded.oversize {
      return reset_stream(role, conn, &slot, CODE_CALM);
    }
    // A second header block on an open stream is a trailer section, which
    // must end the stream and carries no pseudo-header.
    if !end_stream || !trailer_ok(&field_li) {
      return reset_stream(role, conn, &slot, CODE_PROTOCOL);
    }
    if let Some(queue) = slot.extra.req_queue.borrow_mut().take() {
      if let Some(want) = slot.extra.content_len.get()
        && want != slot.extra.recv_bytes.get() as u64
      {
        queue.fail(SrvError::UnexpectedEof);
        return reset_stream(role, conn, &slot, CODE_PROTOCOL);
      }
      end_recv(conn, &slot);
      queue.finish();
      return true;
    }
    end_recv(conn, &slot);
    finish_request(role, conn, &slot);
    return true;
  }
  if id % 2 == 0 {
    return conn.fail_conn(role, CODE_PROTOCOL, TXT_BAD_HEAD);
  }
  if conn.ids.is_used(id) {
    // A header block for a stream that already closed still consumes HPACK
    // state, so only the stream itself is refused.
    conn.push_frame(
      role,
      FRAME_RST_STREAM,
      0,
      id,
      &CODE_STREAM_CLOSED.to_be_bytes(),
    );
    return note_reset_or_fail(role, conn);
  }
  conn.ids.accept(id);
  if conn.goaway {
    conn.push_frame(role, FRAME_RST_STREAM, 0, id, &CODE_REFUSED.to_be_bytes());
    return true;
  }
  if decoded.oversize {
    conn.push_frame(role, FRAME_RST_STREAM, 0, id, &CODE_CALM.to_be_bytes());
    return note_reset_or_fail(role, conn);
  }
  // Validate the head first: an illegal request must not allocate a slot.
  let Some((head, content_len)) = build_request(&field_li) else {
    conn.push_frame(role, FRAME_RST_STREAM, 0, id, &CODE_PROTOCOL.to_be_bytes());
    return note_reset_or_fail(role, conn);
  };
  if role.env.cfg.stream_body
    && let Some(want) = content_len
    && want > role.env.cfg.max_body_len as u64
  {
    conn.push_frame(role, FRAME_RST_STREAM, 0, id, &CODE_CANCEL.to_be_bytes());
    return note_reset_or_fail(role, conn);
  }
  let Some(permit) = role
    .env
    .router
    .admit(&role.shared.request, role.env.cfg.max_stream as usize)
  else {
    conn.push_frame(role, FRAME_RST_STREAM, 0, id, &CODE_REFUSED.to_be_bytes());
    return true;
  };
  let slot = Rc::new(new_slot(id, conn.peer_win, permit));
  slot.extra.content_len.set(content_len);
  conn.stream_map.insert(id, Rc::clone(&slot));
  role.shared.drain_gate.bump();
  if role.env.cfg.stream_body {
    if end_stream {
      if let Some(want) = content_len
        && want != 0
      {
        return reset_stream(role, conn, &slot, CODE_PROTOCOL);
      }
      end_recv(conn, &slot);
      spawn_stream_task(role, &slot, head, ReqBody::empty());
      return true;
    }
    let queue = H2BodyQueue::new(Rc::clone(role.shared), id);
    *slot.extra.req_queue.borrow_mut() = Some(Rc::clone(&queue));
    conn.extra.deadline.insert(
      id,
      now_ns().saturating_add(dur_to_ns(role.env.cfg.body_timeout)),
    );
    spawn_stream_task(role, &slot, head, ReqBody::from_h2(queue, content_len));
    return true;
  }
  *slot.extra.head.borrow_mut() = Some(head);
  if !end_stream {
    conn.extra.deadline.insert(
      id,
      now_ns().saturating_add(dur_to_ns(role.env.cfg.body_timeout)),
    );
  }
  if end_stream {
    end_recv(conn, &slot);
    finish_request(role, conn, &slot);
  }
  true
}

/// Spawns the request task once the whole request arrived.
pub(super) fn finish_request<S: 'static, C: Service<S> + 'static>(
  role: &mut ServerRole<'_, S, C>,
  conn: &mut State,
  slot: &Rc<StreamSlot>,
) {
  let Some(head) = slot.extra.head.borrow_mut().take() else {
    return;
  };
  let body = mem::take(&mut *slot.extra.body.borrow_mut()).freeze();
  if let Some(want) = slot.extra.content_len.get()
    && want != body.len() as u64
  {
    reset_stream(role, conn, slot, CODE_PROTOCOL);
    return;
  }
  #[cfg(feature = "compress")]
  let body = match decompress_request_body(
    &head,
    body,
    role.env.cfg.compress,
    role.env.cfg.max_body_len,
  ) {
    Ok(body) => body,
    Err(err) => {
      // A body coding failure rejects this stream only: the connection stays
      // open for its other streams.
      let is_head = head.method().is_head();
      let shared = Rc::clone(role.shared);
      let slot = Rc::clone(slot);
      spawn_local(async move {
        write_response(
          &shared,
          &slot,
          Response::new(err.status()),
          is_head,
          RespCompress::default(),
        )
        .await;
      })
      .detach();
      return;
    }
  };
  let is_head = head.method().is_head();
  #[cfg(feature = "compress")]
  let compress = RespCompress::for_head(&head, role.env.cfg.compress);
  #[cfg(not(feature = "compress"))]
  let compress = RespCompress::default();
  let ctx = Ctx::new(
    PeerAddr::new(role.env.peer),
    head,
    body,
    Rc::clone(&role.env.router.state),
  );
  dispatch_ctx(role, slot, ctx, is_head, compress);
}

/// Spawns one HTTP/2 handler task with a streaming [`ReqBody`].
fn spawn_stream_task<S: 'static, C: Service<S> + 'static>(
  role: &ServerRole<'_, S, C>,
  slot: &Rc<StreamSlot>,
  head: RequestHead,
  req_body: ReqBody,
) {
  let is_head = head.method().is_head();
  #[cfg(feature = "compress")]
  let compress = RespCompress::for_head(&head, role.env.cfg.compress);
  #[cfg(not(feature = "compress"))]
  let compress = RespCompress::default();
  let ctx = Ctx::with_stream_body(
    PeerAddr::new(role.env.peer),
    head,
    req_body,
    Rc::clone(&role.env.router.state),
  );
  dispatch_ctx(role, slot, ctx, is_head, compress);
}

/// Drives the router and response writer for an admitted HTTP/2 stream.
fn dispatch_ctx<S: 'static, C: Service<S> + 'static>(
  role: &ServerRole<'_, S, C>,
  slot: &Rc<StreamSlot>,
  ctx: Ctx<S>,
  is_head: bool,
  compress: RespCompress,
) {
  let shared = Rc::clone(role.shared);
  let slot = Rc::clone(slot);
  let router = Rc::clone(&role.env.router);
  let alt_svc = role.env.alt_svc;
  spawn_local(async move {
    let cancelled = slot
      .gate
      .wait_for(|| slot.extra.aborted.get().then_some(()));
    let Either::Right(resp) = select(cancelled, router.call(ctx, alt_svc)).await else {
      return;
    };
    write_response(&shared, &slot, resp, is_head, compress).await;
  })
  .detach();
}

/// Removes `slot` once it is aborted and wakes its writer.
pub(super) fn abort_slot<S: 'static, C: Service<S> + 'static>(
  role: &ServerRole<'_, S, C>,
  conn: &mut State,
  slot: &Rc<StreamSlot>,
) {
  if conn.remove_slot(slot) {
    end_recv(conn, slot);
  }
  slot.extra.abort();
  slot.gate.bump();
  role.shared.send_gate.bump();
  role.shared.drain_gate.bump();
}

/// Fails one stream, queuing `RST_STREAM` with `code`.
///
/// Returns `false` if the reset budget for the current one-second window was
/// exceeded and the connection closed with `GOAWAY(ENHANCE_YOUR_CALM)`.
pub(super) fn reset_stream<S: 'static, C: Service<S> + 'static>(
  role: &mut ServerRole<'_, S, C>,
  conn: &mut State,
  slot: &Rc<StreamSlot>,
  code: u32,
) -> bool {
  if slot.removed.get() {
    return true;
  }
  let in_flight = slot.flow.recv.get();
  abort_slot(role, conn, slot);
  // Frames the peer already sent before it sees the reset are dropped
  // against this allowance instead of earning a redundant `RST_STREAM`.
  if in_flight > 0 && conn.extra.reset_win.len() < RESET_WIN_CAP {
    conn.extra.reset_win.insert(slot.id, in_flight);
  }
  conn.push_frame(role, FRAME_RST_STREAM, 0, slot.id, &code.to_be_bytes());
  note_reset_or_fail(role, conn)
}

/// Records one stream reset in the active one-second window and closes the
/// connection with `GOAWAY(ENHANCE_YOUR_CALM)` when the rate exceeds the bound.
pub(super) fn note_reset_or_fail<S: 'static, C: Service<S> + 'static>(
  role: &mut ServerRole<'_, S, C>,
  conn: &mut State,
) -> bool {
  let limit = role.env.cfg.max_stream.max(100);
  let now = now_ns();
  if conn.extra.reset_cnt == 0 || now.saturating_sub(conn.extra.reset_win_ns) >= NS_PER_SEC {
    conn.extra.reset_win_ns = now;
    conn.extra.reset_cnt = 1;
    return true;
  }
  conn.extra.reset_cnt = conn.extra.reset_cnt.saturating_add(1);
  if conn.extra.reset_cnt > limit {
    return conn.fail_conn(role, CODE_CALM, TXT_RESET_FLOOD);
  }
  true
}
