//! Monomorphized service and layer contracts.

use core::future::Future;

use crate::{
  ctx::Ctx,
  response::{IntoResponse, Response},
};

/// One request handler behind the router.
///
/// A service is monomorphized into the router tree: no boxed or dynamically
/// dispatched service exists anywhere on the request path.
pub trait Service<S> {
  /// Handles one request.
  fn call(&self, ctx: Ctx<S>) -> impl Future<Output = Response>;
}

/// Wrapper that turns an inner service into a new service.
///
/// A middleware is a [`Layer`] plus the service it returns. The wrapped service
/// owns its inner service by value, so the whole chain keeps a single concrete
/// type that the compiler inlines.
pub trait Layer<Inner> {
  /// Service produced by the layer.
  type Service;

  /// Wraps `inner`.
  fn wrap(&self, inner: Inner) -> Self::Service;
}

/// Calls a closure over a request context as one service.
///
/// Handlers normally enter through [`crate::Router`], but a manually assembled
/// chain or a test can use this adapter directly.
pub struct ServiceFn<F> {
  /// Request function.
  f: F,
}

impl<F> ServiceFn<F> {
  /// Wraps one function.
  #[inline]
  pub const fn new(f: F) -> Self {
    Self { f }
  }
}

impl<S, F, Fut, R> Service<S> for ServiceFn<F>
where
  F: Fn(Ctx<S>) -> Fut,
  Fut: Future<Output = R>,
  R: IntoResponse,
{
  async fn call(&self, ctx: Ctx<S>) -> Response {
    (self.f)(ctx).await.into_response()
  }
}
