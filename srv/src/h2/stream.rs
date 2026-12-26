//! Response writing: buffered, streaming and deferred heads over one stream.

use std::{fs::File, rc::Rc};

use hio_buf::LocalBuf;
use hio_exec::{Either, select};
use hio_h2::{
  frame::{CODE_INTERNAL, CODE_NO_ERROR, FRAME_RST_STREAM},
  mux::send::{SendEnd, send_body},
};
#[cfg(feature = "compress")]
use hio_sync::mpsc::Receiver;

use super::{
  conn::{RESET_WIN_CAP, Shared, StreamSlot},
  head::encode_response,
};
#[cfg(feature = "compress")]
use crate::compress::{StreamCoder, compress_body, concat_li, stream_coder};
use crate::{
  body::{DeferredHead, StreamBody, StreamDoneGuard, StreamOutcome, buffer_until_release},
  error::SrvError,
  http::{HeaderLi, RespCompress, StatusCode, clamp_status},
  response::{Body, Response},
  write_file::{FilePumpErr, check_file_range, pump_file_chunks},
};

/// `DATA` frames one stream queues before yielding the write path.
///
/// A buffered body larger than the connection window would otherwise fill the
/// outbound queue in one poll and starve every stream that waits for the same
/// connection credit.
const DATA_FAIR_CNT: usize = 4;

/// Writes one response over one HTTP/2 stream.
pub(super) async fn write_response(
  shared: &Rc<Shared>,
  slot: &Rc<StreamSlot>,
  resp: Response,
  is_head: bool,
  comp: RespCompress,
) {
  #[cfg(feature = "compress")]
  let comp = resp.compress_override().unwrap_or(comp);
  let (status, mut header_li, body, no_compress, empty_len) = resp.into_head_body_len();
  let status = clamp_status(status);
  let comp = comp.with_no_compress(no_compress);
  match body {
    Body::Empty => {
      let head_len = if is_head { empty_len } else { None };
      buffered(
        shared,
        slot,
        status,
        header_li,
        BufBody::Empty(head_len),
        is_head,
      )
      .await;
    }
    Body::Buf(buf) => {
      #[cfg(feature = "compress")]
      let buf = if is_head || status.is_bodyless() {
        buf
      } else {
        compress_body(status, is_head, &mut header_li, buf, comp)
      };
      buffered(
        shared,
        slot,
        status,
        header_li,
        BufBody::Payload(buf),
        is_head,
      )
      .await;
    }
    Body::File { file, offset, len } => {
      write_file(
        shared,
        slot,
        FileSpec {
          status,
          header_li,
          file: &file,
          offset,
          len,
          is_head,
        },
      )
      .await;
    }
    Body::Stream(body) => {
      streaming(
        shared,
        slot,
        StreamSpec {
          status,
          header_li,
          is_head,
        },
        body,
        comp,
      )
      .await
    }
  }
  finish_stream(shared, slot);
}

/// Payload shape for a buffered HTTP/2 response.
enum BufBody {
  Empty(Option<u64>),
  Payload(LocalBuf),
}

/// Writes a response whose body is already complete.
async fn buffered(
  shared: &Rc<Shared>,
  slot: &Rc<StreamSlot>,
  status: StatusCode,
  header_li: HeaderLi,
  body: BufBody,
  is_head: bool,
) {
  let bodyless = is_head || status.is_bodyless();
  let (content_len, payload) = match body {
    BufBody::Empty(len) => (Some(len.unwrap_or(0)), None),
    BufBody::Payload(buf) => (Some(buf.len() as u64), Some(buf)),
  };
  let end = bodyless || payload.as_ref().is_none_or(LocalBuf::is_empty);
  if !queue_head(shared, slot, status, &header_li, content_len, end) {
    return;
  }
  if !end && let Some(payload) = payload {
    send_data(shared, slot, payload, true).await;
  }
}

/// Range and framing inputs for an HTTP/2 file response.
struct FileSpec<'a> {
  status: StatusCode,
  header_li: HeaderLi,
  file: &'a File,
  offset: u64,
  len: u64,
  is_head: bool,
}

