//! Response head encoding and body writing.

use core::future::pending;

use hio_buf::{IoPair, LocalBuf, LocalBufMut, Slice, WriteRentExt};
use hio_exec::{Either, select};
use hio_http_base::grammar::{has_bad_field_ctl, is_hop_field, is_token};
use hio_sync::mpsc::Receiver;
use hio_trait::{AsyncWriteRent, AsyncWriteRentVec, ErrorKind, IoError};
use itoa::Buffer;

#[cfg(feature = "compress")]
use crate::compress::{StreamCoder, compress_body, concat_li, stream_coder};
use crate::{
  body::{DeferredHead, StreamBody, StreamDoneGuard, StreamOutcome, buffer_until_release},
  error::{Result, SrvError},
  http::{HeaderLi, RespCompress, StatusCode, Version, clamp_status, drop_invalid_field},
  response::{Body, Response},
  write_file::{FilePumpErr, FileWriteIo, check_file_range, pump_file_chunks},
};

/// Framing decision of one response.
#[derive(Debug, Clone, Copy)]
struct Framing {
  /// Whether no body may be written.
  bodyless: bool,
  /// Whether the connection stays open.
  keep: bool,
  /// Whether the stream uses chunked transfer coding.
  chunked: bool,
}

/// Per-response facts the writer needs from the request.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RespMeta {
  /// Request version.
  pub(crate) version: Version,
  /// Whether the request method was `HEAD`.
  pub(crate) is_head: bool,
  /// Whether the request allows another message on this connection.
  pub(crate) req_keep_alive: bool,
  /// Whether the server configuration allows persistent connections.
  pub(crate) keep_alive: bool,
  /// Negotiated content coding of this request.
  pub(crate) compress: RespCompress,
}

/// Writes one response and reports whether the connection stays open.
pub(crate) async fn write_response<S: FileWriteIo>(
  io: &mut S,
  resp: Response,
  meta: RespMeta,
) -> Result<bool> {
  #[cfg(feature = "compress")]
  let comp = resp.compress_override().unwrap_or(meta.compress);
  #[cfg(not(feature = "compress"))]
  let comp = meta.compress;
  let (status, mut header_li, body, no_compress, empty_len) = resp.into_head_body_len();
  let status = clamp_status(status);
  let comp = comp.with_no_compress(no_compress);
  let stream = matches!(&body, Body::Stream(_));
  let force_close = stream && meta.version == Version::Http10;
  let keep = meta.req_keep_alive && meta.keep_alive && !force_close;

  match body {
    Body::Empty => {
      let bodyless = meta.is_head || status.is_bodyless();
      let head_len = if meta.is_head {
        empty_len.unwrap_or(0)
      } else {
        0
      };
      let head = encode_head(
        status,
        &header_li,
        Some(head_len),
        meta,
        Framing {
          bodyless,
          keep,
          chunked: false,
        },
      )?;
      let (res, _) = io.write_all(head).await;
      res.map_err(SrvError::Io)?;
      Ok(keep)
    }
    Body::Buf(buf) => {
      let bodyless = meta.is_head || status.is_bodyless();
      #[cfg(feature = "compress")]
      let buf = if bodyless {
        buf
      } else {
        compress_body(status, meta.is_head, &mut header_li, buf, comp)
      };
      let head = encode_head(
        status,
        &header_li,
        Some(buf.len() as u64),
        meta,
        Framing {
          bodyless,
          keep,
          chunked: false,
        },
      )?;
      if bodyless {
        let (res, _) = io.write_all(head).await;
        res.map_err(SrvError::Io)?;
        return Ok(keep);
      }
      // One scattered write carries the head and the buffered body together.
      let (res, ..) = io.write_vec_all(IoPair::new(head, buf)).await;
      res.map_err(SrvError::Io)?;
      Ok(keep)
    }
    Body::File { file, offset, len } => {
      check_file_range(offset, len)?;
      let bodyless = meta.is_head || status.is_bodyless();
      let head = encode_head(
        status,
        &header_li,
        Some(len),
        meta,
        Framing {
          bodyless,
          keep,
          chunked: false,
        },
      )?;
      let (res, _) = io.write_all(head).await;
      res.map_err(SrvError::Io)?;
      if bodyless || len == 0 {
        return Ok(keep);
      }
      if io.try_send_file(&file, offset, len).await? {
        return Ok(keep);
      }
      match pump_file_chunks(
        &file,
        offset,
        len,
        || false,
        async |buf: Vec<u8>, n: usize, _is_last: bool| {
          let slice = match Slice::new_keep(buf, 0, n) {
            Ok(slice) => slice,
            Err((_, buf)) => {
              return Err((
                SrvError::Io(IoError::new(ErrorKind::InvalidInput)),
                Some(buf),
              ));
            }
          };
          let (res, slice) = io.write_all(slice).await;
          let buf = slice.into_inner();
          match res {
            Ok(_) => Ok(Some(buf)),
            Err(err) => Err((SrvError::Io(err), Some(buf))),
          }
        },
      )
      .await
      {
        Ok(()) | Err(FilePumpErr::Stopped) => Ok(keep),
        Err(FilePumpErr::Read(err) | FilePumpErr::Write(err)) => Err(err),
      }
    }
    Body::Stream(body) => {
      if body.deferred {
        return write_deferred_stream(io, status, header_li, body, meta, comp).await;
      }
      let StreamBody {
        mut rx,
        head,
        close_guard: _close_guard,
        done_hook,
        ..
      } = body;
      let mut done_guard = StreamDoneGuard::new(done_hook, status);
      let mut pending_li = Vec::new();
      write_stream_body(
        io,
        H1StreamSpec {
          status,
          header_li: &mut header_li,
          meta,
          keep,
          comp,
        },
        H1StreamOut {
          head: &head,
          pending_li: &mut pending_li,
          rx: &mut rx,
          done_guard: &mut done_guard,
        },
      )
      .await
    }
  }
}

