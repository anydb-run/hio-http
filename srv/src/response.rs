//! Response model: status, header list and buffered or streaming body.

#[cfg(feature = "compress")]
use core::mem;
use std::{borrow::Cow, fs::File, rc::Rc};

use hio_buf::LocalBuf;
use itoa::Buffer;

#[cfg(feature = "compress")]
use crate::compress::RespCompress;
use crate::{
  body::{StreamBody, StreamDone},
  http::{HeaderLi, StatusCode},
};

/// Response body.
pub enum Body {
  /// No body follows.
  Empty,
  /// One owned in-memory body.
  Buf(LocalBuf),
  /// A chunked stream produced by a handler task.
  Stream(StreamBody),
  /// A byte range `[offset, offset + len)` backed by an opened file handle.
  File {
    /// Opened file handle shared with the response writer.
    file: Rc<File>,
    /// Starting byte offset within the file.
    offset: u64,
    /// Number of bytes to transmit.
    len: u64,
  },
}

/// HTTP response built by a handler or a middleware.
pub struct Response {
  /// Response status.
  status: StatusCode,
  /// Field list in insertion order; `Set-Cookie` may repeat.
  header_li: HeaderLi,
  /// Response body.
  body: Body,
  /// Explicit `Content-Length` advertised for a `HEAD` response without allocating a body.
  empty_len: Option<u64>,
  /// Whether the writer must leave the body uncompressed.
  no_compress: bool,
  /// Route-level compression policy that overrides `SrvCfg` for this response.
  #[cfg(feature = "compress")]
  compress: Option<RespCompress>,
}

impl Response {
  /// Builds an empty response with `status`.
  #[inline]
  pub fn new(status: StatusCode) -> Self {
    Self {
      status,
      header_li: HeaderLi::new(),
      body: Body::Empty,
      empty_len: None,
      no_compress: false,
      #[cfg(feature = "compress")]
      compress: None,
    }
  }

  /// Builds a `200 OK` response with an in-memory body.
  #[inline]
  pub fn ok(body: impl Into<LocalBuf>) -> Self {
    Self::new(StatusCode::OK).body(body.into())
  }

  /// Builds a response from text, copying it into the body buffer.
  #[inline]
  pub fn text(status: StatusCode, text: impl Into<String>) -> Self {
    Self::new(status).body(LocalBuf::from_vec(text.into().into_bytes()))
  }

  /// Builds a response from an owned byte vector.
  #[inline]
  pub fn from_vec(status: StatusCode, data: impl Into<Vec<u8>>) -> Self {
    Self::new(status).body(LocalBuf::from_vec(data.into()))
  }

  /// Replaces the body.
  #[inline]
  pub fn body(mut self, body: impl Into<LocalBuf>) -> Self {
    self.body = Body::Buf(body.into());
    self.empty_len = None;
    self
  }

  /// Drops any body and sets an explicit `Content-Length` for `HEAD` responses
  /// without allocating a dummy buffer or an empty [`StreamBody`].
  #[inline]
  pub fn without_body_content_length(mut self, len: u64) -> Self {
    self.body = Body::Empty;
    self.empty_len = Some(len);
    self
  }

  /// Builds a `200 OK` streaming response.
  #[inline]
  pub fn stream(body: StreamBody) -> Self {
    Self::new(StatusCode::OK).stream_body(body)
  }

  /// Builds a streaming response with an explicit status.
  #[inline]
  pub fn stream_with(status: StatusCode, body: StreamBody) -> Self {
    Self::new(status).stream_body(body)
  }

  /// Builds a `200 OK` streaming response whose head waits for
  /// [`crate::body::ChunkTx::write_head`].
  #[inline]
  pub fn stream_deferred(body: StreamBody) -> Self {
    Self::stream(body.deferred())
  }

  /// Replaces the body with a stream.
  #[inline]
  pub fn stream_body(mut self, body: StreamBody) -> Self {
    self.body = Body::Stream(body);
    self.empty_len = None;
    self
  }

  /// Builds a `200 OK` response streaming `[offset, offset + len)` from `file`.
  #[inline]
  pub fn file(file: impl Into<Rc<File>>, offset: u64, len: u64) -> Self {
    Self::new(StatusCode::OK).file_body(file, offset, len)
  }

  /// Replaces the body with a file range `[offset, offset + len)`.
  #[inline]
  pub fn file_body(mut self, file: impl Into<Rc<File>>, offset: u64, len: u64) -> Self {
    self.body = Body::File {
      file: file.into(),
      offset,
      len,
    };
    self.empty_len = None;
    self
  }

  /// Appends one header field.
  #[inline]
  pub fn header(
    mut self,
    name: impl Into<Cow<'static, str>>,
    val: impl Into<Cow<'static, str>>,
  ) -> Self {
    self.header_li.push((name.into(), val.into()));
    self
  }

  /// Appends one `Set-Cookie` field, keeping every earlier cookie.
  #[inline]
  pub fn set_cookie(self, val: impl Into<Cow<'static, str>>) -> Self {
    self.header("set-cookie", val)
  }

  /// Advertises HTTP/3 on `port` for one day.
  ///
  /// The value follows RFC 7838: `h3=":PORT"; ma=86400`. A reverse proxy that
  /// terminates QUIC on another port passes that port instead. A zero port is
  /// invalid, and a response that already carries an `alt-svc` field keeps it.
  #[inline]
  pub fn with_alt_svc(self, port: u16) -> Self {
    if port == 0 || self.has_alt_svc() {
      return self;
    }
    self.header("alt-svc", alt_svc_value(port))
  }

