//! Streaming message body and response writer of one HTTP/3 connection.

use core::{cell::Cell, mem};
use std::rc::Rc;

use hio_quic::{QuicConn, QuicSendStream};

use super::{H3Shared, RefGuard, decode_block, encode_field, skip_payload};
use crate::{
  code,
  error::{Error, Result},
  frame::{self, HEADERS},
  head::{HeaderField, ResponseHead, trailer_from_field},
  stream::FrameReader,
};

/// One chunk size a caller of `read_all` asks for.
const READ_ALL_CHUNK: usize = 16 * 1024;

/// Section and body ceilings shared by every body reader of a connection.
#[derive(Debug, Clone, Copy)]
pub(super) struct BodyLimit {
  /// Largest body the stream may carry.
  pub body: usize,
  /// Largest accepted trailer section.
  pub head: usize,
  /// Largest accepted trailer field count.
  pub field_cnt: usize,
}

/// Frame state machine shared by request and response bodies.
///
/// It owns the stream reader, so DATA framing, trailers, unknown-frame skipping
/// and the length limits are implemented exactly once for both directions.
pub(super) struct BodyReader {
  /// Frame reader on the stream.
  pub(super) reader: FrameReader,
  /// Stream identifier, for QPACK cancellation.
  pub(super) stream_id: u64,
  /// Shared protocol state.
  pub(super) shared: Rc<H3Shared>,
  /// Declared body length.
  pub(super) content_length: Option<u64>,
  /// Section and body ceilings.
  limit: BodyLimit,
  /// Bytes already handed to the caller.
  read_len: u64,
  /// Bytes left in the current DATA frame.
  frame_left: u64,
  /// Trailer fields, once received.
  trailer_li: Vec<HeaderField>,
  /// Whether a trailer section already ended the body frames.
  trailer_seen: bool,
  /// Whether the response status forbids a body.
  pub(super) bodyless: bool,
  /// Whether the body ended cleanly or was explicitly stopped.
  pub(super) done: Cell<bool>,
}

impl BodyReader {
  /// Builds a body reader over the stream after its head.
  pub(super) fn new(
    reader: FrameReader,
    stream_id: u64,
    content_length: Option<u64>,
    limit: BodyLimit,
    bodyless: bool,
    shared: Rc<H3Shared>,
  ) -> Self {
    Self {
      reader,
      stream_id,
      shared,
      content_length,
      limit,
      read_len: 0,
      frame_left: 0,
      trailer_li: Vec::new(),
      trailer_seen: false,
      bodyless,
      done: Cell::new(false),
    }
  }

  /// Next body chunk, or `None` at the end of the stream.
  ///
  /// # Errors
  ///
  /// Rejects a DATA payload truncated by the stream end, a forbidden frame, a
  /// field section that cannot be decoded, a trailer field that violates the
  /// trailer grammar, and a body above the configured ceiling.
  pub(super) async fn next_chunk(&mut self, max: usize) -> Result<Option<Vec<u8>>> {
    let mut out = Vec::new();
    Ok(self.read_chunk_into(max, &mut out).await?.then_some(out))
  }

