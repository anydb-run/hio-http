//! HTTP/3 connection state shared by the server and client halves.
//!
//! One connection owns three unidirectional streams (control, QPACK encoder and
//! QPACK decoder) plus every bidirectional request stream. A small task per
//! unidirectional stream feeds the shared QPACK and settings state; request
//! tasks only touch that state through short `RefCell` borrows, so no borrow
//! crosses an await. The QPACK encoder instructions produced by a response head
//! travel on the encoder stream while the head travels on its request stream;
//! the Required Insert Count makes the decoder wait for whichever arrives last.

mod body;
mod client;
mod control;
mod server;

use core::{cell::RefCell, mem, time::Duration};
use std::{collections::VecDeque, rc::Rc};

use hio_buf::LocalBuf;
use hio_exec::{spawn_local, timeout};
use hio_quic::{QuicConn, QuicSendStream, varint};
use hio_sync::Notify;

pub use self::{
  body::{RequestBody, ResponseWriter},
  client::{H3ClientConn, H3Response, H3ResponseReader},
  server::{H3Request, H3ServerConn},
};
use crate::{
  code,
  error::{Error, Result},
  frame::{self, HEADERS, SETTINGS},
  head::{HeaderField, RequestHead},
  qpack::{Decoder as QpackDecoder, ENTRY_OVERHEAD, Encoder as QpackEncoder, MAX_TABLE_CAPACITY},
  stream::{FrameReader, STREAM_CONTROL, STREAM_QPACK_DECODER, STREAM_QPACK_ENCODER},
};

/// Largest SETTINGS or GOAWAY payload this stack buffers.
const CONTROL_PAYLOAD_MAX: u64 = 1024 * 1024;

/// Largest number of informational `1xx` heads one response may carry before
/// its final head; matches the HTTP/1.1 and HTTP/2 client policy.
const MAX_INFO_CNT: usize = 8;

/// Bytes read from a QPACK stream per wake-up.
const QPACK_READ_CHUNK: usize = 4096;

/// Hard byte ceiling on queued QPACK instructions waiting for a blocked
/// unidirectional stream writer.
const QPACK_OUT_BUF_MAX: usize = 64 * 1024;

/// Reason of the connection error raised by an unauthorized `PUSH_PROMISE`.
const PUSH_ID_REASON: &str = "PUSH_PROMISE without an advertised push id";

/// Total budget of one head when the caller does not set one.
pub const DEFAULT_HEAD_TIMEOUT: Duration = Duration::from_secs(10);

/// Connection tuning of the HTTP/3 layer.
#[derive(Debug, Clone, Copy)]
pub struct H3ConnCfg {
  /// Largest accepted decoded request head.
  pub max_head_len: usize,
  /// Largest accepted field count of one head or trailer section.
  pub max_header_cnt: usize,
  /// Largest accepted request body.
  pub max_body_len: usize,
  /// Per-receive timeout of the unidirectional-stream handshake and of one
  /// request or response read, or `None` to wait indefinitely. An established
  /// control or QPACK stream may stay silent indefinitely.
  pub read_timeout: Option<Duration>,
  /// Total budget of one head from the start of its read, the wait for its
  /// first byte included, to the complete decoded field list; the QPACK wait
  /// for a blocked head section is inside it.
  pub head_timeout: Duration,
  /// QPACK dynamic table capacity this endpoint advertises.
  pub qpack_max_table_capacity: u32,
  /// QPACK blocked streams this endpoint advertises.
  pub qpack_blocked_stream: u64,
}

impl Default for H3ConnCfg {
  #[inline]
  fn default() -> Self {
    Self {
      max_head_len: 64 * 1024,
      max_header_cnt: 128,
      max_body_len: 16 * 1024 * 1024,
      read_timeout: None,
      head_timeout: DEFAULT_HEAD_TIMEOUT,
      qpack_max_table_capacity: 4096,
      qpack_blocked_stream: 16,
    }
  }
}

