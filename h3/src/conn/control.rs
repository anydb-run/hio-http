//! Unidirectional stream consumers: control, QPACK encoder and decoder.

use core::time::Duration;
use std::rc::Rc;

use hio_exec::{Either, select, spawn_local};
use hio_quic::{
  Error as QuicError, QuicConn,
  varint::{self, Reader},
};
use ihash::{HashSet, HashSetExt};

use super::{CONTROL_PAYLOAD_MAX, H3Setting, H3Shared, QPACK_READ_CHUNK, skip_payload};
use crate::{
  code,
  error::{Error, Result},
  frame::{self, SETTINGS},
  qpack::{Encoder as QpackEncoder, MAX_TABLE_CAPACITY},
  stream::{FrameReader, STREAM_CONTROL, STREAM_PUSH, STREAM_QPACK_DECODER, STREAM_QPACK_ENCODER},
};

/// Maximum concurrent unidirectional stream type-read tasks per connection.
const MAX_UNI_ACTIVE: usize = 32;
/// Maximum concurrent unknown unidirectional streams drained concurrently.
const MAX_DRAIN_ACTIVE: usize = 16;

/// Drops `uni_active` when a `uni_task` exits on any return path.
struct UniGuard(Rc<H3Shared>);

impl Drop for UniGuard {
  fn drop(&mut self) {
    self.0.state.borrow_mut().uni_active -= 1;
  }
}

/// Drops `drain_active` when a `drain_stream` task exits on any return path.
struct DrainGuard(Rc<H3Shared>);

impl Drop for DrainGuard {
  fn drop(&mut self) {
    self.0.state.borrow_mut().drain_active -= 1;
  }
}

/// Kind of one peer unidirectional stream.
enum UniKind {
  /// Control stream.
  Control,
  /// QPACK encoder stream.
  Encoder,
  /// QPACK decoder stream.
  Decoder,
  /// Unknown or reserved stream, read and discarded.
  Other,
}

/// Accepts every peer unidirectional stream and hands its type to a task.
///
/// The type read runs in its own task, so a peer that opens a stream and stalls
/// before its type cannot block the control or QPACK streams accepted after it.
pub(super) async fn uni_acceptor(
  conn: QuicConn,
  shared: Rc<H3Shared>,
  read_timeout: Option<Duration>,
) {
  loop {
    if shared.state.borrow().stopping {
      break;
    }
    let recv = match select(conn.accept_uni(), shared.accept_stop.notified()).await {
      Either::Left(Ok(recv)) => recv,
      Either::Left(Err(_)) => {
        shared.close_transport();
        break;
      }
      Either::Right(()) => break,
    };
    let allowed = {
      let mut state = shared.state.borrow_mut();
      if !state.stopping && state.uni_active < MAX_UNI_ACTIVE {
        state.uni_active += 1;
        true
      } else {
        false
      }
    };
    if !allowed {
      let _ = recv.stop_sending(code::H3_NO_ERROR);
      continue;
    }
    spawn_local(uni_task(
      conn.clone(),
      shared.clone(),
      FrameReader::new(recv, read_timeout),
    ))
    .detach();
  }
}

