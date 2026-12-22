//! HTTP/2 request stream handle.

use std::rc::Rc;

use hio_buf::LocalBuf;
use hio_h2::mux::send::{SendEnd, send_body};

use super::{
  CODE_CANCEL, CODE_PROTOCOL, FRAME_RST_STREAM, TXT_CLOSED, TXT_LOCAL_END, TXT_NO_HEAD,
  TXT_SEND_RESUME, frame_buf,
  head::H2Head,
  state::{ChunkPoll, FailExt, Shared, StreamSlot},
};
use crate::error::{ReqError, Result};

/// One request stream of a [`H2Conn`](super::H2Conn).
///
/// The handle borrows no I/O: reads pull from the slot the reader task fills and
/// writes enqueue frames for the writer task. Dropping a stream that did not
/// finish cancels it on the wire.
pub struct H2Stream {
  /// Connection state.
  pub(super) shared: Rc<Shared>,
  /// Stream slot shared with the connection map.
  pub(super) slot: Rc<StreamSlot>,
  /// Whether the stream was already torn down by [`Self::poison`].
  pub(super) poisoned: bool,
}

impl H2Stream {
  /// Stream identifier.
  #[inline]
  pub fn id(&self) -> u32 {
    self.slot.id
  }

  /// Whether the peer sent `END_STREAM`.
  pub fn is_remote_end(&self) -> bool {
    self.slot.extra.recv.borrow().end
  }

  /// Reads the response head.
  ///
  /// # Errors
  ///
  /// Returns [`ReqError::H2`] for a reset, a connection failure, or a stream
  /// that ended before any head arrived.
  pub async fn recv_head(&mut self) -> Result<H2Head> {
    self
      .slot
      .gate
      .wait_for(|| {
        let mut recv = self.slot.extra.recv.borrow_mut();
        if let Some(head) = recv.head.take() {
          return Some(Ok(head));
        }
        if let Some(fail) = recv.fail {
          return Some(Err(fail.err()));
        }
        if recv.end {
          return Some(Err(ReqError::H2 {
            code: CODE_PROTOCOL,
            detail: TXT_NO_HEAD,
          }));
        }
        None
      })
      .await
  }

  /// Returns the next body chunk, or `None` once `END_STREAM` arrived.
  ///
  /// The chunk is a zero-copy view of the read-ahead block, so no byte is
  /// copied. Every returned chunk immediately credits the stream window; a
  /// credit crosses its batching threshold only once a full half window
  /// accumulated. The connection window refills itself as frames arrive.
  ///
  /// # Errors
  ///
  /// Returns [`ReqError::H2`] for a reset or a connection failure.
  pub async fn next_chunk(&mut self) -> Result<Option<LocalBuf>> {
    let poll = self
      .slot
      .gate
      .wait_for(|| match self.take_chunk() {
        ChunkPoll::Chunk(chunk) => Some(Ok(Some(chunk))),
        ChunkPoll::End => Some(Ok(None)),
        ChunkPoll::Fail(fail) => Some(Err(fail.err())),
        ChunkPoll::Wait => None,
      })
      .await;
    match poll {
      Ok(Some(chunk)) => {
        let len = chunk.len();
        self.consume_credit(len);
        self.remove_if_done();
        Ok(Some(chunk))
      }
      Ok(None) => {
        self.remove_if_done();
        Ok(None)
      }
      Err(err) => Err(err),
    }
  }

  /// Pops one ready chunk without holding a borrow across an await.
  fn take_chunk(&self) -> ChunkPoll {
    let mut recv = self.slot.extra.recv.borrow_mut();
    if let Some(chunk) = recv.chunk_li.pop_front() {
      return ChunkPoll::Chunk(chunk);
    }
    if let Some(fail) = recv.fail {
      return ChunkPoll::Fail(fail);
    }
    if recv.end {
      ChunkPoll::End
    } else {
      ChunkPoll::Wait
    }
  }