/// Writes a deferred stream: the head is encoded only after `ChunkTx::write_head`
/// or the last sender dropped, so late headers and status changes reach the
/// wire.
async fn write_deferred_stream<S: FileWriteIo>(
  io: &mut S,
  mut status: StatusCode,
  mut header_li: HeaderLi,
  body: StreamBody,
  meta: RespMeta,
  comp: RespCompress,
) -> Result<bool> {
  let StreamBody {
    mut rx,
    head: deferred,
    close_guard: _close_guard,
    done_hook,
    ..
  } = body;
  let mut done_guard = StreamDoneGuard::new(done_hook, status);
  // Chunks sent before the release are buffered by the shared helper. An HTTP/1
  // response has no stream to cancel, so its abort signal never resolves.
  let mut pending_li: Vec<LocalBuf> = Vec::new();
  let _ = buffer_until_release(&deferred, &mut rx, &mut pending_li, async || {
    pending::<()>().await;
  })
  .await;

  deferred.apply(&mut status, &mut header_li);
  let status = clamp_status(status);
  done_guard.set_status(status);
  if deferred.is_tx_aborted() {
    done_guard.finish(StreamOutcome::Aborted);
    return Err(SrvError::Io(IoError::new(ErrorKind::ConnectionAborted)));
  }
  let keep = meta.req_keep_alive && meta.keep_alive && meta.version == Version::Http11;

  // Every sender already dropped, so the complete body is buffered: upgrade it
  // to one body with an exact `Content-Length` instead of a chunked stream.
  #[cfg(feature = "compress")]
  if deferred.tx_cnt() == 0 {
    while let Ok(chunk) = rx.try_recv() {
      pending_li.push(chunk);
    }
    let bodyless = meta.is_head || status.is_bodyless();
    let merged = concat_li(&pending_li);
    let buf = if bodyless {
      merged
    } else {
      compress_body(status, meta.is_head, &mut header_li, merged, comp)
    };
    let head = encode_head(
      status,
      &header_li,
      Some(buf.len() as u64),
      meta,
      Framing {
        bodyless,
        keep,
        chunked: false,
      },
    )?;
    if bodyless {
      let (res, _) = io.write_all(head).await;
      done_guard.finish(if res.is_ok() {
        StreamOutcome::Completed
      } else {
        StreamOutcome::IoErr
      });
      return res.map(|_| keep).map_err(SrvError::Io);
    }
    let len = buf.len();
    let (res, ..) = io.write_vec_all(IoPair::new(head, buf)).await;
    return match res {
      Ok(_) => {
        done_guard.add_byte(len);
        done_guard.finish(StreamOutcome::Completed);
        Ok(keep)
      }
      Err(err) => {
        done_guard.finish(StreamOutcome::IoErr);
        Err(SrvError::Io(err))
      }
    };
  }
  write_stream_body(
    io,
    H1StreamSpec {
      status,
      header_li: &mut header_li,
      meta,
      keep,
      comp,
    },
    H1StreamOut {
      head: &deferred,
      pending_li: &mut pending_li,
      rx: &mut rx,
      done_guard: &mut done_guard,
    },
  )
  .await
}

