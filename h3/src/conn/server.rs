//! Server half of an HTTP/3 connection: stream acceptance, request heads,
//! GOAWAY and shutdown.

use core::net::SocketAddr;
use std::rc::Rc;

use hio_exec::{Either, select, spawn_local, timeout};
use hio_quic::{QuicConn, QuicSendStream, QuicStream, varint};

use super::{
  H3ConnCfg, H3Shared, RequestBody, ResponseWriter, body::BodyLimit, control::check_goaway_stream,
  decode_block, skip_payload, start_conn,
};
use crate::{
  code,
  error::{Error, Result},
  frame::{self, HEADERS},
  head::RequestHead,
  stream::FrameReader,
};

/// Server side of one HTTP/3 connection.
pub struct H3ServerConn {
  /// QUIC connection.
  conn: QuicConn,
  /// Shared protocol state.
  shared: Rc<H3Shared>,
  /// Control-stream send half, used for GOAWAY.
  ctrl_send: QuicSendStream,
  /// Whether a GOAWAY frame was already sent.
  sent_goaway: bool,
}

impl H3ServerConn {
  /// Starts the server half of an established QUIC connection.
  ///
  /// Opens the control, QPACK encoder and QPACK decoder streams, sends SETTINGS
  /// and starts the tasks that consume the peer's unidirectional streams and
  /// parse incoming request heads concurrently.
  ///
  /// # Errors
  ///
  /// Returns a stream creation, SETTINGS write or task startup failure.
  pub async fn accept(conn: QuicConn, cfg: H3ConnCfg) -> Result<Self> {
    let (shared, ctrl_send) = start_conn(&conn, cfg, true).await?;
    spawn_local(req_acceptor(conn.clone(), shared.clone(), cfg)).detach();
    Ok(Self {
      conn,
      shared,
      ctrl_send,
      sent_goaway: false,
    })
  }

  /// Peer address reported by QUIC.
  #[inline]
  pub fn peer_addr(&self) -> Option<SocketAddr> {
    self.conn.peer_addr()
  }

  /// Settings the peer sent, once available.
  pub fn peer_setting(&self) -> Option<super::H3Setting> {
    let state = self.shared.state.borrow();
    state.peer_ready.then_some(state.peer)
  }

  /// Accepts the next fully decoded request.
  ///
  /// Head parsing runs in one task per request stream, so a slow or malformed
  /// head never stalls the streams accepted after it. Returns `None` once the
  /// acceptor stopped and no decoded request remains.
  ///
  /// # Errors
  ///
  /// Returns a transport failure or a connection error the peer must observe.
  pub async fn accept_request(&mut self) -> Result<Option<H3Request>> {
    loop {
      if let Some(code) = self.shared.closed() {
        return Err(Error::h3(code, "connection closed"));
      }
      if let Some(req) = self.take_request() {
        return Ok(Some(req));
      }
      {
        let state = self.shared.state.borrow();
        if state.stopping && state.head_active == 0 {
          return Ok(None);
        }
      }
      self.shared.req_notify.notified().await;
    }
  }

  /// Takes one decoded request without waiting.
  #[inline]
  pub fn take_request(&mut self) -> Option<H3Request> {
    self.shared.state.borrow_mut().req_li.pop_front()
  }

  /// Sends `GOAWAY` with the first request stream this endpoint refuses.
  ///
  /// RFC 9114 section 5.2: the identifier is the first stream that was not
  /// accepted. With no accepted stream the value is zero; otherwise it is one
  /// past the highest accepted client bidirectional stream identifier.
  ///
  /// # Errors
  ///
  /// Returns [`code::H3_ID_ERROR`] if the next stream identifier is out of
  /// range, or the control-stream write failure.
  pub async fn goaway(&mut self) -> Result<()> {
    let limit = match self.shared.state.borrow().accepted_max {
      Some(max) => max + 4,
      None => 0,
    };
    self.goaway_with(limit).await
  }

  /// Sends `GOAWAY` with an explicit first refused stream identifier.
  ///
  /// A lower identifier tells the client that every stream at or above it was
  /// not processed and can be retried; accepted streams continue to completion.
  ///
  /// # Errors
  ///
  /// Returns [`code::H3_ID_ERROR`] unless `first_refused` is a client-initiated
  /// bidirectional stream identifier (a multiple of four up to [`varint::MAX`]).
  /// Invalid input leaves the send available for retry. Also forwards control
  /// stream write failures.
  pub async fn goaway_with(&mut self, first_refused: u64) -> Result<()> {
    check_goaway_stream(first_refused)?;
    if self.sent_goaway {
      return Ok(());
    }
    self.sent_goaway = true;
    self.shared.state.borrow_mut().goaway_limit = Some(first_refused);
    let mut payload = Vec::with_capacity(8);
    varint::put(&mut payload, first_refused);
    let mut out = Vec::with_capacity(payload.len() + 4);
    frame::put_frame(&mut out, frame::GOAWAY, &payload);
    self.ctrl_send.send(&out).await?;
    Ok(())
  }

