//! Request model, URL resolution and the shared request builder.

use std::{
  borrow::Cow,
  fmt::{Debug, Formatter, Result as FmtResult},
  time::Duration,
};

use hio_buf::{LocalBuf, LocalBufMut};
use hio_exec::SystemClock;
use hio_fs::File;
use hio_http_base::grammar::{h2_field_str_err, is_token};
use hio_trait::{Clock, IoBuf};
use smallvec::SmallVec;

use super::{Client, ReqDriver, Response};
use crate::{
  auth::{SmolAuth, parse_url},
  error::{ReqError, Result},
  h1::{HeadSpec, HeaderRef},
  h2::H2Stream,
  mid::{HeaderTarget, Mid, Next, RetryReq},
};

/// Bytes requested from a file per HTTP/2 upload chunk.
pub(super) const H2_FILE_CHUNK: u64 = 16 * 1024;

/// Header fields kept inline by an HTTP/2 request head.
///
/// Four pseudo-fields plus a typical application header set fit here, so a
/// request that stays under the bound allocates no vector.
const H2_HEAD_FIELD_INLINE: usize = 16;

/// Request fields kept inline by the builder and the request.
///
/// A literal URL with a typical application field set stays under the bound, so
/// assembling such a request never touches the allocator.
pub(super) const HEADER_INLINE_CNT: usize = 8;

/// Text of a regular field that fails the HTTP/2 field grammar.
const TXT_BAD_FIELD: &str = "invalid request field";

/// Request fields stored inline up to [`HEADER_INLINE_CNT`].
pub(super) type HeaderLi<'a> = SmallVec<[HeaderPair<'a>; HEADER_INLINE_CNT]>;

pub(crate) use hio_http_base::vocab::{Method, StatusCode};

/// Method variant paired with the exact wire token of an extension method.
///
/// The second element is `Some` only when the first is [`Method::Other`].
pub type MethodSpec = (Method, Option<Box<str>>);

/// Builds a method from an RFC 9110 token, keeping the exact wire spelling of
/// a token outside the named set.
///
/// Method tokens are case-sensitive (RFC 9110 section 9.1), so a lowercase
/// spelling is rejected instead of silently rewritten to upper case.
///
/// # Errors
///
/// Returns [`ReqError::InvalidMethod`] for an empty, non-token, lowercase or
/// `CONNECT` spelling.
pub fn custom_method(name: &str) -> Result<MethodSpec> {
  let method = Method::from_bytes(name.as_bytes());
  if method != Method::Other {
    return Ok((method, None));
  }
  // HTTP/2 has no CONNECT support here: the request builder always adds
  // `:scheme` and `:path`, which a CONNECT request must omit.
  if name == "CONNECT"
    || !is_token(name.as_bytes())
    || name.bytes().any(|byte| byte.is_ascii_lowercase())
  {
    return Err(ReqError::InvalidMethod);
  }
  Ok((Method::Other, Some(name.into())))
}

/// One header field, borrowed from the caller when possible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderPair<'a> {
  /// Field name, stored lower case so HTTP/2 never has to rewrite it.
  pub name: Cow<'a, str>,
  /// Field value.
  pub val: Cow<'a, str>,
}

impl<'a> HeaderPair<'a> {
  /// Builds a field and lowercases its name.
  pub fn new(name: impl Into<Cow<'a, str>>, val: impl Into<Cow<'a, str>>) -> Self {
    let name = name.into();
    let lowered = if name.as_bytes().iter().any(u8::is_ascii_uppercase) {
      Cow::Owned(name.as_ref().to_ascii_lowercase())
    } else {
      name
    };
    Self {
      name: lowered,
      val: val.into(),
    }
  }

  /// Builds a field that owns both strings.
  pub fn owned(name: impl Into<String>, val: impl Into<String>) -> Self {
    Self::new(Cow::Owned(name.into()), Cow::Owned(val.into()))
  }
}

/// Request body.
pub enum Body<D: ReqDriver> {
  /// No body follows.
  Empty,
  /// Owned in-memory body.
  Buf(LocalBuf),
  /// A range of an open file, sent with `send-file` when the transport allows.
  File {
    /// Open file.
    file: File<D>,
    /// First byte of the range.
    offset: u64,
    /// Byte count of the range.
    len: u64,
  },
}

impl<D: ReqDriver> Body<D> {
  /// Body length when a `Content-Length` field applies.
  ///
  /// The empty variant sends no framing field at all; an in-memory body of zero
  /// bytes still reports `Some(0)` so an empty `POST` carries `Content-Length: 0`.
  #[inline]
  pub fn len(&self) -> Option<u64> {
    match self {
      Self::Empty => None,
      Self::Buf(buf) => Some(buf.len() as u64),
      Self::File { len, .. } => Some(*len),
    }
  }

