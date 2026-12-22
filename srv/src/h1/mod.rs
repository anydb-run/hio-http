//! HTTP/1.1 request framing: parser, connection window and body readers.

mod conn;
pub(crate) mod scan;

#[cfg(any(feature = "h2", feature = "h3"))]
use core::str::from_utf8;
use core::{
  fmt::{Debug, Formatter, Result as FmtResult},
  ops::Range,
};

use hio_buf::LocalBuf;
#[cfg(any(feature = "h2", feature = "h3"))]
use hio_buf::LocalBufMut;
pub(crate) use hio_http_base::grammar::DEFAULT_MAX_FIELD_CNT;
use hio_http_base::grammar::scheme_prefix_len;
#[cfg(any(feature = "h2", feature = "h3"))]
use hio_http_base::grammar::trim_ows;
pub(crate) use hio_http1::{BodyMode, DEFAULT_MAX_HEAD_LEN, H1Cfg};
use hio_http1::{HeaderSpan, HeaderView, INLINE_SPAN_CNT, Span};
use memchr::memchr;
use smallvec::SmallVec;

pub use self::conn::H1Conn;
use self::scan::{KNOWN_FIELD_CNT, known_field};
use crate::http::{Method, Version};

#[cfg(all(test, any(feature = "h2", feature = "h3")))]
#[path = "../../tests/unit/head_byte.rs"]
mod tests;

/// Parsed request head that owns its backing bytes.
///
/// Field names and values are views into `RequestHead::raw`, so a head costs
/// one read-window split and a small inline span list.
pub struct RequestHead {
  /// Backing storage of the start line and every field.
  raw: LocalBuf,
  /// Protocol version.
  version: Version,
  /// Parsed method.
  method: Method,
  /// Method span.
  method_span: Span,
  /// Request-target span.
  target: Span,
  /// Path span inside `raw`, query and scheme/authority excluded.
  path: Span,
  /// Query span inside `raw`, without the leading `?`.
  query: Span,
  /// Whether the connection may carry another request.
  keep_alive: bool,
  /// Framing of the following body.
  body: BodyMode,
  /// Field spans in wire order.
  field_li: SmallVec<[HeaderSpan; INLINE_SPAN_CNT]>,
  /// Index of the first occurrence of each known field.
  known: [Option<u32>; KNOWN_FIELD_CNT],
}

impl RequestHead {
  /// Builds a head from its backing bytes and a completed scan.
  pub(crate) fn new(raw: LocalBuf, meta: self::scan::HeadMeta) -> Self {
    let (path, query) = target_span_li(raw.as_slice(), meta.target);
    Self {
      raw,
      version: meta.version,
      method: meta.method,
      method_span: meta.method_span,
      target: meta.target,
      path,
      query,
      keep_alive: meta.keep_alive,
      body: meta.body,
      field_li: meta.field_li,
      known: meta.known,
    }
  }