/// Settings one peer sent in its SETTINGS frame.
#[derive(Debug, Clone, Copy)]
pub struct H3Setting {
  /// Largest field section the peer accepts.
  pub max_field_section_size: u64,
  /// QPACK dynamic table capacity the peer accepts.
  pub qpack_max_table_capacity: u32,
  /// QPACK blocked streams the peer accepts.
  pub qpack_blocked_stream: u64,
  /// Whether the peer accepts an extended CONNECT.
  pub enable_connect_protocol: bool,
  /// Whether the peer accepts HTTP/3 datagrams.
  pub h3_datagram: bool,
}

impl Default for H3Setting {
  #[inline]
  fn default() -> Self {
    Self {
      max_field_section_size: u64::MAX,
      qpack_max_table_capacity: 0,
      qpack_blocked_stream: 0,
      enable_connect_protocol: false,
      h3_datagram: false,
    }
  }
}

/// QPACK, settings and lifecycle state shared by every task of one connection.
pub(super) struct H3Shared {
  /// QUIC connection handle used when an asynchronous helper must close it.
  conn: QuicConn,
  /// Whether this endpoint is the server half of the connection.
  is_server: bool,
  /// Fields behind a short borrow.
  state: RefCell<Shared>,
  /// Wakes the encoder-stream writer.
  enc_notify: Notify,
  /// Wakes the decoder-stream writer.
  dec_notify: Notify,
  /// Wakes a field section waiting for inserts.
  table_notify: Notify,
  /// Wakes `accept_request` when a head finished decoding.
  req_notify: Notify,
  /// Stops the stream acceptor and every in-flight head task.
  accept_stop: Notify,
  /// Wakes the acceptor once every in-flight head task ended.
  head_done: Notify,
}

/// Fields behind the `RefCell`.
struct Shared {
  /// Peer-to-us QPACK decoder.
  dec: QpackDecoder,
  /// Us-to-peer QPACK encoder.
  enc: QpackEncoder,
  /// Encoder-stream bytes waiting for the writer.
  enc_out: Vec<u8>,
  /// Decoder-stream bytes waiting for the writer.
  dec_out: Vec<u8>,
  /// Settings the peer sent.
  peer: H3Setting,
  /// Whether the peer SETTINGS frame was processed.
  peer_ready: bool,
  /// Whether the peer control stream was seen.
  have_ctrl: bool,
  /// Whether the peer QPACK encoder stream was seen.
  have_enc: bool,
  /// Whether the peer QPACK decoder stream was seen.
  have_dec: bool,
  /// Highest stream or push identifier the peer accepted in GOAWAY.
  goaway_id: Option<u64>,
  /// Largest push identifier the peer allowed in MAX_PUSH_ID.
  push_max: Option<u64>,
  /// Lowest request stream identifier this endpoint refuses.
  goaway_limit: Option<u64>,
  /// Connection error code, once a task failed the connection.
  closed: Option<u64>,
  /// Highest request stream accepted for processing.
  accepted_max: Option<u64>,
  /// Decoded requests waiting for the server loop.
  req_li: VecDeque<H3Request>,
  /// Head tasks still parsing a request stream.
  head_active: usize,
  /// Unidirectional type-read tasks currently active.
  uni_active: usize,
  /// Unknown unidirectional streams currently draining.
  drain_active: usize,
  /// Whether the acceptor must stop taking new streams.
  stopping: bool,
  /// Whether the QUIC transport is gone, so the stream writers must exit.
  transport_closed: bool,
}