  /// Whether no body byte follows.
  #[inline]
  pub fn is_empty(&self) -> bool {
    matches!(self, Self::Empty)
  }

  /// Independent copy for a replay.
  fn try_clone(&self) -> Option<Self> {
    match self {
      Self::Empty => Some(Self::Empty),
      Self::Buf(buf) => Some(Self::Buf(buf.clone())),
      Self::File { .. } => None,
    }
  }
}

impl<D: ReqDriver> Debug for Body<D> {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    match self {
      Self::Empty => f.write_str("Empty"),
      Self::Buf(buf) => f.debug_tuple("Buf").field(&buf.len()).finish(),
      Self::File { offset, len, .. } => f
        .debug_struct("File")
        .field("offset", offset)
        .field("len", len)
        .finish(),
    }
  }
}

/// ALPN preference of one client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AlpnPolicy {
  /// Offer and accept only HTTP/1.1.
  Http1Only,
  /// Offer `h2` and `http/1.1` and dispatch on the negotiated protocol.
  #[default]
  Auto,
  /// Use HTTP/2 without negotiation: prior knowledge on plaintext, `h2` only
  /// over TLS.
  H2PriorKnowledge,
}

/// Per-request timeout overrides.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct ReqTimeout {
  /// Overall request deadline up to response headers.
  pub(super) total: Option<Duration>,
  /// Per-read idle timeout across TLS handshake, response headers and body chunks.
  pub(super) read: Option<Duration>,
}

/// One HTTP request ready to be sent.
pub struct Request<'a, D: ReqDriver> {
  /// Request method.
  pub(super) method: Method,
  /// Exact wire token when `method` is [`Method::Other`].
  pub(super) method_raw: Option<Box<str>>,
  /// Target authority.
  pub(super) auth: SmolAuth,
  /// Origin-form request target with a leading `/`.
  pub(super) target: Cow<'a, str>,
  /// User and default fields.
  pub(super) header_li: HeaderLi<'a>,
  /// Request body.
  pub(super) body: Body<D>,
  /// Per-request timeout overrides.
  pub(super) timeout: ReqTimeout,
}

impl<'a, D: ReqDriver> Request<'a, D> {
  /// Request method.
  #[inline]
  pub const fn method(&self) -> &Method {
    &self.method
  }

  /// Wire spelling of the request method.
  ///
  /// An unknown method keeps the token the caller supplied; a named method
  /// returns its canonical spelling.
  #[inline]
  pub fn method_str(&self) -> &str {
    self
      .method_raw
      .as_deref()
      .unwrap_or_else(|| self.method.as_str())
  }

  /// Request authority.
  #[inline]
  pub const fn auth(&self) -> &SmolAuth {
    &self.auth
  }

  /// Origin-form target.
  #[inline]
  pub fn target(&self) -> &str {
    &self.target
  }

  /// Whether the method is idempotent.
  #[inline]
  pub const fn is_idempotent(&self) -> bool {
    self.method.is_idempotent()
  }

  /// Independent copy when the body can be replayed.
  pub(super) fn try_clone(&self) -> Option<Self> {
    Some(Self {
      method: self.method,
      method_raw: self.method_raw.clone(),
      auth: self.auth.clone(),
      target: self.target.clone(),
      header_li: self.header_li.clone(),
      body: self.body.try_clone()?,
      timeout: self.timeout,
    })
  }
}

impl<D: ReqDriver> RetryReq for Request<'_, D> {
  #[inline]
  fn is_idempotent(&self) -> bool {
    self.method.is_idempotent()
  }

  #[inline]
  fn retry_clone(&self) -> Option<Self> {
    self.try_clone()
  }
}

impl<D: ReqDriver> HeaderTarget for Request<'_, D> {
  fn has_header(&self, name: &str) -> bool {
    self
      .header_li
      .iter()
      .any(|pair| pair.name.eq_ignore_ascii_case(name))
  }

  fn put_header(&mut self, name: &str, val: &str) {
    self.header_li.push(HeaderPair::owned(name, val));
  }
}

/// Body storage of one request builder.
#[doc(hidden)]
pub trait BuilderBody: Sized {
  /// No body.
  fn empty() -> Self;
  /// Adopts an owned in-memory body without a copy.
  fn from_local(buf: LocalBuf) -> Self;
  /// Copies the visible prefix of `src` into a new in-memory body.
  fn from_copy(src: &[u8]) -> Self;
}