  /// Span-backed view of the parsed fields.
  #[inline]
  fn view(&self) -> HeaderView<'_> {
    // SAFETY: every span was produced by this head's scanner over `raw`, and
    // that scanner validated each name and value as UTF-8.
    unsafe { HeaderView::new(self.raw.as_slice(), &self.field_li) }
  }

  /// Protocol version.
  #[inline]
  pub const fn version(&self) -> Version {
    self.version
  }

  /// Parsed method.
  #[inline]
  pub const fn method(&self) -> Method {
    self.method
  }

  /// Method token as it appeared on the wire.
  #[inline]
  pub fn method_str(&self) -> &str {
    self.view().text(self.method_span)
  }

  /// Full request target, query string included.
  #[inline]
  pub fn target(&self) -> &str {
    self.view().text(self.target)
  }

  /// Effective authority, including the optional port. An absolute request
  /// target or CONNECT authority takes precedence over the Host field.
  pub fn authority(&self) -> Option<&str> {
    let target = self.target();
    if !target.starts_with('/') {
      if self.method_str() == "CONNECT" {
        return Some(target);
      }
      let parts = target_parts(target.as_bytes());
      if parts.scheme_len != 0 {
        return target.get(parts.authority);
      }
    }
    self.header("host")
  }

  /// Request path without the query string.
  ///
  /// An absolute-form target keeps only the path after its authority, and the
  /// asterisk-form target of `OPTIONS *` stays `*`.
  #[inline]
  pub fn path(&self) -> &str {
    let path = self.view().text(self.path);
    if path.is_empty() {
      // An absolute-form target without a path denotes the root.
      "/"
    } else {
      path
    }
  }

  /// Query string without the leading `?`, or an empty string.
  #[inline]
  pub fn query(&self) -> &str {
    self.view().text(self.query)
  }

  /// Whether the connection may carry another request.
  #[inline]
  pub const fn keep_alive(&self) -> bool {
    self.keep_alive
  }

  /// Framing of the following body.
  #[inline]
  pub const fn body_mode(&self) -> BodyMode {
    self.body
  }

  /// First value of the field named `name`, compared case-insensitively.
  pub fn header(&self, name: &str) -> Option<&str> {
    let view = self.view();
    match known_field(name.as_bytes()) {
      Some((idx, _)) => self.known[idx]
        .and_then(|idx| view.field(idx))
        .map(|(_, val)| val),
      None => view.header(name),
    }
  }

  /// Every value of the field named `name`, compared case-insensitively.
  pub fn header_all<'s, 'n>(&'s self, name: &'n str) -> impl Iterator<Item = &'s str> + 's
  where
    'n: 's,
  {
    // A known field only starts at its recorded first occurrence: an absent one
    // yields an empty slice, so the miss costs no field comparison at all.
    let start = match known_field(name.as_bytes()) {
      Some((idx, _)) => match self.known[idx] {
        Some(first) => first as usize,
        None => self.field_li.len(),
      },
      None => 0,
    };
    // SAFETY: the suffix spans came from a scan of `raw` that validated them as
    // UTF-8, exactly like the full list the safe view uses.
    unsafe { HeaderView::new(self.raw.as_slice(), &self.field_li[start..]) }.header_all(name)
  }

  /// Name and trimmed value of every field, in wire order.
  ///
  /// Middleware that recognizes several names in one decision walks the head
  /// once here instead of scanning it once per name.
  #[inline]
  pub fn field_li<'s>(&'s self) -> impl Iterator<Item = (&'s str, &'s str)> + 's {
    self.view().field_li()
  }
}

/// Lays out the synthetic HTTP/1.1-shaped head that the router, middleware and
/// every accessor read.
///
/// The HTTP/2 and HTTP/3 layers already validated every pseudo-header and field
/// byte, so this builder only writes the bytes and records the spans directly:
/// the head is never scanned a second time.
#[cfg(any(feature = "h2", feature = "h3"))]
pub(crate) struct HeadBuild {
  /// Backing bytes of the head, header and payload in one block.
  raw: LocalBufMut,
  /// Method span.
  method: Span,
  /// Request-target span.
  target: Span,
  /// Field spans.
  field_li: SmallVec<[HeaderSpan; INLINE_SPAN_CNT]>,
  /// Index of the first occurrence of each known field.
  known: [Option<u32>; KNOWN_FIELD_CNT],
}

/// Bytes one synthetic field line adds around its name and trimmed value:
/// `": "` plus the trailing CRLF.
#[cfg(any(feature = "h2", feature = "h3"))]
pub(crate) const FIELD_LINE_OVERHEAD: usize = 4;

