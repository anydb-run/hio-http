//! Generic, monomorphized router tree.

use core::{future::Future, marker::PhantomData};
use std::rc::Rc;

use smallvec::SmallVec;

use crate::{
  ctx::{Ctx, ParamLi},
  http::{Method, StatusCode},
  layer::{Layer, Service},
  response::{IntoResponse, Response},
};

/// Methods a route accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MethodFilter {
  /// Every method.
  Any,
  /// `GET`, and `HEAD` as its body-less counterpart.
  Get,
  /// `POST`.
  Post,
  /// `PUT`.
  Put,
  /// `DELETE`.
  Delete,
  /// `HEAD`.
  Head,
  /// `OPTIONS`.
  Options,
  /// `PATCH`.
  Patch,
  /// Any method outside the named set.
  Other,
}

impl From<Method> for MethodFilter {
  fn from(method: Method) -> Self {
    match method {
      Method::Get => Self::Get,
      Method::Post => Self::Post,
      Method::Put => Self::Put,
      Method::Delete => Self::Delete,
      Method::Head => Self::Head,
      Method::Options => Self::Options,
      Method::Patch => Self::Patch,
      Method::Other => Self::Other,
    }
  }
}

impl MethodFilter {
  /// Whether `method` passes this filter.
  #[inline]
  pub const fn matches(self, method: Method) -> bool {
    match self {
      Self::Any => true,
      Self::Get => matches!(method, Method::Get | Method::Head),
      Self::Post => matches!(method, Method::Post),
      Self::Put => matches!(method, Method::Put),
      Self::Delete => matches!(method, Method::Delete),
      Self::Head => matches!(method, Method::Head),
      Self::Options => matches!(method, Method::Options),
      Self::Patch => matches!(method, Method::Patch),
      Self::Other => matches!(method, Method::Other),
    }
  }
}

/// One segment of a route pattern.
#[derive(Debug, Clone)]
enum Segment {
  /// Literal segment.
  Static(String),
  /// `:name` capture.
  Param(Rc<str>),
}

/// Compiled route pattern.
#[derive(Debug, Clone)]
struct PathPattern {
  /// Segments in order.
  seg_li: Vec<Segment>,
}

/// Borrowed captures collected while matching a path.
type HitLi<'a> = SmallVec<[(Rc<str>, &'a str); 4]>;

impl PathPattern {
  /// Compiles a route path into segments.
  fn new(path: &str) -> Self {
    let seg_li = path
      .split('/')
      .map(|seg| match seg.strip_prefix(':') {
        Some(name) => Segment::Param(Rc::from(name)),
        None => Segment::Static(seg.to_owned()),
      })
      .collect();
    Self { seg_li }
  }

  /// Matches `path` and collects every capture in one pass.
  ///
  /// Returns `None` without materializing a param `String` when the pattern
  /// does not match. Captures up to the inline capacity borrow the path
  /// directly; only a fully matched pattern converts them.
  fn capture(&self, path: &str) -> Option<ParamLi> {
    let mut hit_li: HitLi<'_> = SmallVec::new();
    let mut path_iter = path.split('/');
    for seg in &self.seg_li {
      let part = path_iter.next()?;
      match seg {
        Segment::Static(want) if want != part => return None,
        Segment::Param(_) if part.is_empty() => return None,
        Segment::Param(name) => hit_li.push((Rc::clone(name), part)),
        Segment::Static(_) => {}
      }
    }
    path_iter.next().is_none().then(|| {
      // Materialize param Strings only once the whole pattern matched.
      hit_li
        .into_iter()
        .map(|(name, part)| (name, part.to_owned()))
        .collect()
    })
  }
}

/// Strips a nesting prefix at a segment boundary.
fn strip_prefix<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
  if prefix == "/" {
    return Some(path);
  }
  let rest = path.strip_prefix(prefix)?;
  if rest.is_empty() || rest.starts_with('/') {
    Some(rest)
  } else {
    None
  }
}

/// Request handler accepted by the router.
///
/// `T` is a signature marker: `()` selects a zero-argument handler and
/// `(Ctx<S>,)` selects one that receives the request context.
pub trait Handler<S, T> {
  /// Future returned by the handler.
  type Fut: Future<Output = Self::Res>;

  /// Value the future resolves to.
  type Res: IntoResponse;

  /// Runs the handler.
  fn call(&self, ctx: Ctx<S>) -> Self::Fut;
}