impl<D: ReqDriver> BuilderBody for Body<D> {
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

/// Fields of one request builder, shared by both builder flavours.
pub(super) struct BuilderState<'a, B> {
  /// Request method.
  pub(super) method: Method,
  /// Exact wire token when `method` is [`Method::Other`].
  pub(super) method_raw: Option<Box<str>>,
  /// Absolute URL.
  pub(super) url: Cow<'a, str>,
  /// User fields.
  pub(super) header_li: HeaderLi<'a>,
  /// Request body.
  pub(super) body: B,
  /// Per-request timeout overrides.
  pub(super) timeout: ReqTimeout,
}

/// Builder returned by the client and default-client request constructors.
///
/// `H` is the handle the request is sent through: a borrowed [`Client`] for the
/// typed builder, `()` for the thread-local default client. The field methods
/// live here once, so both flavours share one implementation.
#[doc(hidden)]
pub struct Builder<'a, H, B> {
  /// Client handle, or `()` for the thread-local sender.
  pub(super) handle: H,
  /// Request fields.
  pub(super) state: BuilderState<'a, B>,
}

impl<'a, H, B: BuilderBody> Builder<'a, H, B> {
  /// Starts a builder over `handle`.
  pub(super) fn start(handle: H, method: Method, url: impl Into<Cow<'a, str>>) -> Self {
    Self {
      handle,
      state: BuilderState {
        method,
        method_raw: None,
        url: url.into(),
        header_li: HeaderLi::new(),
        body: B::empty(),
        timeout: ReqTimeout::default(),
      },
    }
  }

  /// Appends one field.
  pub fn header(mut self, name: impl Into<Cow<'a, str>>, val: impl Into<Cow<'a, str>>) -> Self {
    self.state.header_li.push(HeaderPair::new(name, val));
    self
  }

  /// Replaces the method with an RFC 9110 token, including one outside the
  /// named set.
  ///
  /// # Errors
  ///
  /// Returns [`ReqError::InvalidMethod`] for an empty, non-token, lowercase or
  /// `CONNECT` spelling.
  pub fn method(mut self, name: &str) -> Result<Self> {
    let (method, method_raw) = custom_method(name)?;
    self.state.method = method;
    self.state.method_raw = method_raw;
    Ok(self)
  }

  /// Sets an in-memory body by copying the visible prefix of `buf`.
  pub fn body_buf(mut self, buf: impl IoBuf) -> Self {
    self.state.body = B::from_copy(buf.as_init());
    self
  }

  /// Sets an in-memory body without a copy.
  pub fn body_local(mut self, buf: LocalBuf) -> Self {
    self.state.body = B::from_local(buf);
    self
  }

  /// Sets the per-request deadline.
  pub fn timeout(mut self, timeout: Duration) -> Self {
    self.state.timeout.total = Some(timeout);
    self
  }

  /// Sets the per-request idle timeout for TLS handshakes, response headers and
  /// body chunks.
  pub fn read_timeout(mut self, timeout: Duration) -> Self {
    self.state.timeout.read = Some(timeout);
    self
  }

  /// Serializes `val` into a JSON body.
  ///
  /// # Errors
  ///
  /// Forwards a `sonic-rs` encoding failure.
  #[cfg(feature = "json")]
  pub fn json_body<T: sonic_rs::Serialize>(mut self, val: &T) -> Result<Self> {
    // `LocalBuf` adopts the encoder vector instead of copying it a second time.
    self.state.body = B::from_local(LocalBuf::from_vec(sonic_rs::to_vec(val)?));
    self.state.header_li.push(HeaderPair::new(
      "content-type",
      "application/json; charset=utf-8",
    ));
    Ok(self)
  }
}

impl<'a, D: ReqDriver> BuilderState<'a, Body<D>> {
  /// Resolves the URL and assembles one request.
  pub(super) fn into_request(self) -> Result<Request<'a, D>> {
    let Self {
      method,
      method_raw,
      url,
      header_li,
      body,
      timeout,
    } = self;
    build_request(method, method_raw, url, header_li, body, timeout)
  }
}

/// Typed request builder of one [`Client`].
pub type RequestBuilder<'a, D, C = SystemClock> = Builder<'a, &'a Client<D, C>, Body<D>>;

impl<'a, D: ReqDriver, C: Clock + 'static> Builder<'a, &'a Client<D, C>, Body<D>> {
  /// Sets a file range as the body.
  pub fn body_file(mut self, file: File<D>, offset: u64, len: u64) -> Self {
    self.state.body = Body::File { file, offset, len };
    self
  }