/// Head inputs of one HTTP/1 stream write.
struct H1StreamSpec<'a> {
  /// Response status.
  status: StatusCode,
  /// Response fields, mutated by the compression decision.
  header_li: &'a mut HeaderLi,
  /// Request facts.
  meta: RespMeta,
  /// Whether the connection stays open.
  keep: bool,
  /// Negotiated coding and response opt-out.
  comp: RespCompress,
}

/// Body state of one HTTP/1 stream write.
struct H1StreamOut<'a> {
  /// Shared deferred/abort stream state.
  head: &'a DeferredHead,
  /// Chunks buffered before the head was released.
  pending_li: &'a mut Vec<LocalBuf>,
  /// Remaining chunk source.
  rx: &'a mut Receiver<LocalBuf>,
  /// Completion tracker.
  done_guard: &'a mut StreamDoneGuard,
}

/// Writes the HTTP/1 response head, buffered early chunks and remaining stream.
async fn write_stream_body<S: AsyncWriteRentVec>(
  io: &mut S,
  spec: H1StreamSpec<'_>,
  out: H1StreamOut<'_>,
) -> Result<bool> {
  let H1StreamSpec {
    status,
    header_li,
    meta,
    keep,
    comp,
  } = spec;
  let H1StreamOut {
    head: stream_head,
    pending_li,
    rx,
    done_guard,
  } = out;
  if stream_head.is_tx_aborted() {
    done_guard.finish(StreamOutcome::Aborted);
    return Err(SrvError::Io(IoError::new(ErrorKind::ConnectionAborted)));
  }
  let bodyless = meta.is_head || status.is_bodyless();
  #[cfg(feature = "compress")]
  let mut coder = stream_coder(status, meta.is_head, header_li, comp);
  #[cfg(not(feature = "compress"))]
  let _ = comp;
  let chunked = meta.version == Version::Http11 && !bodyless;
  let head = match encode_head(
    status,
    header_li,
    None,
    meta,
    Framing {
      bodyless,
      keep,
      chunked,
    },
  ) {
    Ok(head) => head,
    Err(err) => {
      done_guard.finish(StreamOutcome::IoErr);
      return Err(err);
    }
  };
  let (res, _) = io.write_all(head).await;
  if let Err(err) = res {
    done_guard.finish(StreamOutcome::IoErr);
    return Err(SrvError::Io(err));
  }
  if bodyless {
    done_guard.finish(StreamOutcome::Completed);
    return Ok(keep);
  }
  #[cfg(feature = "compress")]
  if let Some(coder) = coder.as_mut() {
    // The compressed path reports its outcome once, at this call site, so an
    // I/O or encoder error is never misclassified as `Aborted` by the guard's
    // drop path.
    match write_compressed_stream(
      io,
      stream_head,
      CompressStream {
        coder,
        pending_li,
        rx,
      },
      done_guard,
      chunked,
    )
    .await
    {
      Ok(()) => done_guard.finish(StreamOutcome::Completed),
      Err(err) => {
        if stream_head.is_tx_aborted() {
          done_guard.finish(StreamOutcome::Aborted);
        } else {
          done_guard.finish(StreamOutcome::IoErr);
        }
        return Err(err);
      }
    }
    return Ok(keep);
  }
  for data in pending_li.drain(..) {
    if stream_head.is_tx_aborted() {
      done_guard.finish(StreamOutcome::Aborted);
      return Err(SrvError::Io(IoError::new(ErrorKind::ConnectionAborted)));
    }
    let len = data.len();
    if let Err(err) = write_data(io, data, chunked).await {
      done_guard.finish(StreamOutcome::IoErr);
      return Err(err);
    }
    done_guard.add_byte(len);
  }
  loop {
    if stream_head.is_tx_aborted() {
      done_guard.finish(StreamOutcome::Aborted);
      return Err(SrvError::Io(IoError::new(ErrorKind::ConnectionAborted)));
    }
    let data = match select(stream_head.abort_notified(), rx.recv()).await {
      Either::Left(()) => {
        done_guard.finish(StreamOutcome::Aborted);
        return Err(SrvError::Io(IoError::new(ErrorKind::ConnectionAborted)));
      }
      Either::Right(Some(data)) => data,
      Either::Right(None) => break,
    };
    let len = data.len();
    if let Err(err) = write_data(io, data, chunked).await {
      done_guard.finish(StreamOutcome::IoErr);
      return Err(err);
    }
    done_guard.add_byte(len);
  }
  if stream_head.is_tx_aborted() {
    done_guard.finish(StreamOutcome::Aborted);
    return Err(SrvError::Io(IoError::new(ErrorKind::ConnectionAborted)));
  }
  if let Err(err) = finish_stream(io, chunked).await {
    done_guard.finish(StreamOutcome::IoErr);
    return Err(err);
  }
  done_guard.finish(StreamOutcome::Completed);
  Ok(keep)
}