/// Capacity of a synthetic head: request line, every field line and a `host`
/// line synthesized from `:authority` when the peer sent none.
///
/// Reserving the `host` bytes whenever `authority` is present keeps the
/// reservation independent of whether the peer sent `host`, which the write
/// pass only learns while validating; the excess is one short line.
///
/// The span table is not part of this formula: a head with more than
/// `INLINE_SPAN_CNT` fields spills it once through `SmallVec`, independent of
/// the byte capacity reserved here.
#[cfg(all(test, any(feature = "h2", feature = "h3")))]
pub(crate) fn head_byte<'a>(
  method: &[u8],
  target: &[u8],
  authority: Option<&[u8]>,
  regular: impl Iterator<Item = (&'a [u8], &'a [u8])>,
) -> usize {
  let field_byte = regular
    .map(|(name, val)| name.len() + trim_ows(val).len() + FIELD_LINE_OVERHEAD)
    .sum::<usize>();
  head_byte_from_fields(method, target, authority, field_byte)
}

/// Capacity of a synthetic head whose regular fields already contributed
/// `field_byte` bytes.
///
/// Callers that validated each field in their own single pass (HTTP/2 and
/// HTTP/3, whose grammars already forbid surrounding OWS) accumulate the field
/// bytes there and reserve the buffer here, instead of walking the fields a
/// second time just to size it.
#[cfg(any(feature = "h2", feature = "h3"))]
pub(crate) fn head_byte_from_fields(
  method: &[u8],
  target: &[u8],
  authority: Option<&[u8]>,
  field_byte: usize,
) -> usize {
  method.len()
    + 1 // the space between the method and the target
    + target.len()
    + b" HTTP/2.0\r\n\r\n".len()
    + field_byte
    + authority.map_or(0, |a| a.len() + b"host: \r\n".len())
}

#[cfg(any(feature = "h2", feature = "h3"))]
impl HeadBuild {
  /// Starts the head with its request line in a buffer of `cap` bytes, the
  /// value [`head_byte`] returns for the same fields.
  pub(crate) fn new(method: &[u8], target: &[u8], cap: usize) -> Self {
    let mut raw = LocalBufMut::with_shared_cap(cap);
    raw.put_slice(method);
    let method = Span::new(0, raw.len()).expect("synthetic head fits u32");
    raw.put_u8(b' ');
    let target_start = raw.len();
    raw.put_slice(target);
    let target = Span::new(target_start, raw.len()).expect("synthetic head fits u32");
    raw.put_slice(b" HTTP/2.0\r\n");
    Self {
      raw,
      method,
      target,
      field_li: SmallVec::new(),
      known: [None; KNOWN_FIELD_CNT],
    }
  }

  /// Appends one regular field.
  ///
  /// The value span trims leading and trailing OWS, matching the HTTP/1.1
  /// scanner the builder replaces.
  pub(crate) fn push_field(&mut self, name: &[u8], val: &[u8]) {
    self.push_span(name, trim_ows(val));
  }

  /// Appends one regular field whose value is already OWS-free.
  ///
  /// The HTTP/2 and HTTP/3 grammars reject surrounding OWS before this point,
  /// so the write pass copies the bytes without trimming them again.
  pub(crate) fn push_clean_field(&mut self, name: &[u8], val: &[u8]) {
    self.push_span(name, val);
  }

  /// Appends one already-trimmed regular field.
  fn push_span(&mut self, name: &[u8], val: &[u8]) {
    debug_assert!(
      from_utf8(name).is_ok() && from_utf8(val).is_ok(),
      "synthetic head fields must be valid UTF-8"
    );
    let start = self.raw.len();
    self.raw.put_slice(name);
    let name_end = self.raw.len();
    self.raw.put_slice(b": ");
    let val_start = self.raw.len();
    self.raw.put_slice(val);
    let val_end = self.raw.len();
    self.raw.put_slice(b"\r\n");
    let span = HeaderSpan {
      name: Span::new(start, name_end).expect("synthetic head fits u32"),
      val: Span::new(val_start, val_end).expect("synthetic head fits u32"),
    };
    self.field_li.push(span);
    if let Some((idx, _)) = known_field(name)
      && self.known[idx].is_none()
    {
      // `field_li` accepted the span just above, so its index fits `u32`.
      self.known[idx] = Some((self.field_li.len() - 1) as u32);
    }
  }

