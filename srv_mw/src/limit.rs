//! Request body size middleware.

use hio_http_base::vocab::StatusCode;
use hio_http1::BodyMode;
use hio_srv::{Ctx as SrvCtx, Layer, Response, Service};

/// Rejects requests whose body exceeds a byte limit.
///
/// The server buffers a request body before middleware runs, so this is a
/// logical limit; [`hio_srv::SrvCfg::with_max_body_len`] bounds the buffer
/// itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodyLimit {
  /// Maximum accepted body length.
  max: usize,
}

impl BodyLimit {
  /// Builds the middleware with one byte limit.
  #[inline]
  pub const fn new(max: usize) -> Self {
    Self { max }
  }

  /// Whether `ctx` carries a body above the limit.
  fn exceeded<S>(&self, ctx: &SrvCtx<S>) -> bool {
    let declared = match ctx.head().body_mode() {
      BodyMode::Length(len) => Some(len),
      BodyMode::Empty | BodyMode::Chunked | BodyMode::Eof => None,
    };
    declared.is_some_and(|len| len > self.max as u64) || ctx.body().len() > self.max
  }
}

/// Service produced by [`BodyLimit`].
pub struct BodyLimitSvc<Inner> {
  /// Wrapped service.
  inner: Inner,
  /// Byte limit.
  cfg: BodyLimit,
}

impl<Inner> Layer<Inner> for BodyLimit {
  type Service = BodyLimitSvc<Inner>;

  #[inline]
  fn wrap(&self, inner: Inner) -> Self::Service {
    BodyLimitSvc { inner, cfg: *self }
  }
}

impl<S, Inner: Service<S>> Service<S> for BodyLimitSvc<Inner> {
  async fn call(&self, ctx: SrvCtx<S>) -> Response {
    if self.cfg.exceeded(&ctx) {
      return Response::new(StatusCode::PAYLOAD_TOO_LARGE);
    }
    self.inner.call(ctx).await
  }
}