/// Borrowed state of a compressed HTTP/1.1 streaming response.
#[cfg(feature = "compress")]
struct CompressStream<'a> {
  coder: &'a mut StreamCoder,
  pending_li: &'a mut Vec<LocalBuf>,
  rx: &'a mut Receiver<LocalBuf>,
}

/// Drains the channel after every chunk, sync-flushes and writes the result.
///
/// Errors are returned untouched: the caller finishes the guard with
/// [`StreamOutcome::IoErr`].
#[cfg(feature = "compress")]
async fn write_compressed_stream<S: AsyncWriteRentVec>(
  io: &mut S,
  stream_head: &DeferredHead,
  state: CompressStream<'_>,
  done_guard: &mut StreamDoneGuard,
  chunked: bool,
) -> Result<()> {
  for data in state.pending_li.drain(..) {
    if stream_head.is_tx_aborted() {
      return Err(SrvError::Io(IoError::new(ErrorKind::ConnectionAborted)));
    }
    state.coder.push(data.as_slice())?;
  }
  flush_coder(io, state.coder, done_guard, chunked).await?;
  loop {
    if stream_head.is_tx_aborted() {
      return Err(SrvError::Io(IoError::new(ErrorKind::ConnectionAborted)));
    }
    let data = match select(stream_head.abort_notified(), state.rx.recv()).await {
      Either::Left(()) => return Err(SrvError::Io(IoError::new(ErrorKind::ConnectionAborted))),
      Either::Right(Some(data)) => data,
      Either::Right(None) => break,
    };
    if !data.is_empty() {
      state.coder.push(data.as_slice())?;
    }
    state.coder.drain_ready(state.rx)?;
    flush_coder(io, state.coder, done_guard, chunked).await?;
  }
  if stream_head.is_tx_aborted() {
    return Err(SrvError::Io(IoError::new(ErrorKind::ConnectionAborted)));
  }
  let tail = state.coder.finish()?;
  if !tail.is_empty() {
    let len = tail.len();
    write_data(io, tail, chunked).await?;
    done_guard.add_byte(len);
  }
  finish_stream(io, chunked).await
}

/// Sync-flushes the encoder and writes whatever became ready.
#[cfg(feature = "compress")]
async fn flush_coder<S: AsyncWriteRentVec>(
  io: &mut S,
  coder: &mut StreamCoder,
  done_guard: &mut StreamDoneGuard,
  chunked: bool,
) -> Result<()> {
  let Some(out) = coder.flush()? else {
    return Ok(());
  };
  let len = out.len();
  write_data(io, out, chunked).await?;
  done_guard.add_byte(len);
  Ok(())
}