  /// Sends `data` as `DATA` frames, splitting by the peer frame size and both
  /// flow-control windows.
  ///
  /// The send waits on the connection gate when either window is exhausted, and
  /// resumes as soon as a `WINDOW_UPDATE` or a settings change wakes it.
  ///
  /// The byte offset the local side already queued stays in the stream slot,
  /// together with the body it came from, so a future cancelled while it waited
  /// for flow-control credit can be polled again with the identical body and
  /// continues where it stopped instead of queueing the prefix twice. A caller
  /// that abandons the body instead must drop the stream: a shorter body, or one
  /// whose queued prefix differs byte for byte, is rejected rather than resumed
  /// into a spliced payload.
  ///
  /// # Errors
  ///
  /// Returns [`ReqError::H2`] when the stream or connection failed, when the
  /// local side already sent `END_STREAM`, or when `data` no longer matches the
  /// prefix a cancelled send already queued.
  pub async fn send_data(&mut self, data: LocalBuf, end_stream: bool) -> Result<()> {
    if self.slot.local_end.get() {
      return Err(ReqError::H2 {
        code: CODE_PROTOCOL,
        detail: TXT_LOCAL_END,
      });
    }
    let total = data.len();
    let off = self.slot.extra.send_off.get();
    if off > 0 {
      // A cancelled send already published this many bytes of an earlier body.
      // Resuming into a different payload would splice two bodies, so the newly
      // passed buffer must repeat the queued prefix exactly; the comparison is
      // cold (only a resumed send reaches it) and covers a shorter body too.
      let held = self.slot.extra.send_buf.borrow();
      let same = held
        .as_ref()
        .is_some_and(|old| off <= total && old.as_slice().get(..off) == data.as_slice().get(..off));
      if !same {
        return Err(ReqError::H2 {
          code: CODE_PROTOCOL,
          detail: TXT_SEND_RESUME,
        });
      }
    }
    match send_body(&*self.shared, &self.slot, &data, off, end_stream, 0).await {
      Ok(SendEnd::Done) => {}
      Ok(_) => {
        return Err(ReqError::H2 {
          code: CODE_CANCEL,
          detail: TXT_CLOSED,
        });
      }
      Err(fail) => return Err(fail.err()),
    }
    // The whole body is queued, so no resume can follow and the retained handle
    // must not keep the payload alive. A cancelled run may have left both set.
    self.slot.extra.send_off.set(0);
    self.slot.extra.send_buf.replace(None);
    if end_stream {
      self.slot.local_end.set(true);
      self.remove_if_done();
    }
    Ok(())
  }

  /// Credits the stream receive window for `len` consumed bytes.
  ///
  /// The connection window refills itself as frames arrive, so only the stream
  /// level stays tied to what the application actually consumed; a credit is
  /// acknowledged once a full half window accumulated.
  fn consume_credit(&self, len: usize) {
    if len == 0 {
      return;
    }
    let mut st = self.shared.state.borrow_mut();
    if st.closed {
      return;
    }
    self.shared.credit_stream(&mut st, &self.slot, len);
  }

  /// Removes the stream from the connection map once both directions ended.
  fn remove_if_done(&self) {
    let mut st = self.shared.state.borrow_mut();
    self.shared.maybe_remove(&mut st, &self.slot);
  }
}

impl H2Stream {
  /// Immediately resets this stream on the wire.
  ///
  /// A caller that cannot continue reading, such as a response decoder that
  /// rejected the body, uses this instead of waiting for `Drop`, so the peer
  /// stops sending and the stream disappears from the connection map.
  pub fn poison(&mut self) {
    if !self.poisoned {
      self.poisoned = true;
      self.shutdown();
    }
  }

  /// Removes the stream and sends `RST_STREAM` when the exchange did not end.
  fn shutdown(&mut self) {
    let mut st = self.shared.state.borrow_mut();
    let (remote_end, failed) = {
      let mut recv = self.slot.extra.recv.borrow_mut();
      let remote_end = recv.end;
      recv.chunk_li.clear();
      (remote_end, recv.fail.is_some())
    };
    st.remove_slot(&self.slot);
    // A request waiting for a concurrency slot can proceed now.
    self.shared.send_gate.bump();
    // The connection window was credited for every queued byte on arrival, so
    // releasing the blocks needs no credit repair; the stream-level credit of a
    // stream that is gone is no longer useful.
    self.slot.flow.credit.set(0);
    let local_end = self.slot.local_end.get();
    if !st.closed && !failed && !(remote_end && local_end) {
      st.out.push(frame_buf(
        FRAME_RST_STREAM,
        0,
        self.slot.id,
        &CODE_CANCEL.to_be_bytes(),
      ));
    }
    // Return connection credit the half-window threshold has not reached yet.
    self.shared.flush_conn_credit(&mut st);
    drop(st);
    self.shared.write_gate.bump();
    self.slot.gate.bump();
  }
}

impl Drop for H2Stream {
  fn drop(&mut self) {
    if !self.poisoned {
      self.shutdown();
    }
  }
}