impl<S, F, Fut, R> Handler<S, ()> for F
where
  F: Fn() -> Fut,
  Fut: Future<Output = R>,
  R: IntoResponse,
{
  type Fut = Fut;
  type Res = R;

  #[inline]
  fn call(&self, _ctx: Ctx<S>) -> Self::Fut {
    self()
  }
}

impl<S, F, Fut, R> Handler<S, (Ctx<S>,)> for F
where
  F: Fn(Ctx<S>) -> Fut,
  Fut: Future<Output = R>,
  R: IntoResponse,
{
  type Fut = Fut;
  type Res = R;

  #[inline]
  fn call(&self, ctx: Ctx<S>) -> Self::Fut {
    self(ctx)
  }
}

/// Terminal service of a router that no route matched.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoRoute;

impl<S> Service<S> for NoRoute {
  async fn call(&self, _ctx: Ctx<S>) -> Response {
    Response::new(StatusCode::NOT_FOUND)
  }
}

/// One route chained in front of the routes registered before it.
pub struct RouteNode<C, H, T> {
  /// Routes registered earlier.
  prev: C,
  /// Compiled path.
  path: PathPattern,
  /// Accepted methods.
  method: MethodFilter,
  /// Handler.
  handler: H,
  /// Signature marker.
  mark: PhantomData<fn() -> T>,
}

impl<S, C, H, T> Service<S> for RouteNode<C, H, T>
where
  C: Service<S>,
  H: Handler<S, T>,
{
  async fn call(&self, mut ctx: Ctx<S>) -> Response {
    if self.method.matches(ctx.method())
      && let Some(capture_li) = self.path.capture(ctx.path())
    {
      ctx.mark_matched();
      ctx.extend_param(capture_li);
      return self.handler.call(ctx).await.into_response();
    }
    self.prev.call(ctx).await
  }
}

/// One nested router and the prefix that selects it.
pub struct Nest<C1, C2, S> {
  /// Prefix relative to the parent path.
  prefix: String,
  /// Parent routes.
  outer: C1,
  /// Nested routes.
  inner: C2,
  /// State the nested router was built with.
  inner_state: Rc<S>,
}

impl<S, C1, C2> Service<S> for Nest<C1, C2, S>
where
  C1: Service<S>,
  C2: Service<S>,
{
  async fn call(&self, ctx: Ctx<S>) -> Response {
    let cur = ctx.path();
    if strip_prefix(cur, &self.prefix).is_none() {
      return self.outer.call(ctx).await;
    }
    let strip_len = if self.prefix == "/" {
      0
    } else {
      self.prefix.len()
    };
    let mut probe = ctx.clone();
    let matched = probe.ensure_matched();
    probe.push_strip(strip_len);
    probe.replace_state(Rc::clone(&self.inner_state));
    let resp = self.inner.call(probe).await;
    if !matched.get() && resp.status() == StatusCode::NOT_FOUND {
      return self.outer.call(ctx).await;
    }
    resp
  }
}

/// One merged router consulted after the other.
pub struct Merge<C1, C2, S> {
  /// Routes consulted first.
  first: C1,
  /// Routes consulted when the first pass matched nothing.
  second: C2,
  /// State the second router was built with.
  second_state: Rc<S>,
}

impl<S, C1, C2> Service<S> for Merge<C1, C2, S>
where
  C1: Service<S>,
  C2: Service<S>,
{
  async fn call(&self, mut ctx: Ctx<S>) -> Response {
    let mut probe = ctx.clone();
    let matched = probe.ensure_matched();
    let resp = self.first.call(probe).await;
    // A first-pass layer may answer without reaching a route (auth rejection,
    // for example). Any response other than a plain 404 is authoritative.
    if matched.get() || resp.status() != StatusCode::NOT_FOUND {
      return resp;
    }
    ctx.replace_state(Rc::clone(&self.second_state));
    self.second.call(ctx).await
  }
}

/// Generic router.
///
/// `S` is the application state shared by every request; `C` is the concrete
/// route chain. Both are fixed at compile time, so dispatch is a chain of
/// inlined calls with no `dyn` or boxed future.
pub struct Router<S = (), C = NoRoute> {
  /// Router state.
  pub(crate) state: Rc<S>,
  /// Route chain.
  pub(crate) route: C,
}

impl Router<(), NoRoute> {
  /// Creates an empty router with `()` state.
  #[inline]
  pub fn new() -> Self {
    Self {
      state: Rc::new(()),
      route: NoRoute,
    }
  }
}

