//! Route-level content-coding policy and custom codec stacks.
//!
//! [`CompressLayer`] does not reimplement builtin compression. It resolves the
//! route policy against the request head and hands the result to the shared
//! writer pipeline, which already owns the `Vary`, `ETag`, buffered fallback and
//! drain-then-flush rules.
//!
//! A stack built from custom [`Codec`](hio_compress::Codec)s cannot travel
//! through that pipeline: the writer carries a fixed [`CompressCfg`], not a
//! type-level stack, and this crate keeps `dyn` out of the request path. The
//! layer therefore encodes a custom stack itself and publishes the coding
//! through `Content-Encoding`; the shared pipeline skips every response that
//! already names a coding, so a body is never compressed twice.
//!
//! A deferred head stays mutable after the layer returns, so its representation
//! cannot be fixed here. Deferred streams pass through as identity: no
//! `Content-Encoding`, no `Vary` and no `ETag` rewriting.

use core::mem;
use std::rc::Rc;

use hio_buf::LocalBuf;
use hio_compress::{CodecStack, Encoding, NoCodec, StreamEncoder};
use hio_exec::{Either, select, spawn_local};
use hio_sync::mpsc;

use crate::{
  body::StreamBody,
  compress::{CompressCfg, RespCompress, mark_encoded, response_eligible, vary_accept_encoding},
  ctx::Ctx,
  layer::{Layer, Service},
  response::{Body, Response},
};

/// Chunks buffered between the request producer and the encoding forwarder.
const FORWARD_CAP: usize = 4;

/// Route policy and, optionally, the custom codec stack that implements it.
///
/// `NoCodec` is the default stack: it adds no custom encoding, so the layer only
/// overrides the builtin policy. A real stack is mounted with
/// [`Self::with_stack`], which also names the coding it produces.
pub struct CompressLayer<C = NoCodec> {
  /// Policy applied to this route subtree.
  cfg: CompressCfg,
  /// Wire coding the custom stack produces, or `None` for the builtin pipeline.
  encoding: Option<Encoding>,
  /// Custom codec stack; unused when `encoding` is `None`.
  stack: C,
}

impl CompressLayer<NoCodec> {
  /// Layer with the crate defaults.
  #[inline]
  pub const fn new() -> Self {
    Self::with_cfg(CompressCfg::new())
  }

  /// Layer with `cfg` applied to every response under it.
  #[inline]
  pub const fn with_cfg(cfg: CompressCfg) -> Self {
    Self {
      cfg,
      encoding: None,
      stack: NoCodec,
    }
  }
}

impl Default for CompressLayer<NoCodec> {
  #[inline]
  fn default() -> Self {
    Self::new()
  }
}

impl<C: CodecStack> CompressLayer<C> {
  /// Layer that encodes with `stack` and advertises `encoding` on the wire.
  ///
  /// `cfg.pref_li` must list `encoding`, otherwise the request never negotiates
  /// it and the body stays identity.
  #[inline]
  pub const fn with_stack(cfg: CompressCfg, encoding: Encoding, stack: C) -> Self {
    Self {
      cfg,
      encoding: Some(encoding),
      stack,
    }
  }
}

impl<Inner, C: CodecStack> Layer<Inner> for CompressLayer<C> {
  type Service = CompressLayerSvc<Inner, C>;

  #[inline]
  fn wrap(&self, inner: Inner) -> Self::Service {
    CompressLayerSvc {
      inner,
      cfg: self.cfg,
      encoding: self.encoding,
      stack: self.stack.clone(),
    }
  }
}

/// Service produced by [`CompressLayer`].
pub struct CompressLayerSvc<Inner, C: CodecStack> {
  /// Wrapped service.
  inner: Inner,
  /// Policy applied to the response.
  cfg: CompressCfg,
  /// Custom coding, or `None` for the builtin pipeline.
  encoding: Option<Encoding>,
  /// Custom codec stack.
  stack: C,
}

impl<S, Inner, C> Service<S> for CompressLayerSvc<Inner, C>
where
  Inner: Service<S>,
  C: CodecStack,
{
  async fn call(&self, ctx: Ctx<S>) -> Response {
    let is_head = ctx.method().is_head();
    let comp = RespCompress::for_head(ctx.head(), self.cfg);
    let resp = self.inner.call(ctx).await;
    match self.encoding {
      None => apply_policy(resp, comp),
      Some(encoding) => apply_stack(
        resp,
        self.cfg,
        encoding,
        comp.accept == Some(encoding),
        &self.stack,
        is_head,
      ),
    }
  }
}

/// Applies a builtin policy override.
fn apply_policy(resp: Response, comp: RespCompress) -> Response {
  if resp.compress_override().is_some() || resp.is_no_compress() {
    // A nested layer closer to the route already decided the policy; the outer
    // layer must not widen or replace it.
    return resp;
  }
  if !comp.cfg.enabled {
    // Opting the subtree out also keeps `Vary` off: no representation under
    // this layer is ever selected from `Accept-Encoding`.
    return resp.no_compress();
  }
  resp.set_compress_override(comp)
}

