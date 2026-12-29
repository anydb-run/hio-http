//! HTTP/3 response writing with the same deferred-head and streaming semantics
//! as the HTTP/1.1 and HTTP/2 writers.
//!
//! The writer selects the peer's `STOP_SENDING` signal against the next body
//! chunk, so a cancelled response drops the channel receiver immediately: the
//! producer's [`crate::body::ChunkTx::send`] then fails with
//! [`crate::body::StreamClosed`] instead of waiting for a reader that will never
//! run again.

use hio_buf::LocalBuf;
use hio_exec::{Either, select};
use hio_h3::{HeaderField, ResponseHead, ResponseWriter, code as h3_code};
use hio_sync::mpsc::Receiver;
use itoa::Buffer;

#[cfg(feature = "compress")]
use crate::compress::{StreamCoder, compress_body, concat_li, stream_coder};
use crate::{
  body::{DeferredHead, StreamBody, StreamDoneGuard, StreamOutcome, buffer_until_release},
  http::{HeaderLi, RespCompress, StatusCode, clamp_status, keep_response_field},
  response::{Body, Response},
  write_file::{FilePumpErr, check_file_range, pump_file_chunks},
};

/// Writes one response, dropping the body receiver when the peer stops it.
pub(crate) async fn write_response(
  writer: ResponseWriter,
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
      let head_len = if is_head { empty_len.unwrap_or(0) } else { 0 };
      let head = build_head(status, &header_li, Some(head_len));
      if writer.write_head(head, true).await.is_err() {
        let _ = writer.reset(h3_code::H3_INTERNAL_ERROR);
      }
    }
    Body::Buf(buf) => {
      #[cfg(feature = "compress")]
      let buf = if is_head || status.is_bodyless() {
        buf
      } else {
        compress_body(status, is_head, &mut header_li, buf, comp)
      };
      let head = build_head(status, &header_li, Some(buf.len() as u64));
      if is_head || status.is_bodyless() {
        if writer.write_head(head, true).await.is_err() {
          let _ = writer.reset(h3_code::H3_INTERNAL_ERROR);
        }
      } else if writer.write_head(head, false).await.is_err()
        || writer.write_chunk(&buf, true).await.is_err()
      {
        let _ = writer.reset(h3_code::H3_INTERNAL_ERROR);
      }
    }
    Body::File { file, offset, len } => {
      if check_file_range(offset, len).is_err() {
        let _ = writer.reset(h3_code::H3_INTERNAL_ERROR);
        return;
      }
      let bodyless = is_head || status.is_bodyless();
      let end = bodyless || len == 0;
      let head = build_head(status, &header_li, Some(len));
      if writer.write_head(head, end).await.is_err() || end {
        return;
      }
      if let Err(FilePumpErr::Read(_)) = pump_file_chunks(
        &file,
        offset,
        len,
        || false,
        async |buf: Vec<u8>, n: usize, is_last: bool| {
          if writer.write_chunk(&buf[..n], is_last).await.is_ok() {
            Ok(Some(buf))
          } else {
            Err(((), Some(buf)))
          }
        },
      )
      .await
      {
        let _ = writer.reset(h3_code::H3_INTERNAL_ERROR);
      }
    }
    Body::Stream(body) => {
      // A deferred head must be released even for HEAD: the status and any
      // `Set-Cookie` the handler added are only known after the release.
      if body.deferred {
        write_deferred(writer, status, header_li, body, is_head, comp).await;
        return;
      }
      let StreamBody {
        mut rx,
        head,
        close_guard: _close_guard,
        done_hook,
        ..
      } = body;
      let mut done_guard = StreamDoneGuard::new(done_hook, status);
      write_h3_stream(
        &writer,
        H3HeadSpec {
          status,
          header_li: &mut header_li,
          is_head,
          comp,
        },
        &head,
        Vec::new(),
        &mut rx,
        &mut done_guard,
      )
      .await;
    }
  }
}