/// Writes a file-backed body over one HTTP/2 stream in bounded chunks.
async fn write_file(shared: &Rc<Shared>, slot: &Rc<StreamSlot>, spec: FileSpec<'_>) {
  let FileSpec {
    status,
    header_li,
    file,
    offset,
    len,
    is_head,
  } = spec;
  if check_file_range(offset, len).is_err() {
    reset_aborted_stream(shared, slot);
    return;
  }
  let bodyless = is_head || status.is_bodyless();
  let end = bodyless || len == 0;
  if !queue_head(shared, slot, status, &header_li, Some(len), end) || end {
    return;
  }
  if let Err(FilePumpErr::Read(_)) = pump_file_chunks(
    file,
    offset,
    len,
    || slot.extra.aborted.get(),
    async |mut buf: Vec<u8>, n: usize, is_last: bool| {
      if n <= LocalBuf::INLINE_CAP {
        let payload = LocalBuf::copy_from_slice(&buf[..n]);
        if matches!(
          send_body(&**shared, slot, &payload, 0, is_last, DATA_FAIR_CNT).await,
          Ok(SendEnd::Done)
        ) {
          Ok(Some(buf))
        } else {
          Err(((), Some(buf)))
        }
      } else {
        buf.truncate(n);
        let payload = LocalBuf::from_vec(buf);
        if matches!(
          send_body(&**shared, slot, &payload, 0, is_last, DATA_FAIR_CNT).await,
          Ok(SendEnd::Done)
        ) {
          Ok(None)
        } else {
          Err(((), None))
        }
      }
    },
  )
  .await
  {
    reset_aborted_stream(shared, slot);
  }
}

/// Response facts of one streaming body.
struct StreamSpec {
  /// Response status.
  status: StatusCode,
  /// Response fields.
  header_li: HeaderLi,
  /// Whether the request method was `HEAD`.
  is_head: bool,
}

/// Writes a streaming response, honoring a deferred head barrier.
async fn streaming(
  shared: &Rc<Shared>,
  slot: &Rc<StreamSlot>,
  spec: StreamSpec,
  body: StreamBody,
  comp: RespCompress,
) {
  let StreamSpec {
    mut status,
    mut header_li,
    is_head,
  } = spec;
  let StreamBody {
    mut rx,
    head: deferred,
    deferred: is_deferred,
    close_guard: _close_guard,
    done_hook,
  } = body;
  let mut done_guard = StreamDoneGuard::new(done_hook, status);
  let mut pending: Vec<LocalBuf> = Vec::new();
  if is_deferred {
    // Chunks sent before the release are buffered by the shared helper, which
    // drains until the head is released or the last sender drops and also wakes
    // when the stream is aborted.
    let ok = buffer_until_release(&deferred, &mut rx, &mut pending, async || {
      let seen = slot.gate.ver();
      if slot.extra.aborted.get() {
        return;
      }
      slot.gate.wait(seen).await;
    })
    .await;
    if !ok {
      done_guard.finish(StreamOutcome::Aborted);
      return;
    }
    deferred.apply(&mut status, &mut header_li);
    status = clamp_status(status);
    done_guard.set_status(status);
    if deferred.is_tx_aborted() {
      reset_aborted_stream(shared, slot);
      done_guard.finish(StreamOutcome::Aborted);
      return;
    }
    // With every sender gone the complete body is buffered: send it as one
    // `DATA` frame with an exact `content-length` instead of a stream.
    #[cfg(feature = "compress")]
    if deferred.tx_cnt() == 0 {
      while let Ok(chunk) = rx.try_recv() {
        pending.push(chunk);
      }
      let bodyless = is_head || status.is_bodyless();
      let merged = concat_li(&pending);
      let payload = if bodyless {
        merged
      } else {
        compress_body(status, is_head, &mut header_li, merged, comp)
      };
      let len = payload.len() as u64;
      let ok = queue_head(shared, slot, status, &header_li, Some(len), bodyless)
        && (bodyless || send_data(shared, slot, payload, true).await);
      if ok {
        if !bodyless {
          done_guard.add_byte(len as usize);
        }
        done_guard.finish(StreamOutcome::Completed);
      } else {
        done_guard.finish(StreamOutcome::Aborted);
      }
      return;
    }
  }
  if deferred.is_tx_aborted() {
    reset_aborted_stream(shared, slot);
    done_guard.finish(StreamOutcome::Aborted);
    return;
  }
  let bodyless = is_head || status.is_bodyless();
  #[cfg(feature = "compress")]
  let mut coder = stream_coder(status, is_head, &mut header_li, comp);
  #[cfg(not(feature = "compress"))]
  let _ = comp;
  if !queue_head(shared, slot, status, &header_li, None, bodyless) {
    done_guard.finish(StreamOutcome::Aborted);
    return;
  }
  if bodyless {
    done_guard.finish(StreamOutcome::Completed);
    return;
  }
  #[cfg(feature = "compress")]
  if let Some(coder) = coder.as_mut() {
    if stream_compressed(
      shared,
      slot,
      &deferred,
      CompressStream {
        coder,
        pending: &mut pending,
        rx: &mut rx,
      },
      &mut done_guard,
    )
    .await
    {
      done_guard.finish(StreamOutcome::Completed);
    } else {
      if !slot.extra.aborted.get() {
        reset_aborted_stream(shared, slot);
      }
      done_guard.finish(StreamOutcome::Aborted);
    }
    return;
  }
  for data in pending.drain(..) {
    if deferred.is_tx_aborted() {
      reset_aborted_stream(shared, slot);
      done_guard.finish(StreamOutcome::Aborted);
      return;
    }
    if data.is_empty() {
      continue;
    }
    let len = data.len();
    if !send_data(shared, slot, data, false).await {
      done_guard.finish(StreamOutcome::Aborted);
      return;
    }
    done_guard.add_byte(len);
  }
  loop {
    if slot.extra.aborted.get() {
      done_guard.finish(StreamOutcome::Aborted);
      return;
    }
    if deferred.is_tx_aborted() {
      reset_aborted_stream(shared, slot);
      done_guard.finish(StreamOutcome::Aborted);
      return;
    }
    let seen = slot.gate.ver();
    match select(
      deferred.abort_notified(),
      select(slot.gate.wait(seen), rx.recv()),
    )
    .await
    {
      Either::Left(()) => {
        reset_aborted_stream(shared, slot);
        done_guard.finish(StreamOutcome::Aborted);
        return;
      }
      Either::Right(Either::Left(())) => {}
      Either::Right(Either::Right(Some(data))) => {
        if data.is_empty() {
          continue;
        }
        let len = data.len();
        if !send_data(shared, slot, data, false).await {
          done_guard.finish(StreamOutcome::Aborted);
          return;
        }
        done_guard.add_byte(len);
      }
      Either::Right(Either::Right(None)) => break,
    }
  }
  if deferred.is_tx_aborted() {
    reset_aborted_stream(shared, slot);
    done_guard.finish(StreamOutcome::Aborted);
    return;
  }
  let outcome = if !slot.extra.aborted.get() && send_data(shared, slot, LocalBuf::new(), true).await
  {
    StreamOutcome::Completed
  } else {
    StreamOutcome::Aborted
  };
  done_guard.finish(outcome);
}