/// Reads one unidirectional stream type and dispatches the stream.
async fn uni_task(conn: QuicConn, shared: Rc<H3Shared>, mut reader: FrameReader) {
  let _guard = UniGuard(Rc::clone(&shared));
  // The stop broadcast wakes only waiters already parked; a task spawned just
  // before `stop()` must observe the flag before it registers.
  if shared.state.borrow().stopping {
    return;
  }
  let ty = match select(reader.read_var(), shared.accept_stop.notified()).await {
    Either::Left(Ok(Some(ty))) => ty,
    // An empty stream carries no type and is simply ignored.
    Either::Left(Ok(None)) => return,
    Either::Left(Err(err)) => {
      // A reset before the type is known only ends this stream; a lost
      // transport still stops every task.
      if err.is_connection() {
        shared.fail(&conn, &err);
      }
      return;
    }
    Either::Right(()) => return,
  };
  let kind = {
    let mut state = shared.state.borrow_mut();
    match ty {
      STREAM_CONTROL if state.have_ctrl => {
        Err((code::H3_STREAM_CREATION_ERROR, "duplicate control stream"))
      }
      STREAM_CONTROL => {
        state.have_ctrl = true;
        Ok(UniKind::Control)
      }
      STREAM_QPACK_ENCODER if state.have_enc => Err((
        code::H3_STREAM_CREATION_ERROR,
        "duplicate qpack encoder stream",
      )),
      STREAM_QPACK_ENCODER => {
        state.have_enc = true;
        Ok(UniKind::Encoder)
      }
      STREAM_QPACK_DECODER if state.have_dec => Err((
        code::H3_STREAM_CREATION_ERROR,
        "duplicate qpack decoder stream",
      )),
      STREAM_QPACK_DECODER => {
        state.have_dec = true;
        Ok(UniKind::Decoder)
      }
      STREAM_PUSH if shared.is_server => Err((
        code::H3_STREAM_CREATION_ERROR,
        "client opened a push stream",
      )),
      STREAM_PUSH => {
        // RFC 9114 4.6: this client never sends MAX_PUSH_ID, so every push
        // stream is a connection error of type H3_ID_ERROR.
        Err((code::H3_ID_ERROR, "server opened a push stream"))
      }
      _ => Ok(UniKind::Other),
    }
  };
  match kind {
    Ok(UniKind::Control) => {
      spawn_local(control_reader(conn, shared, reader)).detach();
    }
    Ok(UniKind::Encoder) => {
      spawn_local(qpack_stream_reader(conn, shared, reader, true)).detach();
    }
    Ok(UniKind::Decoder) => {
      spawn_local(qpack_stream_reader(conn, shared, reader, false)).detach();
    }
    Ok(UniKind::Other) => {
      let allowed = {
        let mut state = shared.state.borrow_mut();
        if !state.stopping && state.drain_active < MAX_DRAIN_ACTIVE {
          state.drain_active += 1;
          true
        } else {
          false
        }
      };
      if allowed {
        spawn_local(drain_stream(shared, reader)).detach();
      } else {
        let _ = reader.recv().stop_sending(code::H3_NO_ERROR);
      }
    }
    Err((code, reason)) => shared.fail(&conn, &Error::h3(code, reason)),
  }
}

/// Reports a critical unidirectional stream failure.
///
/// A peer reset is the RFC 9114 `H3_CLOSED_CRITICAL_STREAM` connection error; a
/// transport that is already gone only stops the local tasks.
fn critical_fail(shared: &H3Shared, conn: &QuicConn, err: Error, reason: &'static str) {
  match err {
    Error::Quic(QuicError::StreamReset(_)) => {
      shared.fail(conn, &Error::h3(code::H3_CLOSED_CRITICAL_STREAM, reason));
    }
    Error::Quic(QuicError::Closed) | Error::Closed => shared.close_transport(),
    other => shared.fail(conn, &other),
  }
}

/// Reads the peer control stream.
async fn control_reader(conn: QuicConn, shared: Rc<H3Shared>, mut reader: FrameReader) {
  let first = reader.next_head().await;
  let head = match first {
    Ok(Some(head)) => head,
    Ok(None) => {
      shared.fail(
        &conn,
        &Error::h3(code::H3_MISSING_SETTINGS, "control stream closed"),
      );
      return;
    }
    Err(err) => {
      critical_fail(&shared, &conn, err, "control stream reset");
      return;
    }
  };
  if head.ty != SETTINGS {
    shared.fail(
      &conn,
      &Error::h3(
        code::H3_MISSING_SETTINGS,
        "first control frame was not SETTINGS",
      ),
    );
    return;
  }
  if let Err(err) = read_setting(&shared, &mut reader, head.len).await {
    critical_fail(&shared, &conn, err, "control stream reset");
    return;
  }
  // SETTINGS marked the peer as an HTTP/3 endpoint. From here the control
  // stream carries frames only when the peer has something to say, so it may
  // stay silent indefinitely.
  reader.clear_read_timeout();
  loop {
    let head = match reader.next_head().await {
      Ok(Some(head)) => head,
      Ok(None) => {
        shared.fail(
          &conn,
          &Error::h3(code::H3_CLOSED_CRITICAL_STREAM, "control stream closed"),
        );
        return;
      }
      Err(err) => {
        critical_fail(&shared, &conn, err, "control stream reset");
        return;
      }
    };
    let outcome = match head.ty {
      SETTINGS => Err(Error::h3(
        code::H3_FRAME_UNEXPECTED,
        "second SETTINGS frame",
      )),
      frame::DATA | frame::HEADERS | frame::PUSH_PROMISE => Err(Error::h3(
        code::H3_FRAME_UNEXPECTED,
        "request frame on the control stream",
      )),
      frame::GOAWAY => read_control_var(&mut reader, head.len)
        .await
        .and_then(|id| apply_goaway(&shared, id)),
      frame::MAX_PUSH_ID => {
        if shared.is_server {
          read_control_var(&mut reader, head.len)
            .await
            .and_then(|id| apply_max_push(&shared, id))
        } else {
          Err(Error::h3(
            code::H3_FRAME_UNEXPECTED,
            "server sent MAX_PUSH_ID",
          ))
        }
      }
      // RFC 9114 7.2.3: this endpoint emits no PUSH_PROMISE and grants no push
      // id, so every push id in CANCEL_PUSH is a connection error.
      frame::CANCEL_PUSH => read_control_var(&mut reader, head.len).await.and_then(|_| {
        Err(Error::h3(
          code::H3_ID_ERROR,
          "CANCEL_PUSH for a disallowed push id",
        ))
      }),
      ty if frame::is_h2_reserved(ty) => Err(Error::h3(
        code::H3_FRAME_UNEXPECTED,
        "http/2 reserved frame type",
      )),
      _ => skip_payload(&mut reader, head.len).await,
    };
    if let Err(err) = outcome {
      critical_fail(&shared, &conn, err, "control stream reset");
      return;
    }
  }
}