/// Writes a deferred stream after its head is released.
async fn write_deferred(
  writer: ResponseWriter,
  mut status: StatusCode,
  mut header_li: HeaderLi,
  body: StreamBody,
  is_head: bool,
  comp: RespCompress,
) {
  let StreamBody {
    mut rx,
    head: deferred,
    close_guard: _close_guard,
    done_hook,
    ..
  } = body;
  let mut done_guard = StreamDoneGuard::new(done_hook, status);
  let mut pending_li: Vec<LocalBuf> = Vec::new();
  let released = buffer_until_release(&deferred, &mut rx, &mut pending_li, || async {
    let _ = writer.stopped().await;
  })
  .await;
  if !released {
    done_guard.finish(StreamOutcome::Aborted);
    return;
  }
  deferred.apply(&mut status, &mut header_li);
  let status = clamp_status(status);
  done_guard.set_status(status);
  if deferred.is_tx_aborted() {
    let _ = writer.reset(h3_code::H3_INTERNAL_ERROR);
    done_guard.finish(StreamOutcome::Aborted);
    return;
  }
  // Every sender already dropped: send the whole body with an exact length.
  #[cfg(feature = "compress")]
  if deferred.tx_cnt() == 0 {
    while let Ok(chunk) = rx.try_recv() {
      pending_li.push(chunk);
    }
    let merged = concat_li(&pending_li);
    let payload = compress_body(status, is_head, &mut header_li, merged, comp);
    let head = build_head(status, &header_li, Some(payload.len() as u64));
    if is_head || status.is_bodyless() {
      let outcome = if writer.write_head(head, true).await.is_ok() {
        StreamOutcome::Completed
      } else {
        StreamOutcome::IoErr
      };
      done_guard.finish(outcome);
      return;
    }
    if writer.write_head(head, false).await.is_err()
      || writer.write_chunk(&payload, true).await.is_err()
    {
      done_guard.finish(StreamOutcome::IoErr);
      return;
    }
    done_guard.add_byte(payload.len());
    done_guard.finish(StreamOutcome::Completed);
    return;
  }
  write_h3_stream(
    &writer,
    H3HeadSpec {
      status,
      header_li: &mut header_li,
      is_head,
      comp,
    },
    &deferred,
    pending_li,
    &mut rx,
    &mut done_guard,
  )
  .await;
}

/// Head inputs shared by normal and deferred HTTP/3 stream writers.
struct H3HeadSpec<'a> {
  status: StatusCode,
  header_li: &'a mut HeaderLi,
  is_head: bool,
  comp: RespCompress,
}

/// Writes the HTTP/3 response head, buffered early chunks and remaining stream.
async fn write_h3_stream(
  writer: &ResponseWriter,
  spec: H3HeadSpec<'_>,
  deferred: &DeferredHead,
  pending_li: Vec<LocalBuf>,
  rx: &mut Receiver<LocalBuf>,
  done_guard: &mut StreamDoneGuard,
) {
  let H3HeadSpec {
    status,
    header_li,
    is_head,
    comp,
  } = spec;
  if deferred.is_tx_aborted() {
    let _ = writer.reset(h3_code::H3_INTERNAL_ERROR);
    done_guard.finish(StreamOutcome::Aborted);
    return;
  }
  let bodyless = is_head || status.is_bodyless();
  #[cfg(feature = "compress")]
  let mut coder = stream_coder(status, is_head, header_li, comp);
  #[cfg(not(feature = "compress"))]
  let _ = comp;
  let head = build_head(status, header_li, None);
  if bodyless {
    let outcome = if writer.write_head(head, true).await.is_ok() {
      StreamOutcome::Completed
    } else {
      StreamOutcome::IoErr
    };
    done_guard.finish(outcome);
    return;
  }
  if writer.write_head(head, false).await.is_err() {
    done_guard.finish(StreamOutcome::IoErr);
    return;
  }
  #[cfg(feature = "compress")]
  if let Some(coder) = coder.as_mut() {
    let outcome = stream_compressed(writer, deferred, coder, pending_li, rx, done_guard).await;
    done_guard.finish(outcome);
    return;
  }
  for data in pending_li {
    if deferred.is_tx_aborted() {
      let _ = writer.reset(h3_code::H3_INTERNAL_ERROR);
      done_guard.finish(StreamOutcome::Aborted);
      return;
    }
    if data.is_empty() {
      continue;
    }
    let len = data.len();
    if writer.write_data(&data).await.is_err() {
      done_guard.finish(StreamOutcome::IoErr);
      return;
    }
    done_guard.add_byte(len);
  }
  stream_chunk_li(writer, deferred, rx, done_guard).await;
}

