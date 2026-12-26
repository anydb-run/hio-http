//! Per-request context: connection peer, parsed head, body and local state.

use core::{
  any::Any,
  cell::{Cell, RefCell},
  fmt::{Display, Formatter, Result as FmtResult},
  net::{IpAddr, SocketAddr},
};
use std::rc::Rc;

use hio_buf::LocalBuf;
use smallvec::SmallVec;

use crate::{
  error::{Result, SrvError},
  h1::RequestHead,
  http::{Method, Version},
  req_body::{ExpectGate, ReqBody},
};

/// Address of the connected peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PeerAddr(SocketAddr);

impl PeerAddr {
  /// Wraps one socket address.
  #[inline]
  pub const fn new(addr: SocketAddr) -> Self {
    Self(addr)
  }

  /// Inner socket address.
  #[inline]
  pub const fn get(self) -> SocketAddr {
    self.0
  }

  /// IP address of the peer.
  #[inline]
  pub const fn ip(self) -> IpAddr {
    self.0.ip()
  }

  /// Port of the peer.
  #[inline]
  pub const fn port(self) -> u16 {
    self.0.port()
  }
}

impl Display for PeerAddr {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    Display::fmt(&self.0, f)
  }
}

impl From<SocketAddr> for PeerAddr {
  #[inline]
  fn from(addr: SocketAddr) -> Self {
    Self(addr)
  }
}

impl From<PeerAddr> for SocketAddr {
  #[inline]
  fn from(addr: PeerAddr) -> Self {
    addr.0
  }
}

/// Named extension value a middleware may attach to a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttrValue {
  /// UTF-8 text.
  Text(String),
  /// Unsigned integer.
  Uint(u64),
  /// Boolean.
  Bool(bool),
  /// Raw bytes, inline for the fixed-size identities middleware stores.
  Bin(SmallVec<[u8; 16]>),
  /// A parsed IP address, stored without a byte layout.
  Ip(IpAddr),
}

impl AttrValue {
  /// Wraps raw bytes, keeping up to sixteen of them inline.
  #[inline]
  pub fn bin(bytes: &[u8]) -> Self {
    Self::Bin(SmallVec::from_slice(bytes))
  }
}