impl H3Shared {
  /// Builds the shared state with the local advertised QPACK limits.
  fn new(conn: QuicConn, cfg: &H3ConnCfg, is_server: bool) -> Self {
    Self {
      conn,
      is_server,
      state: RefCell::new(Shared {
        dec: QpackDecoder::new(
          cfg.qpack_max_table_capacity,
          cfg.qpack_blocked_stream,
          cfg.max_header_cnt,
          cfg.max_head_len,
        ),
        enc: QpackEncoder::new(0, 0),
        enc_out: Vec::new(),
        dec_out: Vec::new(),
        peer: H3Setting::default(),
        peer_ready: false,
        have_ctrl: false,
        have_enc: false,
        have_dec: false,
        goaway_id: None,
        push_max: None,
        goaway_limit: None,
        closed: None,
        accepted_max: None,
        req_li: VecDeque::new(),
        head_active: 0,
        uni_active: 0,
        drain_active: 0,
        stopping: false,
        transport_closed: false,
      }),
      enc_notify: Notify::new(),
      dec_notify: Notify::new(),
      table_notify: Notify::new(),
      req_notify: Notify::new(),
      accept_stop: Notify::new(),
      head_done: Notify::new(),
    }
  }

  /// Fails the connection once and wakes every waiter.
  fn fail(&self, conn: &QuicConn, err: &Error) {
    let Some(code) = err.code() else {
      // A transport closure carries no HTTP/3 code; every task still has to
      // stop and the stream writers must leave their empty-queue wait.
      self.close_transport();
      return;
    };
    {
      let mut state = self.state.borrow_mut();
      if state.closed.is_some() {
        return;
      }
      state.closed = Some(code);
      state.stopping = true;
    }
    let _ = conn.close(code, b"h3");
    self.table_notify.notify_waiter_li();
    self.enc_notify.notify_one();
    self.dec_notify.notify_one();
    self.req_notify.notify_waiter_li();
    self.accept_stop.notify_waiter_li();
    self.head_done.notify_waiter_li();
  }

  /// Current closed code.
  fn closed(&self) -> Option<u64> {
    self.state.borrow().closed
  }

  /// Whether the QUIC transport is gone.
  fn transport_closed(&self) -> bool {
    self.state.borrow().transport_closed
  }

  /// Stops every task because the QUIC transport disappeared.
  ///
  /// Unlike [`H3Shared::stop`], this also wakes the two stream writers, which
  /// otherwise park forever on an empty queue after the connection closed.
  fn close_transport(&self) {
    let stopped = {
      let mut state = self.state.borrow_mut();
      if state.transport_closed {
        false
      } else {
        state.transport_closed = true;
        state.stopping = true;
        true
      }
    };
    if stopped {
      self.table_notify.notify_waiter_li();
      self.enc_notify.notify_one();
      self.dec_notify.notify_one();
      self.req_notify.notify_waiter_li();
      self.accept_stop.notify_waiter_li();
      self.head_done.notify_waiter_li();
    }
  }

  /// Stops the acceptor and every in-flight head task.
  fn stop(&self) {
    let stopped = {
      let mut state = self.state.borrow_mut();
      if state.stopping {
        false
      } else {
        state.stopping = true;
        true
      }
    };
    if stopped {
      self.accept_stop.notify_waiter_li();
      // A server loop parked in `accept_request` must observe the stop even when
      // the connection closed without a protocol error.
      self.req_notify.notify_waiter_li();
    }
  }

  /// Abandons one request stream in the QPACK decoder.
  fn cancel_stream(&self, stream_id: u64) {
    self.state.borrow_mut().dec.cancel(stream_id);
    self.flush_dec();
  }

  /// Queues the decoder-stream instructions produced by the last QPACK call.
  fn flush_dec(&self) {
    self.flush_qpack(false);
  }

  /// Queues the encoder-stream instructions produced by the last QPACK call.
  fn flush_enc(&self) {
    self.flush_qpack(true);
  }

