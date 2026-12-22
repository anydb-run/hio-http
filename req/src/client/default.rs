//! Thread-local default client and its type-erased request path.

use std::{
  borrow::Cow,
  cell::{LazyCell, RefCell},
  fmt::{Debug, Formatter, Result as FmtResult},
  future::Future,
  pin::Pin,
  rc::Rc,
};

use hio_buf::LocalBuf;
use hio_trait::Clock;

use super::{
  Client, ClientCore, ReqDriver,
  request::{
    Body, Builder, BuilderBody, BuilderState, HeaderPair, Method, StatusCode, build_request,
  },
};
use crate::{
  error::{ReqError, Result},
  h1::HeaderRef,
};

/// In-memory body of a default-client request.
#[doc(hidden)]
pub enum PlainBody {
  /// No body.
  Empty,
  /// In-memory body.
  Buf(LocalBuf),
}

impl BuilderBody for PlainBody {
  #[inline]
  fn empty() -> Self {
    Self::Empty
  }

  #[inline]
  fn from_local(buf: LocalBuf) -> Self {
    Self::Buf(buf)
  }

  #[inline]
  fn from_copy(src: &[u8]) -> Self {
    Self::Buf(LocalBuf::copy_from_slice(src))
  }
}

/// Erased send future of the thread-local default client.
type LocalSendFut = Pin<Box<dyn Future<Output = Result<DefaultResponse>> + 'static>>;

/// Slot holding the thread-local default client.
type DefaultClient = LazyCell<RefCell<Option<Rc<dyn LocalSend>>>>;

/// Type-erased send operation of the thread-local default client.
///
/// The erased path exists only for [`get`] and its siblings, where the concrete
/// driver is not part of the signature. The typed [`Client`] API never uses it.
trait LocalSend {
  /// Sends one plain request and collects its body.
  fn local_send(self: Rc<Self>, state: BuilderState<'static, PlainBody>) -> LocalSendFut;
}

impl<D: ReqDriver, C: Clock + 'static> LocalSend for ClientCore<D, C> {
  fn local_send(self: Rc<Self>, state: BuilderState<'static, PlainBody>) -> LocalSendFut {
    Box::pin(async move {
      let BuilderState {
        method,
        method_raw,
        url,
        header_li,
        body,
        timeout,
      } = state;
      let body = match body {
        PlainBody::Empty => Body::Empty,
        PlainBody::Buf(buf) => Body::Buf(buf),
      };
      let request = build_request(method, method_raw, url, header_li, body, timeout)?;
      let client = Client {
        core: Rc::clone(&self),
      };
      let resp = client.execute(request).await?;
      let status = resp.status();
      let header_li = resp.header_li_owned();
      let body = resp.into_buf().await?;
      Ok(DefaultResponse {
        status,
        header_li,
        body,
      })
    })
  }
}

thread_local! {
  /// Default client of the current thread, installed by
  /// [`install_default_client`]. `LazyCell` keeps an unused thread from
  /// allocating the slot until the first convenience call.
  static DEFAULT_CLIENT: DefaultClient = LazyCell::new(|| RefCell::new(None));
}

/// Installs `client` as the default client of the current thread.
pub fn install_default_client<D: ReqDriver, C: Clock + 'static>(client: Client<D, C>) {
  let sender: Rc<dyn LocalSend> = client.core;
  DEFAULT_CLIENT.with(|slot| {
    *slot.borrow_mut() = Some(sender);
  });
}

/// Clears the default client of the current thread.
pub fn clear_default_client() {
  DEFAULT_CLIENT.with(|slot| {
    slot.borrow_mut().take();
  });
}

/// Returns the installed default sender.
fn default_sender() -> Result<Rc<dyn LocalSend>> {
  DEFAULT_CLIENT.with(|slot| {
    slot
      .borrow()
      .as_ref()
      .map(Rc::clone)
      .ok_or(ReqError::NoDefaultClient)
  })
}

/// Builder of one default-client request.
pub type DefaultRequestBuilder = Builder<'static, (), PlainBody>;

impl Builder<'static, (), PlainBody> {
  /// Sends the request through the thread-local default client.
  ///
  /// # Errors
  ///
  /// Returns [`ReqError::NoDefaultClient`] before
  /// [`install_default_client`] ran, and every transport or protocol failure.
  pub async fn send(self) -> Result<DefaultResponse> {
    let sender = default_sender()?;
    sender.local_send(self.state).await
  }
}

impl Debug for DefaultResponse {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.debug_struct("DefaultResponse")
      .field("status", &self.status)
      .field("header_cnt", &self.header_li.len())
      .field("body_len", &self.body.len())
      .finish()
  }
}

/// Response of a default-client request.
pub struct DefaultResponse {
  /// Status code.
  status: StatusCode,
  /// Response fields.
  header_li: Vec<HeaderPair<'static>>,
  /// Collected body.
  body: LocalBuf,
}

impl DefaultResponse {
  /// Response status.
  #[inline]
  pub const fn status(&self) -> StatusCode {
    self.status
  }

  /// First value of the field named `name`, compared case-insensitively.
  pub fn header(&self, name: &str) -> Option<&str> {
    self
      .header_li
      .iter()
      .find(|pair| pair.name.eq_ignore_ascii_case(name))
      .map(|pair| pair.val.as_ref())
  }

  /// Every field in wire order.
  pub fn header_li(&self) -> impl Iterator<Item = HeaderRef<'_>> + '_ {
    self.header_li.iter().map(|pair| HeaderRef {
      name: &pair.name,
      val: &pair.val,
    })
  }

  /// Returns the collected body.
  ///
  /// The convenience path already owns the whole body, so unlike the streaming
  /// [`Response::into_buf`](super::Response::into_buf) this returns it without
  /// an await. A caller that needs one shape for both can wrap the call in an
  /// immediately-ready async block.
  #[inline]
  pub fn into_buf(self) -> LocalBuf {
    self.body
  }

  /// Decodes the collected body as JSON.
  ///
  /// The body is already in memory, so this is synchronous, unlike the streaming
  /// [`Response::json`](super::Response::json).
  ///
  /// # Errors
  ///
  /// Returns a `sonic-rs` decoding failure.
  #[cfg(feature = "json")]
  pub fn json<T>(self) -> Result<T>
  where
    T: for<'de> sonic_rs::Deserialize<'de>,
  {
    Ok(sonic_rs::from_slice(self.body.as_slice())?)
  }
}

method_fn! {
  /// Starts a `GET` request on the thread-local default client.
  default get = Get;
  /// Starts a `POST` request on the thread-local default client.
  default post = Post;
  /// Starts a `PUT` request on the thread-local default client.
  default put = Put;
  /// Starts a `DELETE` request on the thread-local default client.
  default delete = Delete;
  /// Starts a `HEAD` request on the thread-local default client.
  default head = Head;
  /// Starts a `PATCH` request on the thread-local default client.
  default patch = Patch;
  /// Starts an `OPTIONS` request on the thread-local default client.
  default options = Options;
}

/// Starts a request with an explicit method on the thread-local default client.
pub fn request(method: Method, url: impl Into<Box<str>>) -> DefaultRequestBuilder {
  Builder::start((), method, Cow::Owned(url.into().into()))
}