/// A server GOAWAY must name a client-initiated bidirectional stream.
pub(super) fn check_goaway_stream(id: u64) -> Result<()> {
  if id > varint::MAX || !id.is_multiple_of(4) {
    return Err(Error::h3(code::H3_ID_ERROR, "GOAWAY stream identifier"));
  }
  Ok(())
}

/// Applies one GOAWAY identifier.
fn apply_goaway(shared: &H3Shared, id: u64) -> Result<()> {
  if !shared.is_server {
    check_goaway_stream(id)?;
  }
  let mut state = shared.state.borrow_mut();
  if state.goaway_id.is_some_and(|old| id > old) {
    return Err(Error::h3(code::H3_ID_ERROR, "GOAWAY identifier increased"));
  }
  state.goaway_id = Some(id);
  Ok(())
}

/// Applies one MAX_PUSH_ID value, which only ever grows.
///
/// RFC 9114 7.2.7: a smaller value than before is H3_ID_ERROR, while a repeat
/// of the current maximum is allowed.
fn apply_max_push(shared: &H3Shared, id: u64) -> Result<()> {
  let mut state = shared.state.borrow_mut();
  if state.push_max.is_some_and(|old| id < old) {
    return Err(Error::h3(code::H3_ID_ERROR, "MAX_PUSH_ID decreased"));
  }
  state.push_max = Some(id);
  Ok(())
}

/// Reads one control-frame payload that must hold exactly one varint.
async fn read_control_var(reader: &mut FrameReader, len: u64) -> Result<u64> {
  if len > 8 {
    return Err(Error::h3(
      code::H3_FRAME_ERROR,
      "control frame payload too large",
    ));
  }
  let payload = reader.read_vec(len as usize).await?;
  let mut input = Reader::new(&payload);
  let val = input
    .var()
    .map_err(|_| Error::h3(code::H3_FRAME_ERROR, "malformed control payload"))?;
  if !input.is_empty() {
    return Err(Error::h3(code::H3_FRAME_ERROR, "trailing control payload"));
  }
  Ok(val)
}