  /// Sends the request through the client pipeline.
  ///
  /// # Errors
  ///
  /// Returns URL, transport, protocol, TLS and timeout failures.
  pub async fn send(self) -> Result<Response<D, C>> {
    let Builder { handle, state } = self;
    handle.execute(state.into_request()?).await
  }

  /// Sends the request through one extra [`Mid`] middleware.
  ///
  /// The middleware wraps the concrete [`Client::execute`] service, so the
  /// chain stays monomorphic.
  ///
  /// # Errors
  ///
  /// Returns URL, transport, protocol, TLS and timeout failures, plus whatever
  /// the middleware reports.
  pub async fn send_with<M>(self, mid: M) -> Result<Response<D, C>>
  where
    M: Mid<Request<'a, D>, Response<D, C>>,
  {
    let Builder { handle, state } = self;
    let request = state.into_request()?;
    let svc = async move |req: Request<'a, D>| handle.execute(req).await;
    mid.run(request, Next::new(&svc)).await
  }

  /// Resolves the URL into a sendable request.
  ///
  /// # Errors
  ///
  /// Returns [`ReqError::InvalidUrl`] for a malformed URL.
  pub fn into_request(self) -> Result<Request<'a, D>> {
    self.state.into_request()
  }
}

/// Name of the content-coding preference field.
const ACCEPT_ENCODING: &str = "accept-encoding";

/// Name of the range field; a ranged request never negotiates a coding because
/// the server answers it with a byte range of the identity representation.
#[cfg(feature = "compress")]
const RANGE: &str = "range";

/// The automatic content-coding field value, or `None` when the build has no
/// codec or the caller already chose a field.
pub(super) fn auto_accept_encoding<D: ReqDriver>(req: &Request<'_, D>) -> Option<&'static str> {
  #[cfg(feature = "compress")]
  {
    let explicit = req.header_li.iter().any(|pair| {
      pair.name.eq_ignore_ascii_case(ACCEPT_ENCODING) || pair.name.eq_ignore_ascii_case(RANGE)
    });
    if req.method == Method::Head || explicit {
      return None;
    }
    let value = hio_compress::default_accept_encoding();
    (!value.is_empty()).then_some(value)
  }
  #[cfg(not(feature = "compress"))]
  {
    let _ = req;
    None
  }
}

/// Whether automatic response decoding applies to `req`.
#[cfg(feature = "compress")]
pub(super) fn auto_decode<D: ReqDriver>(req: &Request<'_, D>) -> bool {
  req.method != Method::Head
    && !req
      .header_li
      .iter()
      .any(|pair| pair.name.eq_ignore_ascii_case(RANGE))
}

/// Parses `url` and assembles one request.
pub(super) fn build_request<'a, D: ReqDriver>(
  method: Method,
  method_raw: Option<Box<str>>,
  url: Cow<'a, str>,
  header_li: HeaderLi<'a>,
  body: Body<D>,
  timeout: ReqTimeout,
) -> Result<Request<'a, D>> {
  let (auth, target) = match url {
    Cow::Borrowed(raw) => {
      let (auth, target) = parse_url(raw)?;
      (auth, origin_target(target))
    }
    Cow::Owned(raw) => {
      let (auth, target) = parse_url(&raw)?;
      (auth, Cow::Owned(origin_target(target).into_owned()))
    }
  };
  Ok(Request {
    method,
    method_raw,
    auth,
    target,
    header_li,
    body,
    timeout,
  })
}

/// Extracts the borrowed head specification of one HTTP/1.1 request.
///
/// Returning a borrowed spec instead of a serialized buffer avoids a heap allocation
/// and per-request authority string formatting on every exchange.
pub(super) fn h1_head_spec<'r, D: ReqDriver>(
  req: &'r Request<'_, D>,
  auto_accept: Option<&'r str>,
) -> HeadSpec<'r, impl Iterator<Item = (&'r str, &'r str)>> {
  let has_host = req
    .header_li
    .iter()
    .any(|pair| pair.name.eq_ignore_ascii_case("host"));
  let host = (!has_host).then(|| {
    let port = (req.auth.port() != req.auth.scheme().default_port()).then_some(req.auth.port());
    (req.auth.host(), port)
  });
  let content_len = req.body.len();
  let field_li = req
    .header_li
    .iter()
    .filter_map(|pair| {
      if pair.name.eq_ignore_ascii_case("content-length")
        || pair.name.eq_ignore_ascii_case("transfer-encoding")
      {
        None
      } else {
        Some((pair.name.as_ref(), pair.val.as_ref()))
      }
    })
    .chain(auto_accept.map(|val| (ACCEPT_ENCODING, val)));
  HeadSpec {
    method: req.method_str(),
    target: req.target(),
    host,
    content_len,
    header_li: field_li,
  }
}