/// Drains the channel after every chunk, sync-flushes and writes the result.
///
/// A peer cancellation is [`StreamOutcome::Aborted`]; an encoder or write
/// failure is [`StreamOutcome::IoErr`].
#[cfg(feature = "compress")]
async fn stream_compressed(
  writer: &ResponseWriter,
  deferred: &DeferredHead,
  coder: &mut StreamCoder,
  pending_li: Vec<LocalBuf>,
  rx: &mut Receiver<LocalBuf>,
  done_guard: &mut StreamDoneGuard,
) -> StreamOutcome {
  for data in pending_li {
    if deferred.is_tx_aborted() {
      let _ = writer.reset(h3_code::H3_INTERNAL_ERROR);
      return StreamOutcome::Aborted;
    }
    if !data.is_empty() && coder.push(data.as_slice()).is_err() {
      return StreamOutcome::IoErr;
    }
  }
  if !flush_coder(writer, coder, done_guard).await {
    return StreamOutcome::IoErr;
  }
  loop {
    if deferred.is_tx_aborted() {
      let _ = writer.reset(h3_code::H3_INTERNAL_ERROR);
      return StreamOutcome::Aborted;
    }
    match select(
      deferred.abort_notified(),
      select(writer.stopped(), rx.recv()),
    )
    .await
    {
      Either::Left(()) => {
        let _ = writer.reset(h3_code::H3_INTERNAL_ERROR);
        return StreamOutcome::Aborted;
      }
      Either::Right(Either::Left(_)) => return StreamOutcome::Aborted,
      Either::Right(Either::Right(None)) => break,
      Either::Right(Either::Right(Some(data))) => {
        if !data.is_empty() && coder.push(data.as_slice()).is_err() {
          return StreamOutcome::IoErr;
        }
        if coder.drain_ready(rx).is_err() {
          return StreamOutcome::IoErr;
        }
        if !flush_coder(writer, coder, done_guard).await {
          return StreamOutcome::IoErr;
        }
      }
    }
  }
  if deferred.is_tx_aborted() {
    let _ = writer.reset(h3_code::H3_INTERNAL_ERROR);
    return StreamOutcome::Aborted;
  }
  let Ok(tail) = coder.finish() else {
    return StreamOutcome::IoErr;
  };
  if !tail.is_empty() {
    let len = tail.len();
    if writer.write_data(&tail).await.is_err() {
      return StreamOutcome::IoErr;
    }
    done_guard.add_byte(len);
  }
  if writer.finish().is_ok() {
    StreamOutcome::Completed
  } else {
    StreamOutcome::IoErr
  }
}

/// Sync-flushes the encoder and sends whatever became ready.
///
/// Returns whether the flush succeeded; the caller maps a failure to
/// [`StreamOutcome::IoErr`].
#[cfg(feature = "compress")]
async fn flush_coder(
  writer: &ResponseWriter,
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
  if writer.write_data(&out).await.is_err() {
    return false;
  }
  done_guard.add_byte(len);
  true
}

/// Forwards every chunk until the stream ends or the peer stops it.
async fn stream_chunk_li(
  writer: &ResponseWriter,
  deferred: &DeferredHead,
  rx: &mut Receiver<LocalBuf>,
  done_guard: &mut StreamDoneGuard,
) {
  loop {
    if deferred.is_tx_aborted() {
      let _ = writer.reset(h3_code::H3_INTERNAL_ERROR);
      done_guard.finish(StreamOutcome::Aborted);
      return;
    }
    match select(
      deferred.abort_notified(),
      select(writer.stopped(), rx.recv()),
    )
    .await
    {
      Either::Left(()) => {
        let _ = writer.reset(h3_code::H3_INTERNAL_ERROR);
        done_guard.finish(StreamOutcome::Aborted);
        return;
      }
      Either::Right(Either::Left(_)) => {
        done_guard.finish(StreamOutcome::Aborted);
        return;
      }
      Either::Right(Either::Right(None)) => {
        if deferred.is_tx_aborted() {
          let _ = writer.reset(h3_code::H3_INTERNAL_ERROR);
          done_guard.finish(StreamOutcome::Aborted);
          return;
        }
        let outcome = if writer.finish().is_ok() {
          StreamOutcome::Completed
        } else {
          StreamOutcome::IoErr
        };
        done_guard.finish(outcome);
        return;
      }
      Either::Right(Either::Right(Some(data))) => {
        if data.is_empty() {
          continue;
        }
        let len = data.len();
        if writer.write_data(&data).await.is_err() {
          done_guard.finish(StreamOutcome::IoErr);
          return;
        }
        done_guard.add_byte(len);
      }
    }
  }
}

/// Encodes the status, filtered fields and framing length.
fn build_head(status: StatusCode, header_li: &HeaderLi, content_len: Option<u64>) -> ResponseHead {
  let mut field_li = Vec::with_capacity(header_li.len() + 1);
  for (name, val) in header_li {
    let val = val.as_ref();
    let Some(name) = keep_response_field(name.as_ref(), val) else {
      continue;
    };
    // A short field stays inline; a long one copies once into its shared block
    // instead of allocating a `Vec` that would only be copied into that block.
    field_li.push(HeaderField::new(
      LocalBuf::copy_from_slice(name.as_bytes()),
      LocalBuf::copy_from_slice(val.as_bytes()),
    ));
  }
  if !status.is_bodyless()
    && let Some(len) = content_len
  {
    let mut num = Buffer::new();
    field_li.push(HeaderField::new(
      LocalBuf::from_static(b"content-length"),
      LocalBuf::copy_from_slice(num.format(len).as_bytes()),
    ));
  }
  ResponseHead {
    status: status.as_u16(),
    field_li,
  }
}
