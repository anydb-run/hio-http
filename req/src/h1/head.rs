//! Parsed response head and protocol version.

use core::fmt::{Debug, Formatter, Result as FmtResult};

use hio_buf::LocalBuf;
use hio_http1::{BodyMode, HeaderSpan, HeaderView, INLINE_SPAN_CNT};
use smallvec::SmallVec;

use super::{HeaderRef, scan::HeadMeta};

/// Protocol version of a parsed message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
  /// HTTP/1.0.
  Http10,
  /// HTTP/1.1.
  Http11,
}

/// Parsed response head that owns its backing bytes.
pub struct Head {
  /// Backing storage of every name and value.
  raw: LocalBuf,
  /// Protocol version.
  version: Version,
  /// Three-digit status code.
  status: u16,
  /// Whether the connection may carry another message.
  keep_alive: bool,
  /// Framing of the following body.
  body: BodyMode,
  /// Field spans into `raw`.
  span_li: SmallVec<[HeaderSpan; INLINE_SPAN_CNT]>,
}

impl Head {
  /// Builds a head from its backing bytes and a completed scan.
  pub(super) fn new(raw: LocalBuf, meta: HeadMeta) -> Self {
    Self {
      raw,
      version: meta.version,
      status: meta.status,
      keep_alive: meta.keep_alive,
      body: meta.body,
      span_li: meta.span_li,
    }
  }

  /// Backing bytes of the head.
  #[inline]
  pub fn raw(&self) -> &[u8] {
    self.raw.as_slice()
  }

  /// Protocol version.
  #[inline]
  pub const fn version(&self) -> Version {
    self.version
  }

  /// Three-digit status code.
  #[inline]
  pub const fn status(&self) -> u16 {
    self.status
  }

  /// Whether the connection may carry another message.
  #[inline]
  pub const fn keep_alive(&self) -> bool {
    self.keep_alive
  }

  /// Framing of the following body.
  #[inline]
  pub const fn body_mode(&self) -> BodyMode {
    self.body
  }

  /// Field spans in wire order.
  #[inline]
  pub(crate) fn header_span_li(&self) -> &[HeaderSpan] {
    &self.span_li
  }

  /// Number of fields in the head.
  #[inline]
  pub fn field_cnt(&self) -> usize {
    self.span_li.len()
  }

  /// Span-backed view of the parsed fields.
  #[inline]
  fn view(&self) -> HeaderView<'_> {
    // SAFETY: every span was produced by this head's scanner over `raw`, and
    // that scanner validated each name and value as UTF-8.
    unsafe { HeaderView::new(self.raw.as_slice(), &self.span_li) }
  }

  /// Borrowed views of every field in wire order.
  pub fn header_ref_li(&self) -> impl Iterator<Item = HeaderRef<'_>> + '_ {
    self
      .view()
      .field_li()
      .map(|(name, val)| HeaderRef { name, val })
  }

  /// First value of the field named `name`, compared case-insensitively.
  pub fn header(&self, name: &str) -> Option<&str> {
    self.view().header(name)
  }

  /// Every value of the field named `name`, compared case-insensitively.
  ///
  /// The field name and the head are borrowed with independent lifetimes; the
  /// iterator itself stays valid for the borrow of the head only, which the
  /// `'n: 's` bound keeps provable for the captured name.
  pub fn header_all<'s, 'n>(&'s self, name: &'n str) -> impl Iterator<Item = &'s str> + 's
  where
    'n: 's,
  {
    self.view().header_all(name)
  }
}

impl Debug for Head {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.debug_struct("Head")
      .field("version", &self.version)
      .field("status", &self.status)
      .field("keep_alive", &self.keep_alive)
      .field("body", &self.body)
      .field("header_cnt", &self.span_li.len())
      .finish()
  }
}