  /// Moves `pending` of one QPACK direction into its writer buffer and wakes
  /// the writer task when bytes were queued.
  ///
  /// Exceeding [`QPACK_OUT_BUF_MAX`] fails the connection with
  /// [`code::H3_EXCESSIVE_LOAD`] instead of letting a flow-control-stalled
  /// peer grow the outbound buffer without bound.
  fn flush_qpack(&self, is_enc: bool) {
    enum FlushOutcome {
      Idle,
      Queued,
      Overflow,
    }
    let outcome = {
      let mut state = self.state.borrow_mut();
      if is_enc {
        let pending = state.enc.take_pending();
        if pending.is_empty() || state.closed.is_some() || state.transport_closed {
          FlushOutcome::Idle
        } else if state.enc_out.len().saturating_add(pending.len()) > QPACK_OUT_BUF_MAX {
          state.enc_out.clear();
          state.dec_out.clear();
          FlushOutcome::Overflow
        } else {
          state.enc_out.extend_from_slice(&pending);
          FlushOutcome::Queued
        }
      } else {
        let pending = state.dec.take_pending();
        if pending.is_empty() || state.closed.is_some() || state.transport_closed {
          FlushOutcome::Idle
        } else if state.dec_out.len().saturating_add(pending.len()) > QPACK_OUT_BUF_MAX {
          state.enc_out.clear();
          state.dec_out.clear();
          FlushOutcome::Overflow
        } else {
          state.dec_out.extend_from_slice(&pending);
          FlushOutcome::Queued
        }
      }
    };
    match outcome {
      FlushOutcome::Idle => {}
      FlushOutcome::Queued => self.qpack_notify(is_enc).notify_one(),
      FlushOutcome::Overflow => self.fail(
        &self.conn,
        &Error::h3(code::H3_EXCESSIVE_LOAD, "qpack output buffer exceeded"),
      ),
    }
  }

  /// Notify woken when one QPACK direction has queued bytes.
  fn qpack_notify(&self, is_enc: bool) -> &Notify {
    if is_enc {
      &self.enc_notify
    } else {
      &self.dec_notify
    }
  }

  /// Takes the bytes queued for one QPACK writer direction.
  fn take_qpack_out(&self, is_enc: bool) -> Vec<u8> {
    let mut state = self.state.borrow_mut();
    if is_enc {
      mem::take(&mut state.enc_out)
    } else {
      mem::take(&mut state.dec_out)
    }
  }

  /// Waits until the peer SETTINGS frame was processed.
  ///
  /// With a configured read timeout the whole wait is bounded once, so a peer
  /// that never opens its control stream cannot park every head task forever.
  async fn wait_peer_ready(&self, read_timeout: Option<Duration>) -> Result<()> {
    let wait = async {
      loop {
        {
          let state = self.state.borrow();
          if state.peer_ready {
            return Ok(());
          }
          if state.transport_closed {
            return Err(Error::Closed);
          }
          if let Some(code) = state.closed {
            return Err(Error::h3(code, "connection closed"));
          }
        }
        self.table_notify.notified().await;
      }
    };
    match read_timeout {
      None => wait.await,
      Some(dur) => match timeout(dur, wait).await {
        Ok(res) => res,
        Err(_) => Err(Error::h3(code::H3_INTERNAL_ERROR, "settings timeout")),
      },
    }
  }

  /// Forgets the encoder references of a request stream that never finished.
  fn abandon_section(&self, stream_id: u64) {
    self.state.borrow_mut().enc.abandon_section(stream_id);
  }
}