impl Default for Router<(), NoRoute> {
  #[inline]
  fn default() -> Self {
    Self::new()
  }
}

impl<S> Router<S, NoRoute> {
  /// Creates an empty router with explicit state.
  #[inline]
  pub fn with_state(state: S) -> Self {
    Self {
      state: Rc::new(state),
      route: NoRoute,
    }
  }
}

impl<S, C> Router<S, C> {
  /// Adds one route for `method`.
  pub fn route<H, T>(
    self,
    path: impl Into<String>,
    method: impl Into<MethodFilter>,
    handler: H,
  ) -> Router<S, RouteNode<C, H, T>>
  where
    H: Handler<S, T>,
  {
    let mut path = path.into();
    if path != "*" && !path.starts_with('/') {
      path.insert(0, '/');
    }
    let method = method.into();
    Router {
      state: self.state,
      route: RouteNode {
        prev: self.route,
        path: PathPattern::new(&path),
        method,
        handler,
        mark: PhantomData,
      },
    }
  }

  /// Adds a `GET` route.
  #[inline]
  pub fn get<H, T>(self, path: impl Into<String>, handler: H) -> Router<S, RouteNode<C, H, T>>
  where
    H: Handler<S, T>,
  {
    self.route(path, MethodFilter::Get, handler)
  }

  /// Adds a `POST` route.
  #[inline]
  pub fn post<H, T>(self, path: impl Into<String>, handler: H) -> Router<S, RouteNode<C, H, T>>
  where
    H: Handler<S, T>,
  {
    self.route(path, MethodFilter::Post, handler)
  }

  /// Adds a `PUT` route.
  #[inline]
  pub fn put<H, T>(self, path: impl Into<String>, handler: H) -> Router<S, RouteNode<C, H, T>>
  where
    H: Handler<S, T>,
  {
    self.route(path, MethodFilter::Put, handler)
  }

  /// Adds a `DELETE` route.
  #[inline]
  pub fn delete<H, T>(self, path: impl Into<String>, handler: H) -> Router<S, RouteNode<C, H, T>>
  where
    H: Handler<S, T>,
  {
    self.route(path, MethodFilter::Delete, handler)
  }

  /// Adds a `PATCH` route.
  #[inline]
  pub fn patch<H, T>(self, path: impl Into<String>, handler: H) -> Router<S, RouteNode<C, H, T>>
  where
    H: Handler<S, T>,
  {
    self.route(path, MethodFilter::Patch, handler)
  }

  /// Adds a `HEAD` route.
  #[inline]
  pub fn head<H, T>(self, path: impl Into<String>, handler: H) -> Router<S, RouteNode<C, H, T>>
  where
    H: Handler<S, T>,
  {
    self.route(path, MethodFilter::Head, handler)
  }

  /// Wraps every route registered so far in `layer`.
  ///
  /// Layers apply in registration order: a layer added after another one sits
  /// outside it and observes the request first.
  pub fn layer<L>(self, layer: L) -> Router<S, L::Service>
  where
    L: Layer<C>,
  {
    Router {
      state: self.state,
      route: layer.wrap(self.route),
    }
  }

  /// Merges `other` into this router.
  ///
  /// The first router keeps priority; `other` is consulted only when no route
  /// of the first pass matched.
  pub fn merge<C2>(self, other: Router<S, C2>) -> Router<S, Merge<C, C2, S>> {
    Router {
      state: self.state,
      route: Merge {
        first: self.route,
        second: other.route,
        second_state: other.state,
      },
    }
  }

  /// Mounts `other` under `prefix`.
  ///
  /// A request whose path equals `prefix` or starts with `prefix/` is
  /// dispatched into `other` with the prefix removed. Other paths fall through
  /// to the routes registered before this call.
  pub fn nest<C2>(
    self,
    prefix: impl Into<String>,
    other: Router<S, C2>,
  ) -> Router<S, Nest<C, C2, S>> {
    let mut prefix = prefix.into();
    if !prefix.starts_with('/') {
      prefix.insert(0, '/');
    }
    while prefix.len() > 1 && prefix.ends_with('/') {
      prefix.pop();
    }
    Router {
      state: self.state,
      route: Nest {
        prefix,
        outer: self.route,
        inner: other.route,
        inner_state: other.state,
      },
    }
  }

  /// Router state.
  #[inline]
  pub fn state(&self) -> &S {
    &self.state
  }
}

#[cfg(test)]
#[path = "../tests/unit/router.rs"]
mod tests;