  /// Leaves the response body untouched by the compression pipeline.
  ///
  /// Use it for already-compressed payloads, for range responses or where
  /// compression would leak secrets across representations (BREACH).
  #[inline]
  pub const fn no_compress(mut self) -> Self {
    self.no_compress = true;
    self
  }

  /// Whether the response opted out of compression.
  #[cfg(feature = "compress")]
  #[inline]
  pub(crate) const fn is_no_compress(&self) -> bool {
    self.no_compress
  }

  /// Route-level compression policy that overrides the server configuration.
  #[cfg(feature = "compress")]
  #[inline]
  pub(crate) const fn compress_override(&self) -> Option<RespCompress> {
    self.compress
  }

  /// Replaces the route-level compression policy.
  #[cfg(feature = "compress")]
  #[inline]
  pub(crate) fn set_compress_override(mut self, comp: RespCompress) -> Self {
    self.compress = Some(comp);
    self
  }

  /// Mutable field list, so a layer can merge request-dependent fields.
  #[cfg(feature = "compress")]
  #[inline]
  pub(crate) fn header_li_mut(&mut self) -> &mut HeaderLi {
    &mut self.header_li
  }

  /// Replaces the response body.
  #[cfg(feature = "compress")]
  #[inline]
  pub(crate) fn set_body(&mut self, body: Body) {
    self.body = body;
    self.empty_len = None;
  }

  /// Takes the response body, leaving an empty one behind.
  #[cfg(feature = "compress")]
  #[inline]
  pub(crate) fn take_body(&mut self) -> Body {
    mem::replace(&mut self.body, Body::Empty)
  }

  /// Appends the pre-formatted server-wide `Alt-Svc` value unless the handler
  /// already supplied one.
  #[inline]
  pub(crate) fn with_alt_svc_value(self, value: &'static str) -> Self {
    if self.has_alt_svc() {
      return self;
    }
    self.header("alt-svc", value)
  }

  /// Whether the handler already set an `Alt-Svc` field.
  #[inline]
  fn has_alt_svc(&self) -> bool {
    self
      .header_li
      .iter()
      .any(|(name, _)| name.eq_ignore_ascii_case("alt-svc"))
  }

  /// Response status.
  #[inline]
  pub const fn status(&self) -> StatusCode {
    self.status
  }

  /// Replaces the status.
  #[inline]
  pub const fn with_status(mut self, status: StatusCode) -> Self {
    self.status = status;
    self
  }

  /// Whether the response carries a streaming body.
  #[inline]
  pub const fn is_stream(&self) -> bool {
    matches!(self.body, Body::Stream(_))
  }

  /// Byte length of an empty, buffered, or file body, or `None` for a stream.
  #[inline]
  pub fn body_len(&self) -> Option<u64> {
    match &self.body {
      Body::Empty => Some(self.empty_len.unwrap_or(0)),
      Body::Buf(buf) => Some(buf.len() as u64),
      Body::File { len, .. } => Some(*len),
      Body::Stream(_) => None,
    }
  }

  /// Registers a completion callback when the response carries a streaming body.
  ///
  /// Non-streaming responses ignore the callback.
  #[inline]
  pub fn on_stream_done(mut self, f: impl FnOnce(StreamDone) + 'static) -> Self {
    if let Body::Stream(body) = &mut self.body {
      body.set_on_done(self.status, f);
    }
    self
  }

  /// Splits the response into status, header list, body, compression flag and explicit empty length.
  #[inline]
  pub(crate) fn into_head_body_len(self) -> (StatusCode, HeaderLi, Body, bool, Option<u64>) {
    (
      self.status,
      self.header_li,
      self.body,
      self.no_compress,
      self.empty_len,
    )
  }
}

/// Value a handler may return as a response.
pub trait IntoResponse {
  /// Converts the value into a response.
  fn into_response(self) -> Response;
}

impl IntoResponse for Response {
  #[inline]
  fn into_response(self) -> Response {
    self
  }
}

impl IntoResponse for &'static str {
  #[inline]
  fn into_response(self) -> Response {
    Response::ok(self)
  }
}

impl IntoResponse for String {
  #[inline]
  fn into_response(self) -> Response {
    Response::text(StatusCode::OK, self)
  }
}

impl IntoResponse for Vec<u8> {
  #[inline]
  fn into_response(self) -> Response {
    Response::from_vec(StatusCode::OK, self)
  }
}

impl IntoResponse for StatusCode {
  #[inline]
  fn into_response(self) -> Response {
    Response::new(self)
  }
}

impl IntoResponse for () {
  #[inline]
  fn into_response(self) -> Response {
    Response::new(StatusCode::NO_CONTENT)
  }
}

/// `ma` lifetime of the advertised alternative service, in seconds.
pub const ALT_SVC_MAX_AGE: u32 = 86_400;

/// Builds the `Alt-Svc` value that advertises HTTP/3 on `port`.
#[inline]
pub(crate) fn alt_svc_value(port: u16) -> Cow<'static, str> {
  let mut port_buf = Buffer::new();
  let mut age_buf = Buffer::new();
  let mut value = String::with_capacity(32);
  value.push_str("h3=\":");
  value.push_str(port_buf.format(port));
  value.push_str("\"; ma=");
  value.push_str(age_buf.format(ALT_SVC_MAX_AGE));
  Cow::Owned(value)
}