/// One named extension entry.
///
/// The key is a `'static` name: every framework attribute is a constant, so the
/// channel never allocates for a key.
type Attr = (&'static str, AttrValue);

/// Path captures of one matched route.
pub(crate) type ParamLi = SmallVec<[(Rc<str>, String); 4]>;

/// Request context passed to handlers and middleware.
///
/// The context owns the parsed head and the collected request body. `state` is
/// shared with the router by reference count, so a handler reads it without a
/// clone and mutation stays explicit through the user's own interior
/// mutability.
pub struct Ctx<S> {
  /// Connected peer.
  peer: PeerAddr,
  /// Parsed request head.
  head: RequestHead,
  /// Collected request body.
  body: LocalBuf,
  /// Router state shared by every request.
  state: Rc<S>,
  /// Bytes stripped from the front of the path by a nested router.
  strip: usize,
  /// Path captures of the route that matched.
  param_li: ParamLi,
  /// Named extension values attached by middleware.
  attr_li: SmallVec<[Attr; 3]>,
  /// Keep service handles separate from named values, so a middleware stack
  /// with device metadata, client IP and two services stays inline.
  shared_li: SmallVec<[Rc<dyn Any>; 2]>,
  /// Whether a route already handled the request; created lazily by merge or
  /// nest and shared with every clone so a speculative dispatch can report its
  /// outcome without allocating on the common single-router path.
  matched: Option<Rc<Cell<bool>>>,
  /// Optional bounded streaming request body, taken once by the matched handler.
  stream_body: Option<Rc<RefCell<Option<ReqBody>>>>,
  /// Optional on-demand `100 Continue` coordinator for HTTP/1.1 streaming requests.
  expect_continue: Option<Rc<ExpectGate>>,
}

impl<S> Ctx<S> {
  /// Builds a context for one parsed request.
  pub(crate) fn new(peer: PeerAddr, head: RequestHead, body: LocalBuf, state: Rc<S>) -> Self {
    Self {
      peer,
      head,
      body,
      state,
      strip: 0,
      param_li: SmallVec::new(),
      attr_li: SmallVec::new(),
      shared_li: SmallVec::new(),
      matched: None,
      stream_body: None,
      expect_continue: None,
    }
  }

  /// Builds a context carrying a bounded streaming request body.
  pub(crate) fn with_stream_body(
    peer: PeerAddr,
    head: RequestHead,
    stream_body: ReqBody,
    state: Rc<S>,
  ) -> Self {
    Self {
      peer,
      head,
      body: LocalBuf::new(),
      state,
      strip: 0,
      param_li: SmallVec::new(),
      attr_li: SmallVec::new(),
      shared_li: SmallVec::new(),
      matched: None,
      stream_body: Some(Rc::new(RefCell::new(Some(stream_body)))),
      expect_continue: None,
    }
  }

  /// Attaches an on-demand `100 Continue` gate for deferred interim confirmation.
  #[inline]
  pub(crate) fn with_expect_continue(mut self, gate: Option<Rc<ExpectGate>>) -> Self {
    self.expect_continue = gate;
    self
  }

  /// Connected peer.
  #[inline]
  pub const fn peer(&self) -> PeerAddr {
    self.peer
  }

  /// Parsed method.
  #[inline]
  pub const fn method(&self) -> Method {
    self.head.method()
  }

  /// Method token as it appeared on the wire.
  #[inline]
  pub fn method_str(&self) -> &str {
    self.head.method_str()
  }

  /// Protocol version.
  #[inline]
  pub const fn version(&self) -> Version {
    self.head.version()
  }

  /// Request path with the nested-router prefix removed.
  ///
  /// A nested router mounted exactly at its prefix sees `/`, so a root route
  /// inside it matches.
  #[inline]
  pub fn path(&self) -> &str {
    let path = self.head.path();
    match path.get(self.strip..) {
      Some("") | None => "/",
      Some(rest) => rest,
    }
  }

  /// Full request target, query string included.
  #[inline]
  pub fn target(&self) -> &str {
    self.head.target()
  }

  /// Query string without the leading `?`.
  #[inline]
  pub fn query(&self) -> &str {
    self.head.query()
  }

  /// Parsed head.
  #[inline]
  pub const fn head(&self) -> &RequestHead {
    &self.head
  }

  /// Collected request body.
  #[inline]
  pub fn body(&self) -> &[u8] {
    self.body.as_slice()
  }

  /// Collected request body as its owning buffer.
  #[inline]
  pub const fn body_buf(&self) -> &LocalBuf {
    &self.body
  }

  /// Returns whether an unconsumed streaming request body is attached.
  #[inline]
  pub fn has_stream_body(&self) -> bool {
    self
      .stream_body
      .as_ref()
      .is_some_and(|slot| slot.borrow().is_some())
  }

  /// Takes ownership of the streaming request body, returning `None` when the
  /// server buffered the request or another caller already took it.
  #[inline]
  pub fn take_stream_body(&self) -> Option<ReqBody> {
    self
      .stream_body
      .as_ref()
      .and_then(|slot| slot.borrow_mut().take())
  }

  /// Declared or buffered byte length of the request body, when known.
  #[inline]
  pub fn body_len_hint(&self) -> Option<u64> {
    if let Some(slot) = &self.stream_body
      && let Some(body) = slot.borrow().as_ref()
    {
      return body.len_hint();
    }
    Some(self.body.len() as u64)
  }

  /// Collects the request body up to `max_len`, whether buffered or streamed.
  ///
  /// # Errors
  ///
  /// Returns [`SrvError::BodyTooLarge`] if the payload exceeds `max_len`, or
  /// forwards any streaming read failure.
  pub async fn read_body(&self, max_len: usize) -> Result<LocalBuf> {
    if let Some(mut stream) = self.take_stream_body() {
      return stream.read_all(max_len).await;
    }
    if self.body.len() > max_len {
      return Err(SrvError::BodyTooLarge);
    }
    Ok(self.body.clone())
  }

  /// Writes `100 Continue` on demand when the request asked for it.
  ///
  /// Calling this method after pre-checks lets a streaming handler accept the
  /// payload before pulling chunks when [`crate::SrvCfg::with_stream_body`]
  /// (`true`) is active. In buffered mode (`stream_body == false`), HTTP/1.1
  /// sends `100 Continue` eagerly before reading and buffering the request body
  /// prior to handler dispatch. Requests without `Expect: 100-continue`, empty
  /// bodies, HTTP/2, HTTP/3, or repeated calls treat this as a no-op.
  ///
  /// # Errors
  ///
  /// Returns [`SrvError::Io`] if writing the interim response to the client
  /// fails.
  pub async fn send_continue(&self) -> Result<()> {
    if let Some(gate) = &self.expect_continue {
      gate.release().await?;
    }
    Ok(())
  }

  /// First value of the field named `name`, compared case-insensitively.
  #[inline]
  pub fn header(&self, name: &str) -> Option<&str> {
    self.head.header(name)
  }

  /// Router state.
  #[inline]
  pub fn state(&self) -> &S {
    &self.state
  }

  /// Path capture named `name`, if the matched route declared it.
  pub fn param(&self, name: &str) -> Option<&str> {
    self
      .param_li
      .iter()
      .find(|(key, _)| key.as_ref() == name)
      .map(|(_, val)| val.as_str())
  }

  /// Named extension values attached by middleware.
  pub fn attr_li(&self) -> impl Iterator<Item = (&'static str, &AttrValue)> {
    self.attr_li.iter().map(|(key, val)| (*key, val))
  }

  /// Named extension value.
  pub fn attr(&self, name: &str) -> Option<&AttrValue> {
    self
      .attr_li
      .iter()
      .find(|(key, _)| *key == name)
      .map(|(_, val)| val)
  }

  /// Inserts or replaces one named extension value.
  pub fn set_attr(&mut self, name: &'static str, val: AttrValue) {
    if let Some(entry) = self.attr_li.iter_mut().find(|(key, _)| *key == name) {
      entry.1 = val;
    } else {
      self.attr_li.push((name, val));
    }
  }

  /// Borrows the middleware handle of this type, independent of router state.
  pub fn shared<T: 'static>(&self) -> Option<&T> {
    self.shared_li.iter().find_map(|val| val.downcast_ref())
  }

  /// Installs a per-core handle for this request. Passing `None` removes it.
  ///
  /// Use a distinct newtype for each role. Cloned contexts retain the handle
  /// even when the layer that installed it has been dropped.
  pub fn set_shared<T: 'static>(&mut self, val: Option<Rc<T>>) {
    let pos = self.shared_li.iter().position(|old| old.is::<T>());
    match (pos, val) {
      (Some(idx), Some(val)) => self.shared_li[idx] = val,
      (None, Some(val)) => self.shared_li.push(val),
      (Some(idx), None) => {
        self.shared_li.swap_remove(idx);
      }
      (None, None) => {}
    }
  }

  /// Appends the captured path parameters of the matched route.
  pub(crate) fn extend_param(&mut self, param_li: ParamLi) {
    self.param_li.extend(param_li);
  }

  /// Replaces the router state when a nested or merged router owns its own.
  #[inline]
  pub(crate) fn replace_state(&mut self, state: Rc<S>) {
    self.state = state;
  }

  /// Removes the leading `len` bytes of the path for a nested router.
  #[inline]
  pub(crate) fn push_strip(&mut self, len: usize) {
    self.strip = self.strip.saturating_add(len);
  }

  /// Creates the shared match cell when a merging or nesting router needs it.
  pub(crate) fn ensure_matched(&mut self) -> Rc<Cell<bool>> {
    Rc::clone(
      self
        .matched
        .get_or_insert_with(|| Rc::new(Cell::new(false))),
    )
  }

  /// Clones the request metadata with router state replaced by `()`.
  #[must_use]
  #[inline]
  pub fn without_state(&self) -> Ctx<()> {
    Ctx {
      peer: self.peer,
      head: self.head.clone(),
      body: self.body.clone(),
      state: unit_state(),
      strip: self.strip,
      param_li: self.param_li.clone(),
      attr_li: self.attr_li.clone(),
      shared_li: self.shared_li.clone(),
      matched: self.matched.as_ref().map(Rc::clone),
      stream_body: self.stream_body.as_ref().map(Rc::clone),
      expect_continue: self.expect_continue.as_ref().map(Rc::clone),
    }
  }

  /// Replaces router state with `()` without cloning request metadata.
  #[must_use]
  #[inline]
  pub fn into_without_state(self) -> Ctx<()> {
    Ctx {
      peer: self.peer,
      head: self.head,
      body: self.body,
      state: unit_state(),
      strip: self.strip,
      param_li: self.param_li,
      attr_li: self.attr_li,
      shared_li: self.shared_li,
      matched: self.matched,
      stream_body: self.stream_body,
      expect_continue: self.expect_continue,
    }
  }

  /// Records that a route handled the request.
  #[inline]
  pub(crate) fn mark_matched(&mut self) {
    if let Some(cell) = &self.matched {
      cell.set(true);
    }
  }
}

impl<S> Clone for Ctx<S> {
  fn clone(&self) -> Self {
    Self {
      peer: self.peer,
      head: self.head.clone(),
      body: self.body.clone(),
      state: Rc::clone(&self.state),
      strip: self.strip,
      param_li: self.param_li.clone(),
      attr_li: self.attr_li.clone(),
      shared_li: self.shared_li.clone(),
      matched: self.matched.as_ref().map(Rc::clone),
      stream_body: self.stream_body.as_ref().map(Rc::clone),
      expect_continue: self.expect_continue.as_ref().map(Rc::clone),
    }
  }
}

/// Returns a unit state handle cached per thread to avoid per-call allocations.
#[inline]
fn unit_state() -> Rc<()> {
  thread_local! {
    static UNIT_STATE: Rc<()> = Rc::new(());
  }
  UNIT_STATE.with(Rc::clone)
}
