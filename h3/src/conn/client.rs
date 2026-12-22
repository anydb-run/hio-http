//! Client half of an HTTP/3 connection: request streams and response reading.

use std::{rc::Rc, time::Duration};

use hio_exec::timeout;
use hio_http_base::grammar::bodyless_status;
use hio_quic::{QuicConn, QuicSendStream};

use super::{
  H3ConnCfg, H3Setting, H3Shared, MAX_INFO_CNT,
  body::{BodyLimit, BodyReader},
  decode_block, send_request, skip_payload, start_conn,
};
use crate::{
  code,
  error::{Error, Result},
  frame::{self, HEADERS},
  head::{HeaderField, RequestHead, response_parts_from_field},
  stream::FrameReader,
};

/// Client side of one HTTP/3 connection.
pub struct H3ClientConn {
  /// QUIC connection.
  conn: QuicConn,
  /// Shared protocol state.
  shared: Rc<H3Shared>,
  /// Control-stream send half, kept alive for future control frames.
  _ctrl_send: QuicSendStream,
  /// Connection tuning.
  cfg: H3ConnCfg,
}

impl H3ClientConn {
  /// Starts the client half of an established QUIC connection.
  ///
  /// # Errors
  ///
  /// Returns a stream creation, SETTINGS write or task startup failure.
  pub async fn connect(conn: QuicConn, cfg: H3ConnCfg) -> Result<Self> {
    let (shared, ctrl_send) = start_conn(&conn, cfg, false).await?;
    Ok(Self {
      conn,
      shared,
      _ctrl_send: ctrl_send,
      cfg,
    })
  }

  /// Sends one request and buffers its complete response.
  ///
  /// # Errors
  ///
  /// Returns a transport, QPACK, head validation or body limit failure.
  pub async fn request(&self, head: RequestHead, body: &[u8]) -> Result<H3Response> {
    let mut reader = self.open_request(head, body).await?;
    let (status, header_li) = reader.recv_head().await?;
    let data = reader.read_all(self.cfg.max_body_len).await?;
    let trailer_li = reader.body.take_trailer_li();
    Ok(H3Response {
      status,
      header_li,
      body: data,
      trailer_li,
    })
  }

  /// Sends one request and returns a streaming response reader.
  ///
  /// # Errors
  ///
  /// Returns a malformed request head, a transport, QPACK or write failure.
  pub async fn open_request(&self, head: RequestHead, body: &[u8]) -> Result<H3ResponseReader> {
    head.validate()?;
    if let Some(want) = head.content_length
      && want != body.len() as u64
    {
      return Err(Error::Head("content-length does not match body"));
    }
    if let Err(err) = self.shared.wait_peer_ready(self.cfg.read_timeout).await {
      if err.is_connection() {
        self.shared.fail(&self.conn, &err);
      }
      return Err(err);
    }
    if self.shared.state.borrow().goaway_id.is_some() {
      return Err(Error::h3(code::H3_REQUEST_REJECTED, "peer sent GOAWAY"));
    }
    let bodyless = head.method.as_slice() == b"HEAD";
    let stream = self.conn.open_bidi().await?;
    let stream_id = stream.id();
    let (send, recv) = stream.split();
    send_request(&self.shared, &send, head, body).await?;
    Ok(H3ResponseReader {
      body: BodyReader::new(
        FrameReader::new(recv, self.cfg.read_timeout),
        stream_id,
        None,
        BodyLimit {
          body: self.cfg.max_body_len,
          head: self.cfg.max_head_len,
          field_cnt: self.cfg.max_header_cnt,
        },
        bodyless,
        self.shared.clone(),
      ),
      shared: self.shared.clone(),
      conn: self.conn.clone(),
      max_head_len: self.cfg.max_head_len,
      max_header_cnt: self.cfg.max_header_cnt,
      head_timeout: self.cfg.head_timeout,
      status: None,
      header_li: Vec::new(),
    })
  }

  /// GOAWAY identifier the server sent, if any.
  pub fn goaway_id(&self) -> Option<u64> {
    self.shared.state.borrow().goaway_id
  }

  /// Peer settings, once the SETTINGS frame arrived.
  pub fn peer_setting(&self) -> Option<H3Setting> {
    let state = self.shared.state.borrow();
    state.peer_ready.then_some(state.peer)
  }

  /// Underlying QUIC connection.
  #[inline]
  pub const fn conn(&self) -> &QuicConn {
    &self.conn
  }
}

impl Drop for H3ClientConn {
  fn drop(&mut self) {
    // Stop the detached tasks and their stream writers even when the caller
    // never closed the QUIC connection explicitly.
    self.shared.close_transport();
  }
}

/// Streaming response reader used by the client.
pub struct H3ResponseReader {
  /// Shared body frame state machine, including the stream reader.
  body: BodyReader,
  /// Shared protocol state.
  shared: Rc<H3Shared>,
  /// QUIC connection, for a connection-level failure.
  conn: QuicConn,
  /// Head and trailer ceiling.
  max_head_len: usize,
  /// Head and trailer field-count ceiling.
  max_header_cnt: usize,
  /// Total budget of one response head, including a blocked QPACK section.
  head_timeout: Duration,
  /// Decoded status, once the final response head arrived.
  status: Option<u16>,
  /// Decoded response fields.
  header_li: Vec<HeaderField>,
}