/// Opens the local unidirectional streams and starts the connection tasks.
pub(super) async fn start_conn(
  conn: &QuicConn,
  cfg: H3ConnCfg,
  is_server: bool,
) -> Result<(Rc<H3Shared>, QuicSendStream)> {
  let shared = Rc::new(H3Shared::new(conn.clone(), &cfg, is_server));
  let ctrl_send = open_uni(conn, STREAM_CONTROL).await?;
  let mut setting = Vec::new();
  if cfg.qpack_max_table_capacity > 0 {
    frame::put_setting(
      &mut setting,
      frame::SETTINGS_QPACK_MAX_TABLE_CAPACITY,
      u64::from(cfg.qpack_max_table_capacity.min(MAX_TABLE_CAPACITY)),
    );
  }
  frame::put_setting(
    &mut setting,
    frame::SETTINGS_QPACK_BLOCKED_STREAMS,
    cfg.qpack_blocked_stream,
  );
  frame::put_setting(
    &mut setting,
    frame::SETTINGS_MAX_FIELD_SECTION_SIZE,
    cfg.max_head_len as u64,
  );
  let mut frame_buf = Vec::with_capacity(setting.len() + 8);
  frame::put_frame(&mut frame_buf, SETTINGS, &setting);
  ctrl_send.send(&frame_buf).await?;

  let enc_send = open_uni(conn, STREAM_QPACK_ENCODER).await?;
  let dec_send = open_uni(conn, STREAM_QPACK_DECODER).await?;
  spawn_local(qpack_writer(shared.clone(), enc_send, true)).detach();
  spawn_local(qpack_writer(shared.clone(), dec_send, false)).detach();
  spawn_local(control::uni_acceptor(
    conn.clone(),
    shared.clone(),
    cfg.read_timeout,
  ))
  .detach();
  Ok((shared, ctrl_send))
}

/// Opens one unidirectional stream and writes its type.
async fn open_uni(conn: &QuicConn, ty: u64) -> Result<QuicSendStream> {
  let send = conn.open_uni().await?;
  let mut buf = Vec::with_capacity(8);
  varint::put(&mut buf, ty);
  send.send(&buf).await?;
  Ok(send)
}

/// Drains one QPACK direction's instructions to the peer.
async fn qpack_writer(shared: Rc<H3Shared>, send: QuicSendStream, is_enc: bool) {
  loop {
    let data = shared.take_qpack_out(is_enc);
    if data.is_empty() {
      if shared.closed().is_some() || shared.transport_closed() {
        break;
      }
      shared.qpack_notify(is_enc).notified().await;
      continue;
    }
    if send.send(&data).await.is_err() {
      break;
    }
  }
}

/// Skips `len` payload bytes without buffering them.
pub(super) async fn skip_payload(reader: &mut FrameReader, len: u64) -> Result<()> {
  let mut left = len;
  while left > 0 {
    let want = left.min(QPACK_READ_CHUNK as u64) as usize;
    let data = reader.read_some(want).await?;
    if data.is_empty() {
      return Err(Error::h3(code::H3_FRAME_ERROR, "truncated frame payload"));
    }
    left -= data.len() as u64;
  }
  Ok(())
}

/// Cancels a stream in the QPACK decoder if `decode_block` is dropped while
/// blocked on an unseen dynamic table insertion.
struct CancelGuard<'a> {
  /// Shared protocol state.
  shared: &'a H3Shared,
  /// Request stream identifier.
  stream_id: u64,
  /// Whether `stream_id` currently owns an entry in `blocked_li`.
  blocked: bool,
}

impl Drop for CancelGuard<'_> {
  fn drop(&mut self) {
    if self.blocked {
      self.shared.cancel_stream(self.stream_id);
    }
  }
}

/// Decodes one field section, waiting for the peer encoder stream when needed.
pub(super) async fn decode_block(
  shared: &H3Shared,
  block: &LocalBuf,
  stream_id: u64,
) -> Result<Vec<HeaderField>> {
  let mut guard = CancelGuard {
    shared,
    stream_id,
    blocked: false,
  };
  loop {
    let res = {
      let mut state = shared.state.borrow_mut();
      state.dec.decode_buf(block, stream_id)
    };
    shared.flush_dec();
    match res {
      Ok(field_li) => {
        guard.blocked = false;
        return Ok(field_li);
      }
      Err(Error::Blocked(_)) => {
        if shared.transport_closed() {
          guard.blocked = false;
          return Err(Error::Closed);
        }
        if let Some(code) = shared.closed() {
          guard.blocked = false;
          return Err(Error::h3(code, "connection closed while blocked"));
        }
        guard.blocked = true;
        shared.table_notify.notified().await;
      }
      Err(err) => {
        guard.blocked = false;
        return Err(err);
      }
    }
  }
}