  /// Highest request stream accepted for processing.
  #[inline]
  pub fn accepted_max(&self) -> Option<u64> {
    self.shared.state.borrow().accepted_max
  }

  /// Stops the acceptor and every in-flight head task.
  ///
  /// A head that did not finish is reset with `H3_REQUEST_REJECTED`, so the
  /// client learns it can retry every refused stream.
  #[inline]
  pub fn stop(&self) {
    self.shared.stop();
  }

  /// Stops the stream writers once every accepted request finished.
  ///
  /// The QUIC connection stays open so its send queue can still flush the last
  /// response bytes; the caller closes it only when it never served a request.
  #[inline]
  pub fn finish(&self) {
    self.shared.close_transport();
  }

  /// Closes the QUIC connection once every accepted request finished.
  #[inline]
  pub fn close(&self) {
    self.shared.close_transport();
    let _ = self.conn.close(code::H3_NO_ERROR, b"h3");
  }

  /// Closes the connection with the RFC 9114 code of `err`.
  pub fn fail(&self, err: Error) {
    self.shared.fail(&self.conn, &err);
  }
}

impl Drop for H3ServerConn {
  fn drop(&mut self) {
    // A caller that stops using the connection without an explicit shutdown
    // must still stop the detached tasks and their stream writers.
    self.shared.close_transport();
  }
}

/// One accepted request stream.
pub struct H3Request {
  /// Address the QUIC connection came from.
  pub peer: Option<SocketAddr>,
  /// Decoded request head.
  pub head: RequestHead,
  /// Streaming request body.
  pub body: RequestBody,
  /// Send half of the request stream.
  pub send: QuicSendStream,
  /// QUIC connection, for a connection-level failure.
  conn: QuicConn,
  /// Shared protocol state.
  shared: Rc<H3Shared>,
}

impl H3Request {
  /// Splits the request into its head, body reader and response writer.
  #[inline]
  pub fn into_part(self) -> (RequestHead, RequestBody, ResponseWriter) {
    let Self {
      head,
      body,
      send,
      conn,
      shared,
      ..
    } = self;
    (head, body, ResponseWriter::new(send, conn, shared))
  }
}

/// What the acceptor does with one stream it just received.
enum Take {
  /// Hand the stream to a head task.
  Spawn,
  /// Refuse the stream because GOAWAY already covered it.
  Reject,
  /// Stop accepting.
  Stop,
}

/// Accepts request streams and hands each head to its own parsing task.
async fn req_acceptor(conn: QuicConn, shared: Rc<H3Shared>, cfg: H3ConnCfg) {
  let max_head_active = (cfg.qpack_blocked_stream.saturating_mul(4)).clamp(64, 512) as usize;
  loop {
    // The stop broadcast is not sticky: a task that was about to park must see
    // the flag before it registers a waiter.
    if shared.state.borrow().stopping {
      break;
    }
    let accepted = select(conn.accept_bidi(), shared.accept_stop.notified()).await;
    let stream = match accepted {
      Either::Left(Ok(stream)) => stream,
      Either::Left(Err(_)) => {
        shared.close_transport();
        break;
      }
      Either::Right(()) => break,
    };
    let id = stream.id();
    let action = {
      let mut state = shared.state.borrow_mut();
      if state.stopping {
        Take::Stop
      } else if state.goaway_limit.is_some_and(|limit| id >= limit)
        || state.head_active.saturating_add(state.req_li.len()) >= max_head_active
      {
        Take::Reject
      } else {
        state.head_active += 1;
        Take::Spawn
      }
    };
    match action {
      Take::Spawn => {
        spawn_local(head_task(conn.clone(), shared.clone(), cfg, stream)).detach();
      }
      Take::Reject => reject_undecoded(&stream, code::H3_REQUEST_REJECTED),
      Take::Stop => {
        reject_undecoded(&stream, code::H3_REQUEST_REJECTED);
        break;
      }
    }
  }
  shared.stop();
  loop {
    if shared.state.borrow().head_active == 0 {
      break;
    }
    shared.head_done.notified().await;
  }
}