/// Reads and applies one SETTINGS payload.
async fn read_setting(shared: &H3Shared, reader: &mut FrameReader, len: u64) -> Result<()> {
  if len > CONTROL_PAYLOAD_MAX {
    return Err(Error::h3(code::H3_EXCESSIVE_LOAD, "SETTINGS too large"));
  }
  let payload = reader.read_vec(len as usize).await?;
  let mut input = Reader::new(&payload);
  let mut setting = H3Setting::default();
  let mut seen = HashSet::new();
  while !input.is_empty() {
    let id = input
      .var()
      .map_err(|_| Error::h3(code::H3_SETTINGS_ERROR, "malformed setting"))?;
    let val = input
      .var()
      .map_err(|_| Error::h3(code::H3_SETTINGS_ERROR, "malformed setting"))?;
    if !seen.insert(id) {
      return Err(Error::h3(code::H3_SETTINGS_ERROR, "duplicate setting"));
    }
    match id {
      // HTTP/2 settings keep their identifiers reserved in HTTP/3.
      0x2..=0x5 => {
        return Err(Error::h3(
          code::H3_SETTINGS_ERROR,
          "http/2 setting identifier",
        ));
      }
      frame::SETTINGS_QPACK_MAX_TABLE_CAPACITY => {
        setting.qpack_max_table_capacity = val.min(u64::from(MAX_TABLE_CAPACITY)) as u32;
      }
      frame::SETTINGS_QPACK_BLOCKED_STREAMS => setting.qpack_blocked_stream = val,
      frame::SETTINGS_MAX_FIELD_SECTION_SIZE => setting.max_field_section_size = val,
      frame::SETTINGS_ENABLE_CONNECT_PROTOCOL => {
        if val > 1 {
          return Err(Error::h3(
            code::H3_SETTINGS_ERROR,
            "invalid enable-connect-protocol",
          ));
        }
        setting.enable_connect_protocol = val == 1;
      }
      frame::SETTINGS_H3_DATAGRAM => {
        if val > 1 {
          return Err(Error::h3(code::H3_SETTINGS_ERROR, "invalid h3-datagram"));
        }
        setting.h3_datagram = val == 1;
      }
      // Unknown and GREASE identifiers are ignored, including their values had
      // already been consumed above.
      _ => {}
    }
  }
  {
    let mut state = shared.state.borrow_mut();
    state.enc = QpackEncoder::new(
      setting.qpack_max_table_capacity,
      setting.qpack_blocked_stream,
    );
    state.peer = setting;
    state.peer_ready = true;
  }
  shared.flush_enc();
  shared.table_notify.notify_waiter_li();
  Ok(())
}

/// Consumes one peer QPACK unidirectional stream.
///
/// The encoder stream feeds our decoder and answers with decoder-stream
/// instructions; the decoder stream feeds our encoder.
async fn qpack_stream_reader(
  conn: QuicConn,
  shared: Rc<H3Shared>,
  mut reader: FrameReader,
  is_enc: bool,
) {
  let (closed_reason, reset_reason, malformed_reason, error_code) = if is_enc {
    (
      "qpack encoder stream closed",
      "qpack encoder stream reset",
      "malformed qpack encoder stream",
      code::QPACK_ENCODER_STREAM_ERROR,
    )
  } else {
    (
      "qpack decoder stream closed",
      "qpack decoder stream reset",
      "malformed qpack decoder stream",
      code::QPACK_DECODER_STREAM_ERROR,
    )
  };
  // A QPACK stream is silent until the peer inserts into its dynamic table, and
  // a peer that only uses static or literal fields never sends anything.
  reader.clear_read_timeout();
  loop {
    let data = match reader.read_some(QPACK_READ_CHUNK).await {
      Ok(data) if !data.is_empty() => data,
      Ok(_) => {
        // A zero-length wake-up means the stream ended; `read_some` only returns
        // empty at EOF.
        shared.fail(
          &conn,
          &Error::h3(code::H3_CLOSED_CRITICAL_STREAM, closed_reason),
        );
        return;
      }
      Err(err) => {
        critical_fail(&shared, &conn, err, reset_reason);
        return;
      }
    };
    let res = {
      let mut state = shared.state.borrow_mut();
      if is_enc {
        state.dec.feed_encoder(data)
      } else {
        state.enc.feed_decoder(data)
      }
    };
    if res.is_err() {
      shared.fail(&conn, &Error::h3(error_code, malformed_reason));
      return;
    }
    if is_enc {
      shared.flush_dec();
      if shared.closed().is_some() {
        return;
      }
      shared.table_notify.notify_waiter_li();
    }
  }
}

/// Reads and discards one unknown unidirectional stream until EOF or connection stop.
async fn drain_stream(shared: Rc<H3Shared>, mut reader: FrameReader) {
  let _guard = DrainGuard(Rc::clone(&shared));
  loop {
    if shared.state.borrow().stopping {
      break;
    }
    match select(
      reader.read_some(QPACK_READ_CHUNK),
      shared.accept_stop.notified(),
    )
    .await
    {
      Either::Left(Ok(data)) if !data.is_empty() => {}
      Either::Left(Ok(_)) | Either::Left(Err(_)) | Either::Right(()) => break,
    }
  }
  let _ = reader.recv().stop_sending(code::H3_NO_ERROR);
}