/// Encodes one field list and queues the encoder-stream instructions.
///
/// # Errors
///
/// Returns a stream error when the encoded section would exceed the peer's
/// `SETTINGS_MAX_FIELD_SECTION_SIZE`; the encoder is not touched in that case,
/// so no reference escapes for a section that never reaches the wire.
/// The boolean reports whether the encoded section registered a protected
/// reference.
pub(super) fn encode_field(
  shared: &H3Shared,
  stream_id: u64,
  field_li: &[HeaderField],
) -> Result<(LocalBuf, bool)> {
  let size = field_li
    .iter()
    .map(|field| (field.name.len() + field.value.len() + ENTRY_OVERHEAD) as u64)
    .sum::<u64>();
  let (block, protected) = {
    let mut state = shared.state.borrow_mut();
    if size > state.peer.max_field_section_size {
      return Err(Error::h3(
        code::H3_MESSAGE_ERROR,
        "field section exceeds peer limit",
      ));
    }
    state.enc.encode(
      stream_id,
      field_li
        .iter()
        .map(|field| (field.name.as_slice(), field.value.as_slice())),
    )
  };
  shared.flush_enc();
  Ok((block, protected))
}

/// Releases the QPACK references of a request that never finished sending.
struct RefGuard<'a> {
  /// Shared protocol state.
  shared: &'a H3Shared,
  /// Request stream identifier.
  stream_id: u64,
  /// Whether the request still has to release its references.
  armed: bool,
  /// Whether the encoded section actually registered a protected reference.
  protected: bool,
}

impl Drop for RefGuard<'_> {
  fn drop(&mut self) {
    if self.armed && self.protected {
      self.shared.abandon_section(self.stream_id);
    }
  }
}

/// Sends one complete request on a fresh bidirectional stream.
pub(super) async fn send_request(
  shared: &H3Shared,
  send: &QuicSendStream,
  head: RequestHead,
  body: &[u8],
) -> Result<()> {
  let mut field_li = Vec::with_capacity(head.field_li.len() + 4);
  field_li.push(HeaderField::new(
    LocalBuf::from_static(b":method"),
    head.method,
  ));
  if let Some(scheme) = head.scheme {
    field_li.push(HeaderField::new(LocalBuf::from_static(b":scheme"), scheme));
  }
  if let Some(authority) = head.authority {
    field_li.push(HeaderField::new(
      LocalBuf::from_static(b":authority"),
      authority,
    ));
  }
  if let Some(path) = head.path {
    field_li.push(HeaderField::new(LocalBuf::from_static(b":path"), path));
  }
  field_li.extend(head.field_li);
  let stream_id = send.id();
  let (block, protected) = match encode_field(shared, stream_id, &field_li) {
    Ok(encoded) => encoded,
    Err(err) => {
      send.reset(code::H3_MESSAGE_ERROR)?;
      return Err(err);
    }
  };
  let mut out = Vec::with_capacity(block.len() + 16);
  frame::put_frame(&mut out, HEADERS, &block);
  // A head that never reached the stream must release the references its field
  // section reserved. Once the head is queued the peer owns them until its
  // Section Acknowledgement or Stream Cancellation arrives.
  let mut guard = RefGuard {
    shared,
    stream_id,
    armed: true,
    protected,
  };
  send.send(&out).await?;
  guard.armed = false;
  if body.is_empty() {
    send.finish()?;
    return Ok(());
  }
  let mut data_head = [0_u8; 16];
  let head_len = frame::put_data_head(&mut data_head, body.len() as u64);
  send.send(&data_head[..head_len]).await?;
  send.send(body).await?;
  send.finish()?;
  Ok(())
}