/// Writes one chunk in the transport framing.
async fn write_data<S: AsyncWriteRentVec>(io: &mut S, data: LocalBuf, chunked: bool) -> Result<()> {
  // An empty chunk is not a chunk. Encoding it would emit the terminating
  // `0\r\n\r\n` and end the response before the handler finished.
  if data.is_empty() {
    return Ok(());
  }
  if !chunked {
    let (res, _) = io.write_all(data).await;
    return res.map_err(SrvError::Io);
  }
  let mut prefix = LocalBufMut::with_cap(18);
  push_hex(&mut prefix, data.len() as u64);
  prefix.put_slice(b"\r\n");
  // One scattered write carries the size line, payload and trailing CRLF, so a
  // chunk costs one submission instead of three.
  let (res, ..) = io
    .write_vec_all([prefix.freeze(), data, LocalBuf::from_static(b"\r\n")])
    .await;
  res.map_err(SrvError::Io)
}

/// Writes the terminating chunk of a chunked body.
async fn finish_stream<S: AsyncWriteRent>(io: &mut S, chunked: bool) -> Result<()> {
  if !chunked {
    return Ok(());
  }
  let (res, _) = io.write_all(LocalBuf::from_static(b"0\r\n\r\n")).await;
  res.map_err(SrvError::Io)
}

/// Encodes the status line, user fields, connection policy and framing.
fn encode_head(
  status: StatusCode,
  header_li: &HeaderLi,
  body_len: Option<u64>,
  meta: RespMeta,
  framing: Framing,
) -> Result<LocalBuf> {
  let cap = 256
    + header_li
      .iter()
      .map(|(name, val)| name.len() + val.len() + 4)
      .sum::<usize>();
  let mut out = LocalBufMut::with_cap(cap);
  out.put_slice(if meta.version == Version::Http10 {
    b"HTTP/1.0 "
  } else {
    b"HTTP/1.1 "
  });
  push_int(&mut out, status.as_u16());
  out.put_u8(b' ');
  out.put_slice(status.reason().as_bytes());
  out.put_slice(b"\r\n");
  for (name, val) in header_li {
    let name = name.as_ref();
    let val = val.as_ref();
    if is_framing_header(name) {
      continue;
    }
    if !is_token(name.as_bytes()) || has_bad_field_ctl(val.as_bytes()) {
      drop_invalid_field(name);
      continue;
    }
    out.put_slice(name.as_bytes());
    out.put_slice(b": ");
    out.put_slice(val.as_bytes());
    out.put_slice(b"\r\n");
  }
  out.put_slice(if framing.keep {
    b"Connection: keep-alive\r\n"
  } else {
    b"Connection: close\r\n"
  });
  if framing.bodyless {
    if !status.is_bodyless()
      && let Some(len) = body_len
    {
      out.put_slice(b"Content-Length: ");
      push_int(&mut out, len);
      out.put_slice(b"\r\n");
    }
  } else if framing.chunked {
    out.put_slice(b"Transfer-Encoding: chunked\r\n");
  } else if let Some(len) = body_len {
    out.put_slice(b"Content-Length: ");
    push_int(&mut out, len);
    out.put_slice(b"\r\n");
  }
  out.put_slice(b"\r\n");
  Ok(out.freeze())
}

/// Whether the server owns a framing field and must not copy a user value.
fn is_framing_header(name: &str) -> bool {
  name.eq_ignore_ascii_case("content-length") || is_hop_field(name.as_bytes())
}

/// Appends a decimal integer.
fn push_int<T: itoa::Integer>(out: &mut LocalBufMut, val: T) {
  let mut buf = Buffer::new();
  out.put_slice(buf.format(val).as_bytes());
}

/// Appends a lower-case hexadecimal `u64`.
fn push_hex(out: &mut LocalBufMut, mut val: u64) {
  let mut buf = [0u8; 16];
  let mut idx = buf.len();
  loop {
    idx -= 1;
    buf[idx] = match (val & 0xF) as u8 {
      digit @ 0..=9 => b'0' + digit,
      digit => b'a' + (digit - 10),
    };
    val >>= 4;
    if val == 0 {
      break;
    }
  }
  out.put_slice(&buf[idx..]);
}