/// Whether a request carries `Connection: close`.
///
/// The field is forwarded as the caller wrote it, so the connection cannot be
/// reused by the server even though the response head never mentions it.
pub(super) fn h1_close_requested<D: ReqDriver>(req: &Request<'_, D>) -> bool {
  req.header_li.iter().any(|pair| {
    pair.name.eq_ignore_ascii_case("connection")
      && pair
        .val
        .split(',')
        .any(|token| token.trim().eq_ignore_ascii_case("close"))
  })
}

/// Whether an HTTP/2 request omits `name` or the given `te` value.
///
/// RFC 9113 section 8.2.2 keeps `te` only when it names `trailers`, which is the
/// one transfer coding HTTP/2 carries as an ordinary field. Every other value
/// is connection-specific, like the fields that never reach the wire at all;
/// `host` is replaced by the `:authority` pseudo-header.
///
/// [`HeaderPair::new`] stores every name lower case, so the hop-field match is
/// the exact spelling instead of five case-insensitive compares.
#[inline]
pub(super) fn h2_skip_field(name: &str, val: &str) -> bool {
  match name {
    "host" | "content-length" => true,
    "te" => !val.eq_ignore_ascii_case("trailers"),
    "connection" | "keep-alive" | "proxy-connection" | "transfer-encoding" | "upgrade" => true,
    _ => false,
  }
}

/// Uploads a file range over one HTTP/2 stream.
pub(super) async fn send_file_h2<D: ReqDriver>(
  file: &File<D>,
  stream: &mut H2Stream,
  offset: u64,
  len: u64,
) -> Result<()> {
  let end = offset.saturating_add(len);
  let mut pos = offset;
  while pos < end {
    let want = (end - pos).min(H2_FILE_CHUNK);
    let want = want as usize;
    let buf = LocalBufMut::with_shared_cap(want);
    let (res, buf) = file.read_at(buf, pos).await;
    let got = res?;
    if got == 0 {
      return Err(ReqError::UnexpectedEof);
    }
    pos += got as u64;
    let last = pos >= end;
    stream.send_data(buf.freeze(), last).await?;
  }
  if len == 0 {
    stream.send_data(LocalBuf::new(), true).await?;
  }
  Ok(())
}

/// Normalizes a parsed target into an origin-form path.
///
/// A target that already starts with `/` is borrowed unchanged, so the common
/// case copies nothing.
pub(super) fn origin_target(target: &str) -> Cow<'_, str> {
  if target.is_empty() {
    Cow::Borrowed("/")
  } else if target.starts_with('/') {
    Cow::Borrowed(target)
  } else {
    let mut out = String::with_capacity(target.len() + 1);
    out.push('/');
    out.push_str(target);
    Cow::Owned(out)
  }
}

/// Request head fields used by the HTTP/2 exchange.
///
/// The four pseudo-fields plus a typical header set fit the inline capacity, so
/// a request allocates no vector here. The slices borrow `req` and the caller's
/// authority text for the duration of the synchronous encode. Each kept field
/// is filtered and validated in the same pass, before any byte is encoded.
///
/// # Errors
///
/// Returns [`ReqError::InvalidHeader`] when a kept field fails the HTTP/2 field
/// grammar.
pub(super) fn h2_head_field_li<'r, D: ReqDriver>(
  req: &'r Request<'_, D>,
  authority: &'r str,
  auto_accept: Option<&'r str>,
) -> Result<SmallVec<[HeaderRef<'r>; H2_HEAD_FIELD_INLINE]>> {
  let mut header_li: SmallVec<[HeaderRef<'r>; H2_HEAD_FIELD_INLINE]> = SmallVec::new();
  header_li.push(HeaderRef {
    name: ":method",
    val: req.method_str(),
  });
  header_li.push(HeaderRef {
    name: ":scheme",
    val: req.auth.scheme().as_str(),
  });
  header_li.push(HeaderRef {
    name: ":authority",
    val: authority,
  });
  header_li.push(HeaderRef {
    name: ":path",
    val: req.target(),
  });
  for pair in &req.header_li {
    if h2_skip_field(&pair.name, &pair.val) {
      continue;
    }
    if h2_field_str_err(&pair.name, &pair.val).is_some() {
      return Err(ReqError::InvalidHeader(TXT_BAD_FIELD));
    }
    header_li.push(HeaderRef {
      name: &pair.name,
      val: &pair.val,
    });
  }
  if let Some(val) = auto_accept {
    header_li.push(HeaderRef {
      name: ACCEPT_ENCODING,
      val,
    });
  }
  Ok(header_li)
}