  /// Appends the next DATA payload to `out`, returning whether any arrived.
  ///
  /// `false` means a clean end of stream. Appending into the caller's buffer
  /// lets `read_all` grow one vector instead of allocating a chunk per read.
  async fn read_chunk_into(&mut self, max: usize, out: &mut Vec<u8>) -> Result<bool> {
    if max == 0 {
      return Ok(false);
    }
    loop {
      if self.done.get() {
        return Ok(false);
      }
      if self.frame_left > 0 {
        let want = self.frame_left.min(max as u64) as usize;
        let data = self.reader.read_some(want).await?;
        if data.is_empty() {
          return Err(Error::h3(code::H3_FRAME_ERROR, "truncated DATA frame"));
        }
        let n = data.len() as u64;
        out.extend_from_slice(data);
        self.frame_left -= n;
        self.read_len += n;
        if let Some(want) = self.content_length
          && self.read_len > want
        {
          return Err(Error::h3(
            code::H3_MESSAGE_ERROR,
            "body exceeds content-length",
          ));
        }
        return Ok(true);
      }
      let Some(head) = self.reader.next_head().await? else {
        self.finish()?;
        return Ok(false);
      };
      match head.ty {
        frame::DATA => {
          if self.trailer_seen {
            return Err(Error::h3(code::H3_FRAME_UNEXPECTED, "DATA after trailers"));
          }
          if self.bodyless && head.len > 0 {
            return Err(Error::h3(
              code::H3_MESSAGE_ERROR,
              "bodyless response carried DATA",
            ));
          }
          if self.read_len.saturating_add(head.len) > self.limit.body as u64 {
            return Err(Error::h3(code::H3_EXCESSIVE_LOAD, "body too large"));
          }
          self.frame_left = head.len;
        }
        HEADERS => {
          if self.trailer_seen {
            return Err(Error::h3(
              code::H3_FRAME_UNEXPECTED,
              "second trailer section",
            ));
          }
          if head.len > self.limit.head as u64 {
            return Err(Error::h3(code::H3_EXCESSIVE_LOAD, "trailer too large"));
          }
          let block = self.reader.read_buf(head.len as usize).await?;
          let field_li = decode_block(&self.shared, &block, self.stream_id).await?;
          self.trailer_li = trailer_from_field(field_li, self.limit.field_cnt)?;
          self.trailer_seen = true;
        }
        ty if !frame::is_defined(ty) && !frame::is_h2_reserved(ty) => {
          skip_payload(&mut self.reader, head.len).await?;
        }
        frame::PUSH_PROMISE if !self.shared.is_server => {
          return Err(Error::h3(code::H3_ID_ERROR, super::PUSH_ID_REASON));
        }
        _ => {
          return Err(Error::h3(
            code::H3_FRAME_UNEXPECTED,
            "unexpected frame on a body stream",
          ));
        }
      }
    }
  }

  /// Validates the final length once the stream ended.
  pub(super) fn finish(&mut self) -> Result<()> {
    self.done.set(true);
    if !self.bodyless
      && let Some(want) = self.content_length
      && self.read_len != want
    {
      return Err(Error::h3(
        code::H3_MESSAGE_ERROR,
        "body shorter than content-length",
      ));
    }
    Ok(())
  }

  /// Reads the whole body, rejecting more than `max` bytes.
  pub(super) async fn read_all(&mut self, max: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    while self.read_chunk_into(READ_ALL_CHUNK, &mut out).await? {
      if out.len() > max {
        return Err(Error::h3(code::H3_EXCESSIVE_LOAD, "body too large"));
      }
    }
    Ok(out)
  }

  /// Trailer fields received so far.
  #[inline]
  pub(super) fn trailer_li(&self) -> &[HeaderField] {
    &self.trailer_li
  }

  /// Moves the trailer fields out for a buffered response.
  #[inline]
  pub(super) fn take_trailer_li(&mut self) -> Vec<HeaderField> {
    mem::take(&mut self.trailer_li)
  }
  /// Stops the peer from sending further body bytes and marks cleanup done
  /// so [`Drop`] does not emit a second `STOP_SENDING`.
  pub(super) fn stop_sending(&self, code: u64) -> Result<()> {
    self.done.set(true);
    self.reader.recv().stop_sending(code)?;
    Ok(())
  }
}

impl Drop for BodyReader {
  fn drop(&mut self) {
    // An abandoned body must also stop the peer: it may still be filling this
    // stream's flow-control window, and the credit stays reserved until the
    // stream is reset. Pending QPACK blocked-stream cancellation is handled by
    // `decode_block`'s drop guard.
    if !self.done.get() {
      let _ = self.reader.recv().stop_sending(code::H3_REQUEST_CANCELLED);
    }
  }
}

/// Streaming request body with trailers.
pub struct RequestBody {
  /// Shared body frame state machine.
  body: BodyReader,
}

impl RequestBody {
  /// Builds a body reader.
  pub(super) fn new(
    reader: FrameReader,
    stream_id: u64,
    content_length: Option<u64>,
    limit: BodyLimit,
    shared: Rc<H3Shared>,
  ) -> Self {
    Self {
      body: BodyReader::new(reader, stream_id, content_length, limit, false, shared),
    }
  }

  /// Next body chunk, or `None` at the end of the stream or when `max == 0`.
  ///
  /// # Errors
  ///
  /// Returns the shared body frame error.
  pub async fn next_chunk(&mut self, max: usize) -> Result<Option<Vec<u8>>> {
    self.body.next_chunk(max).await
  }

  /// Reads the whole body, rejecting more than `max` bytes.
  ///
  /// # Errors
  ///
  /// Returns the chunk error, and `H3_EXCESSIVE_LOAD` when the body exceeds
  /// `max`.
  pub async fn read_all(&mut self, max: usize) -> Result<Vec<u8>> {
    self.body.read_all(max).await
  }