  /// Completes the head with the blank line.
  ///
  /// When the peer sent no `host` field, `authority` is appended as one so every
  /// accessor sees a uniform head. The `known` slot does not depend on position.
  pub(crate) fn finish(
    mut self,
    authority: Option<&[u8]>,
    host_present: bool,
    version: Version,
    content_len: Option<u64>,
  ) -> RequestHead {
    if !host_present && let Some(authority) = authority {
      self.push_field(b"host", authority);
    }
    let Self {
      mut raw,
      method,
      target,
      field_li,
      known,
    } = self;
    raw.put_slice(b"\r\n");
    let body = match content_len {
      None | Some(0) => BodyMode::Empty,
      Some(len) => BodyMode::Length(len),
    };
    let meta = self::scan::HeadMeta {
      head_len: raw.len(),
      version,
      method: Method::from_bytes(method.of(&raw)),
      method_span: method,
      target,
      known,
      keep_alive: true,
      body,
      field_li,
    };
    RequestHead::new(raw.freeze(), meta)
  }
}

impl Clone for RequestHead {
  fn clone(&self) -> Self {
    Self {
      raw: self.raw.clone(),
      version: self.version,
      method: self.method,
      method_span: self.method_span,
      target: self.target,
      path: self.path,
      query: self.query,
      keep_alive: self.keep_alive,
      body: self.body,
      field_li: self.field_li.clone(),
      known: self.known,
    }
  }
}

impl Debug for RequestHead {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.debug_struct("RequestHead")
      .field("version", &self.version)
      .field("method", &self.method)
      .field("target", &self.target())
      .field("keep_alive", &self.keep_alive)
      .field("body", &self.body)
      .field("field_cnt", &self.field_li.len())
      .finish()
  }
}

/// Splits the target span into its path and query spans.
///
/// The query is separated before the authority is stripped, so
/// `http://example.com?a=/evil` yields `/` instead of treating the value of
/// `a` as a path. Both spans are resolved once when the head is built, so a
/// route lookup never re-parses the target.
fn target_span_li(raw: &[u8], target: Span) -> (Span, Span) {
  let bytes = target.of(raw);
  let base = target.start() as usize;
  let parts = target_parts(bytes);
  let path =
    Span::new(base + parts.path.start, base + parts.path.end).expect("synthetic head fits u32");
  let query =
    Span::new(base + parts.query.start, base + parts.query.end).expect("synthetic head fits u32");
  (path, query)
}

/// Byte ranges of one request target.
pub(super) struct TargetParts {
  /// Length of the `http://` or `https://` prefix, or zero for origin-form.
  pub(super) scheme_len: usize,
  /// Authority component, empty outside absolute-form.
  pub(super) authority: Range<usize>,
  /// Path component; an absolute-form target without a path yields an empty
  /// range, which [`RequestHead::path`] maps to `/`.
  pub(super) path: Range<usize>,
  /// Query component without the leading `?`, or an empty range.
  pub(super) query: Range<usize>,
}

/// Splits a request target into its scheme, authority, path and query ranges.
///
/// The query is split off first so a `?` inside the authority cannot hide a
/// path; an origin-form target has `scheme_len == 0` and an empty authority.
pub(super) fn target_parts(target: &[u8]) -> TargetParts {
  let query_at = memchr(b'?', target);
  let bare_end = query_at.unwrap_or(target.len());
  let bare = &target[..bare_end];
  let query = match query_at {
    Some(idx) => idx + 1..target.len(),
    None => bare_end..bare_end,
  };
  let scheme_len = scheme_prefix_len(bare).unwrap_or(0);
  let rest = &bare[scheme_len..];
  let (authority, path) = match memchr(b'/', rest) {
    Some(idx) => (scheme_len..scheme_len + idx, scheme_len + idx..bare_end),
    None if scheme_len != 0 => (scheme_len..bare_end, bare_end..bare_end),
    None => (0..0, 0..bare_end),
  };
  TargetParts {
    scheme_len,
    authority,
    path,
    query,
  }
}