/// Resets an HTTP/2 stream aborted by the streaming response producer.
fn reset_aborted_stream(shared: &Rc<Shared>, slot: &Rc<StreamSlot>) {
  let mut st = shared.state.borrow_mut();
  if !st.closed && !slot.extra.aborted.get() {
    st.out
      .push_frame(FRAME_RST_STREAM, 0, slot.id, &CODE_INTERNAL.to_be_bytes());
    slot.extra.abort();
    drop(st);
    shared.write_gate.bump();
  }
}

/// Borrowed state of a compressed HTTP/2 streaming response.
#[cfg(feature = "compress")]
struct CompressStream<'a> {
  coder: &'a mut StreamCoder,
  pending: &'a mut Vec<LocalBuf>,
  rx: &'a mut Receiver<LocalBuf>,
}

/// Drains the channel after every chunk, sync-flushes and writes the result.
#[cfg(feature = "compress")]
async fn stream_compressed(
  shared: &Rc<Shared>,
  slot: &Rc<StreamSlot>,
  deferred: &DeferredHead,
  state: CompressStream<'_>,
  done_guard: &mut StreamDoneGuard,
) -> bool {
  for data in state.pending.drain(..) {
    if deferred.is_tx_aborted() {
      return false;
    }
    if !data.is_empty() && state.coder.push(data.as_slice()).is_err() {
      return false;
    }
  }
  if !flush_coder(shared, slot, state.coder, done_guard).await {
    return false;
  }
  loop {
    if slot.extra.aborted.get() || deferred.is_tx_aborted() {
      return false;
    }
    let seen = slot.gate.ver();
    match select(
      deferred.abort_notified(),
      select(slot.gate.wait(seen), state.rx.recv()),
    )
    .await
    {
      Either::Left(()) => return false,
      Either::Right(Either::Left(())) => {}
      Either::Right(Either::Right(Some(data))) => {
        if !data.is_empty() && state.coder.push(data.as_slice()).is_err() {
          return false;
        }
        if state.coder.drain_ready(state.rx).is_err() {
          return false;
        }
        if !flush_coder(shared, slot, state.coder, done_guard).await {
          return false;
        }
      }
      Either::Right(Either::Right(None)) => break,
    }
  }
  if deferred.is_tx_aborted() {
    return false;
  }
  let Ok(tail) = state.coder.finish() else {
    return false;
  };
  if !tail.is_empty() {
    let len = tail.len();
    if !send_data(shared, slot, tail, false).await {
      return false;
    }
    done_guard.add_byte(len);
  }
  !slot.extra.aborted.get() && send_data(shared, slot, LocalBuf::new(), true).await
}