impl H3ResponseReader {
  /// Reads the final response head, skipping every informational `1xx` head.
  ///
  /// # Errors
  ///
  /// Rejects a non-HEADERS first frame, a malformed field section and a field
  /// count above the local limit. A head that does not complete within
  /// [`H3ConnCfg::head_timeout`] fails the connection.
  pub async fn recv_head(&mut self) -> Result<(u16, Vec<HeaderField>)> {
    let res = self.read_head().await;
    res.map_err(|err| self.report(err))
  }

  /// Reads the final head under the total head budget.
  ///
  /// Every caller, including the lazy head read of [`Self::next_chunk`] and
  /// [`Self::read_all`], goes through this one budget.
  async fn read_head(&mut self) -> Result<(u16, Vec<HeaderField>)> {
    match timeout(self.head_timeout, self.recv_head_inner()).await {
      Ok(res) => res,
      Err(_) => Err(Error::h3(code::H3_INTERNAL_ERROR, "head timeout")),
    }
  }

  /// Reads the head and leaves a connection-level failure open to the caller.
  async fn recv_head_inner(&mut self) -> Result<(u16, Vec<HeaderField>)> {
    if let Some(status) = self.status {
      return Ok((status, self.header_li.clone()));
    }
    let mut info_cnt = 0usize;
    loop {
      let Some(head) = self.body.reader.next_head().await? else {
        return Err(Error::h3(
          code::H3_REQUEST_INCOMPLETE,
          "missing response head",
        ));
      };
      if head.ty != HEADERS {
        if !frame::is_defined(head.ty) && !frame::is_h2_reserved(head.ty) {
          skip_payload(&mut self.body.reader, head.len).await?;
          continue;
        }
        if head.ty == frame::PUSH_PROMISE {
          return Err(Error::h3(code::H3_ID_ERROR, super::PUSH_ID_REASON));
        }
        return Err(Error::h3(
          code::H3_FRAME_UNEXPECTED,
          "response stream did not start with HEADERS",
        ));
      }
      if head.len > self.max_head_len as u64 {
        return Err(Error::h3(
          code::H3_EXCESSIVE_LOAD,
          "response head too large",
        ));
      }
      let block = self.body.reader.read_buf(head.len as usize).await?;
      let field_li = decode_block(&self.shared, &block, self.body.stream_id).await?;
      let (status, header_li, content_length) =
        response_parts_from_field(field_li, self.max_header_cnt)?;
      if (100..200).contains(&status) {
        info_cnt += 1;
        if info_cnt > MAX_INFO_CNT {
          return Err(Error::h3(
            code::H3_MESSAGE_ERROR,
            "too many informational responses",
          ));
        }
        continue;
      }
      self.body.content_length = content_length;
      self.body.bodyless |= bodyless_status(status);
      self.status = Some(status);
      self.header_li = header_li.clone();
      return Ok((status, header_li));
    }
  }

  /// Next response body chunk, or `None` at the end of the stream.
  ///
  /// # Panics
  ///
  /// Panics when `max` is zero; a chunk request must ask for at least one byte.
  ///
  /// # Errors
  ///
  /// Rejects a response that ends early, a forbidden frame, a malformed trailer
  /// section and a body above the configured ceiling.
  pub async fn next_chunk(&mut self, max: usize) -> Result<Option<Vec<u8>>> {
    let res = self.next_chunk_inner(max).await;
    res.map_err(|err| self.report(err))
  }

  /// Reads the next chunk and leaves a connection-level failure to the caller.
  async fn next_chunk_inner(&mut self, max: usize) -> Result<Option<Vec<u8>>> {
    if self.status.is_none() {
      let _ = self.read_head().await?;
    }
    self.body.next_chunk(max).await
  }

  /// Reads the whole response body, rejecting more than `max` bytes.
  ///
  /// # Errors
  ///
  /// Returns the chunk error and `H3_EXCESSIVE_LOAD` above `max`.
  pub async fn read_all(&mut self, max: usize) -> Result<Vec<u8>> {
    let res = async {
      if self.status.is_none() {
        self.read_head().await?;
      }
      self.body.read_all(max).await
    };
    // Stop the peer from sending the rest of a body this call refused, and
    // apply the connection/stream scope of every failure.
    res.await.map_err(|err| self.report(err))
  }

  /// Asks the server to stop sending this response.
  ///
  /// # Errors
  ///
  /// Returns the stream state failure.
  pub fn cancel(&self, code: u64) -> Result<()> {
    self.body.reader.recv().stop_sending(code)?;
    Ok(())
  }

  /// Trailer fields received so far.
  #[inline]
  pub fn trailer_li(&self) -> &[HeaderField] {
    self.body.trailer_li()
  }

  /// Applies the scope of `err` and then returns it.
  ///
  /// A connection-level failure closes the whole connection; a stream-level one
  /// only stops the peer from sending the rest of this response.
  fn report(&self, err: Error) -> Error {
    if err.is_connection() {
      self.shared.fail(&self.conn, &err);
    } else if let Some(code) = err.code() {
      let _ = self.body.reader.recv().stop_sending(code);
    }
    err
  }
}

/// Complete response returned by [`H3ClientConn::request`].
#[derive(Debug, Clone)]
pub struct H3Response {
  /// Response status.
  pub status: u16,
  /// Response fields.
  pub header_li: Vec<HeaderField>,
  /// Response body.
  pub body: Vec<u8>,
  /// Trailer fields.
  pub trailer_li: Vec<HeaderField>,
}