  /// Trailer fields received so far.
  #[inline]
  pub fn trailer_li(&self) -> &[HeaderField] {
    self.body.trailer_li()
  }

  /// Asks the peer to stop sending this request body.
  ///
  /// # Errors
  ///
  /// Returns the stream state failure.
  pub fn stop_sending(&self, code: u64) -> Result<()> {
    self.body.stop_sending(code)
  }

  /// Declared body length.
  #[inline]
  pub const fn content_length(&self) -> Option<u64> {
    self.body.content_length
  }
}

/// Writes one response on a request stream.
pub struct ResponseWriter {
  /// Send half of the request stream.
  send: QuicSendStream,
  /// QUIC connection, for a connection-level failure.
  conn: QuicConn,
  /// Shared protocol state.
  shared: Rc<H3Shared>,
}

impl ResponseWriter {
  /// Builds a response writer from the stream send half.
  pub(super) fn new(send: QuicSendStream, conn: QuicConn, shared: Rc<H3Shared>) -> Self {
    Self { send, conn, shared }
  }

  /// Encodes and sends a response head.
  ///
  /// `end_stream` finishes the stream immediately after the head, which is what
  /// an empty or bodyless response needs.
  ///
  /// # Errors
  ///
  /// Returns the QPACK encode or stream write failure.
  pub async fn write_head(&self, head: ResponseHead, end_stream: bool) -> Result<()> {
    if let Err(err) = head.validate() {
      self.send.reset(code::H3_MESSAGE_ERROR)?;
      return Err(err);
    }
    let field_li = head.into_field_li();
    let stream_id = self.send.id();
    let (block, protected) = match encode_field(&self.shared, stream_id, &field_li) {
      Ok(encoded) => encoded,
      Err(err) => {
        self.send.reset(code::H3_MESSAGE_ERROR)?;
        return Err(err);
      }
    };
    let mut out = Vec::with_capacity(block.len() + 16);
    frame::put_frame(&mut out, HEADERS, &block);
    // Same invariant as `send_request`: a head that never reached the stream,
    // because the write failed or the future was cancelled, releases the
    // encoder references its field section reserved.
    let mut guard = RefGuard {
      shared: &self.shared,
      stream_id,
      armed: true,
      protected,
    };
    self.send.send(&out).await?;
    guard.armed = false;
    if end_stream {
      self.send.finish()?;
    }
    Ok(())
  }

  /// Sends one DATA frame.
  ///
  /// The frame head is built on the stack, so the payload reaches the stream
  /// without being copied into a frame vector first.
  ///
  /// # Errors
  ///
  /// Returns the stream write failure.
  pub async fn write_data(&self, data: &[u8]) -> Result<()> {
    if data.is_empty() {
      return Ok(());
    }
    let mut head = [0_u8; 16];
    let head_len = frame::put_data_head(&mut head, data.len() as u64);
    self.send.send(&head[..head_len]).await?;
    self.send.send(data).await?;
    Ok(())
  }

  /// Sends one DATA frame and optionally finishes the stream.
  ///
  /// # Errors
  ///
  /// Returns the stream write failure.
  pub async fn write_chunk(&self, data: &[u8], end: bool) -> Result<()> {
    self.write_data(data).await?;
    if end {
      self.send.finish()?;
    }
    Ok(())
  }

  /// Finishes the response stream.
  ///
  /// # Errors
  ///
  /// Returns the stream state failure.
  pub fn finish(&self) -> Result<()> {
    self.send.finish()?;
    Ok(())
  }

  /// Aborts the response with `code`.
  ///
  /// # Errors
  ///
  /// Returns the stream state failure.
  pub fn reset(&self, code: u64) -> Result<()> {
    self.send.reset(code)?;
    Ok(())
  }

  /// Closes the whole connection when `err` is a connection error.
  ///
  /// A stream-level failure is left to [`ResponseWriter::reset`]; a connection
  /// failure reaches every stream of the peer at once.
  pub fn fail(&self, err: Error) {
    if err.is_connection() {
      self.shared.fail(&self.conn, &err);
    } else if let Some(code) = err.code() {
      let _ = self.send.reset(code);
    }
  }

  /// Waits until the peer stops the response direction.
  ///
  /// # Errors
  ///
  /// Returns the transport failure when the connection closed first.
  pub async fn stopped(&self) -> Result<u64> {
    Ok(self.send.stopped().await?)
  }
}