/// Encodes the response with a custom stack.
///
/// The response is left untouched when the route opted out, the representation
/// is not compressible, the client did not accept `encoding`, or the encoded
/// form is not smaller. A fallback also marks the response as uncompressed so
/// the builtin pipeline cannot silently substitute its own coding.
fn apply_stack<C: CodecStack>(
  mut resp: Response,
  cfg: CompressCfg,
  encoding: Encoding,
  accepted: bool,
  stack: &C,
  is_head: bool,
) -> Response {
  if !cfg.enabled || resp.is_no_compress() || resp.compress_override().is_some() {
    return resp;
  }
  let body = resp.take_body();
  if matches!(&body, Body::Stream(stream) if stream.is_deferred()) {
    // A deferred producer may still change the status, append `Content-Type` or
    // name its own coding before releasing the head, so a coding decided now
    // could end up contradicting the final representation. Pass the body and
    // its head through untouched instead.
    resp.set_body(body);
    return resp.no_compress();
  }
  if !response_eligible(resp.status(), is_head, resp.header_li_mut(), false) {
    resp.set_body(body);
    return resp;
  }
  // The route selects its representation from `Accept-Encoding`, so a shared
  // cache must key on the field even when this client cannot take the coding or
  // the coded form turns out not to shrink. An empty body or one below the
  // threshold is plain for every client, so it stays out of negotiation.
  let negotiated = match &body {
    Body::Empty | Body::File { .. } => false,
    Body::Buf(buf) => buf.len() >= cfg.min_len,
    Body::Stream(_) => true,
  };
  if !negotiated {
    resp.set_body(body);
    return resp;
  }
  vary_accept_encoding(resp.header_li_mut());
  if !accepted {
    // The route advertises only its custom coding; falling back to a builtin
    // pass would send a coding this route never negotiated.
    resp.set_body(body);
    return resp.no_compress();
  }
  match body {
    Body::Empty | Body::File { .. } => resp,
    Body::Buf(buf) => match encode_buf(buf, stack, cfg.min_len) {
      Ok(compressed) => {
        mark_encoded(resp.header_li_mut(), encoding);
        resp.set_body(Body::Buf(compressed));
        resp
      }
      // The coded form failed or did not shrink. Put the untouched body back:
      // `take_body` emptied the response, so dropping `raw` here would send an
      // empty representation under the handler's status.
      Err(raw) => {
        resp.set_body(Body::Buf(raw));
        resp.no_compress()
      }
    },
    Body::Stream(body) => match encode_stream(body, stack, cfg.stream_batch_max.max(1)) {
      Ok(body) => {
        mark_encoded(resp.header_li_mut(), encoding);
        resp.set_body(Body::Stream(body));
        resp
      }
      // `encode_stream` hands the body back unspawned when the stack cannot
      // build a streaming encoder, so the stream still reaches the peer and its
      // completion hook runs normally.
      Err(body) => {
        resp.set_body(Body::Stream(body));
        resp.no_compress()
      }
    },
  }
}

/// Encodes one buffered body, or returns the original in `Err`.
fn encode_buf<C: CodecStack>(
  raw: LocalBuf,
  stack: &C,
  min_len: usize,
) -> Result<LocalBuf, LocalBuf> {
  if raw.len() < min_len {
    return Err(raw);
  }
  let Ok(mut enc) = stack.encoder() else {
    return Err(raw);
  };
  let mut out = Vec::with_capacity(raw.len());
  if enc.push(raw.as_slice(), &mut out).is_err() || enc.finish(&mut out).is_err() {
    return Err(raw);
  }
  if out.len() >= raw.len() {
    return Err(raw);
  }
  Ok(LocalBuf::from_vec(out))
}

/// Wraps a streaming body in a forwarder that encodes and flushes every chunk.
///
/// Only a finalized head reaches it. The forwarder aborts as soon as the writer
/// drops the body, releasing the inner receiver so the producer observes a
/// closed channel; the shared head and completion hook still reach the wire.
fn encode_stream<C: CodecStack>(
  body: StreamBody,
  stack: &C,
  batch_max: usize,
) -> Result<StreamBody, StreamBody> {
  let Ok(mut enc) = stack.encoder() else {
    return Err(body);
  };
  let StreamBody {
    rx: mut inner_rx,
    head,
    deferred,
    close_guard,
    done_hook,
  } = body;
  let watch = Rc::clone(&head);
  let (tx, rx) = mpsc::channel(FORWARD_CAP);
  spawn_local(async move {
    let mut out = Vec::new();
    let mut in_cnt = 0usize;
    loop {
      // `close_notified` is edge triggered, so a writer that already dropped the
      // body must be seen before the next wait.
      if watch.is_closed() || watch.is_tx_aborted() {
        return;
      }
      let chunk = match select(
        watch.abort_notified(),
        select(watch.close_notified(), inner_rx.recv()),
      )
      .await
      {
        // The peer went away or the producer aborted: stop immediately without
        // encoding trailers so downstream writers observe the abort.
        Either::Left(()) | Either::Right(Either::Left(())) => return,
        Either::Right(Either::Right(chunk)) => chunk,
      };
      let Some(chunk) = chunk else { break };
      if enc.push(chunk.as_slice(), &mut out).is_err() {
        return;
      }
      in_cnt += chunk.len();
      // Drain what the producer already published, up to one batch.
      while in_cnt < batch_max {
        match inner_rx.try_recv() {
          Ok(next) => {
            if enc.push(next.as_slice(), &mut out).is_err() {
              return;
            }
            in_cnt += next.len();
          }
          Err(_) => break,
        }
      }
      if enc.flush(&mut out).is_err() {
        return;
      }
      in_cnt = 0;
      if !out.is_empty()
        && tx
          .send(LocalBuf::from_vec(mem::take(&mut out)))
          .await
          .is_err()
      {
        return;
      }
    }
    if enc.finish(&mut out).is_ok() && !out.is_empty() {
      let _ = tx.send(LocalBuf::from_vec(out)).await;
    }
  })
  .detach();
  Ok(StreamBody {
    rx,
    head,
    deferred,
    close_guard,
    done_hook,
  })
}