/// Parses one request head and queues the decoded request.
async fn head_task(conn: QuicConn, shared: Rc<H3Shared>, cfg: H3ConnCfg, stream: QuicStream) {
  let id = stream.id();
  if shared.state.borrow().stopping {
    reject_undecoded(&stream, code::H3_REQUEST_REJECTED);
    end_head(&shared);
    return;
  }
  let parsed = select(
    read_request(&stream, &shared, cfg),
    shared.accept_stop.notified(),
  )
  .await;
  match parsed {
    Either::Left(Ok((head, reader))) => {
      // A head that finished after the shutdown latch flipped, after the
      // connection failed, or above the GOAWAY limit must not be queued.
      let accept = {
        let state = shared.state.borrow();
        !state.stopping
          && state.closed.is_none()
          && !state.transport_closed
          && !state.goaway_limit.is_some_and(|limit| id >= limit)
      };
      if !accept {
        reject(&shared, &stream, code::H3_REQUEST_REJECTED);
      } else {
        let peer = conn.peer_addr();
        let content_length = head.content_length;
        let (send, _) = stream.split();
        let req = H3Request {
          peer,
          head,
          body: RequestBody::new(
            reader,
            id,
            content_length,
            BodyLimit {
              body: cfg.max_body_len,
              head: cfg.max_head_len,
              field_cnt: cfg.max_header_cnt,
            },
            shared.clone(),
          ),
          send,
          conn,
          shared: shared.clone(),
        };
        {
          let mut state = shared.state.borrow_mut();
          state.accepted_max = Some(state.accepted_max.map_or(id, |old| old.max(id)));
          state.req_li.push_back(req);
        }
        shared.req_notify.notify_one();
      }
    }
    Either::Left(Err(err)) => {
      if err.is_connection() {
        shared.fail(&conn, &err);
      } else {
        let reason = err.code().unwrap_or(code::H3_REQUEST_REJECTED);
        reject(&shared, &stream, reason);
      }
    }
    Either::Right(()) => reject(&shared, &stream, code::H3_REQUEST_REJECTED),
  }
  end_head(&shared);
}

/// Finishes one head task and wakes the acceptor and the server loop.
fn end_head(shared: &H3Shared) {
  {
    let mut state = shared.state.borrow_mut();
    state.head_active -= 1;
  }
  shared.head_done.notify_waiter_li();
  // A server loop parked on an empty queue also needs to observe that the last
  // in-flight head task ended.
  shared.req_notify.notify_waiter_li();
}

/// Reads the first HEADERS frame, skipping unknown and GREASE frames.
async fn read_request(
  stream: &QuicStream,
  shared: &H3Shared,
  cfg: H3ConnCfg,
) -> Result<(RequestHead, FrameReader)> {
  shared.wait_peer_ready(cfg.read_timeout).await?;
  let (_, recv) = stream.split();
  let mut reader = FrameReader::new(recv, cfg.read_timeout);
  // One budget covers frame headers, leading unknown frames, the payload and
  // the QPACK wait, so a peer cannot drip a head across the per-read timeout.
  let head = timeout(cfg.head_timeout, async {
    let head = loop {
      let Some(head) = reader.next_head().await? else {
        return Err(Error::h3(
          code::H3_REQUEST_INCOMPLETE,
          "request stream closed before HEADERS",
        ));
      };
      if head.ty == HEADERS {
        break head;
      }
      if frame::is_defined(head.ty) || frame::is_h2_reserved(head.ty) {
        return Err(Error::h3(
          code::H3_FRAME_UNEXPECTED,
          "request stream did not start with HEADERS",
        ));
      }
      skip_payload(&mut reader, head.len).await?;
    };
    if head.len > cfg.max_head_len as u64 {
      return Err(Error::h3(code::H3_EXCESSIVE_LOAD, "request head too large"));
    }
    let block = reader.read_buf(head.len as usize).await?;
    let field_li = decode_block(shared, &block, stream.id()).await?;
    RequestHead::from_field(field_li, cfg.max_header_cnt)
  })
  .await;
  match head {
    Ok(head) => Ok((head?, reader)),
    Err(_) => Err(Error::h3(code::H3_INTERNAL_ERROR, "head timeout")),
  }
}

/// Refuses a stream that never entered the QPACK decoder.
fn reject_undecoded(stream: &QuicStream, code: u64) {
  let _ = stream.stop_sending(code);
  let _ = stream.reset(code);
}

/// Refuses one request stream that may hold QPACK decoder state so the client
/// can retry it.
fn reject(shared: &H3Shared, stream: &QuicStream, code: u64) {
  shared.cancel_stream(stream.id());
  reject_undecoded(stream, code);
}