/// Sync-flushes the encoder and sends whatever became ready.
#[cfg(feature = "compress")]
async fn flush_coder(
  shared: &Rc<Shared>,
  slot: &Rc<StreamSlot>,
  coder: &mut StreamCoder,
  done_guard: &mut StreamDoneGuard,
) -> bool {
  let Ok(out) = coder.flush() else {
    return false;
  };
  let Some(out) = out else {
    return true;
  };
  let len = out.len();
  if !send_data(shared, slot, out, false).await {
    return false;
  }
  done_guard.add_byte(len);
  true
}

/// Queues one header block, splitting it across `CONTINUATION` frames.
fn queue_head(
  shared: &Rc<Shared>,
  slot: &Rc<StreamSlot>,
  status: StatusCode,
  header_li: &HeaderLi,
  content_len: Option<u64>,
  end_stream: bool,
) -> bool {
  let mut st = shared.state.borrow_mut();
  if st.closed || slot.extra.aborted.get() {
    return false;
  }
  let peer_max_head = st.peer_max_head;
  let Some(block) = encode_response(
    &mut st.encoder,
    status,
    header_li,
    content_len,
    peer_max_head,
  ) else {
    // The head exceeds the peer's advertised limit, so the block was never
    // encoded; reset the stream instead of sending fields it would reject.
    st.out
      .push_frame(FRAME_RST_STREAM, 0, slot.id, &CODE_INTERNAL.to_be_bytes());
    slot.extra.abort();
    drop(st);
    shared.write_gate.bump();
    return false;
  };
  let max = st.peer_max_frame;
  st.out.push_head(slot.id, &block, end_stream, max);
  drop(st);
  shared.write_gate.bump();
  true
}

/// Sends `data` as `DATA` frames, waiting for peer flow-control credit.
async fn send_data(
  shared: &Rc<Shared>,
  slot: &Rc<StreamSlot>,
  data: LocalBuf,
  end_stream: bool,
) -> bool {
  if data.is_empty() && !end_stream {
    return true;
  }
  matches!(
    send_body(&**shared, slot, &data, 0, end_stream, DATA_FAIR_CNT).await,
    Ok(SendEnd::Done)
  )
}

/// Marks the local side finished, terminates an open peer send half per
/// RFC 9113 section 8.1, and retires the stream from the map.
fn finish_stream(shared: &Rc<Shared>, slot: &Rc<StreamSlot>) {
  slot.local_end.set(true);
  let mut st = shared.state.borrow_mut();
  let reset_no_error =
    !st.closed && !slot.extra.aborted.get() && !slot.removed.get() && !slot.extra.remote_end.get();
  if reset_no_error {
    st.extra.deadline.remove(&slot.id);
    if let Some(queue) = slot.extra.req_queue.borrow_mut().take() {
      queue.fail(SrvError::UnexpectedEof);
    }
    let in_flight = slot.flow.recv.get();
    if in_flight > 0 && st.extra.reset_win.len() < RESET_WIN_CAP {
      st.extra.reset_win.insert(slot.id, in_flight);
    }
    st.out
      .push_frame(FRAME_RST_STREAM, 0, slot.id, &CODE_NO_ERROR.to_be_bytes());
  }
  st.remove_slot(slot);
  drop(st);
  if reset_no_error {
    shared.write_gate.bump();
  }
  shared.drain_gate.bump();
}
