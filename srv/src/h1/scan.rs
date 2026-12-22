//! Single-pass HTTP/1.1 request-head scanner.
//!
//! The scanner consumes one complete line per iteration, so a head that arrives
//! across several reads is visited once instead of once per read. Field names
//! and values stay as byte spans into the head buffer; no name or value is
//! copied into a `String`. The byte grammar and span types come from
//! `hio_http1`, shared with the client.

use core::mem;

use hio_http_base::grammar::{has_bad_ctl, is_token, valid_authority, valid_path};
use hio_http1::{
  BodyMode, ContentLenPolicy, Framing, FramingErr, HeadLine, HeaderSpan, INLINE_SPAN_CNT, Span,
  TXT_BARE_LF, field_split,
  text::{
    TXT_BAD_CL, TXT_BAD_CONNECTION, TXT_BAD_TARGET, TXT_BAD_TE, TXT_CL_AND_TE, TXT_DUP_CHUNKED,
    TXT_TE_CODING,
  },
};
use memchr::memchr;
use smallvec::SmallVec;

use crate::{
  error::{Result, SrvError},
  http::{Method, Version},
};

#[cfg(test)]
#[path = "../../tests/unit/known_field.rs"]
mod tests;

/// Slot of the `host` field.
pub(crate) const HOST: usize = 0;
/// Slot of the `cookie` field.
pub(crate) const COOKIE: usize = 1;
/// Slot of the `origin` field.
pub(crate) const ORIGIN: usize = 2;
/// Slot of the `expect` field.
pub(crate) const EXPECT: usize = 3;
/// Slot of the `content-length` field.
pub(crate) const CONTENT_LEN: usize = 4;
/// Slot of the `connection` field.
pub(crate) const CONNECTION: usize = 5;
/// Slot of the `transfer-encoding` field.
pub(crate) const TRANSFER_ENCODING: usize = 6;
/// Slot of the `accept-encoding` field.
pub(crate) const ACCEPT_ENCODING: usize = 7;
/// Slot of the `content-encoding` field.
pub(crate) const CONTENT_ENCODING: usize = 8;

/// Number of known-field slots.
pub(crate) const KNOWN_FIELD_CNT: usize = 9;

/// Semantic class of a known request field.
#[derive(Clone, Copy)]
pub(crate) enum Known {
  /// `content-length`, which sets the body length.
  ContentLen,
  /// `transfer-encoding`, which selects chunked framing.
  TransferEncoding,
  /// `connection`, which controls keep-alive.
  Connection,
  /// `host`, which must appear exactly once.
  Host,
  /// A middleware field with no framing meaning.
  Other,
}

/// Slot and semantic class of one known request field.
///
/// A single length dispatch yields both values, so a field is compared once
/// instead of once per lookup table.
#[inline]
pub(crate) fn known_field(name: &[u8]) -> Option<(usize, Known)> {
  Some(match name.len() {
    4 if name.eq_ignore_ascii_case(b"host") => (HOST, Known::Host),
    6 if name.eq_ignore_ascii_case(b"cookie") => (COOKIE, Known::Other),
    6 if name.eq_ignore_ascii_case(b"origin") => (ORIGIN, Known::Other),
    6 if name.eq_ignore_ascii_case(b"expect") => (EXPECT, Known::Other),
    10 if name.eq_ignore_ascii_case(b"connection") => (CONNECTION, Known::Connection),
    14 if name.eq_ignore_ascii_case(b"content-length") => (CONTENT_LEN, Known::ContentLen),
    15 if name.eq_ignore_ascii_case(b"accept-encoding") => (ACCEPT_ENCODING, Known::Other),
    16 if name.eq_ignore_ascii_case(b"content-encoding") => (CONTENT_ENCODING, Known::Other),
    17 if name.eq_ignore_ascii_case(b"transfer-encoding") => {
      (TRANSFER_ENCODING, Known::TransferEncoding)
    }
    _ => return None,
  })
}

/// Text of a control byte in the request line.
const TXT_BAD_START: &str = "control byte in the request line";
/// Text of a malformed request line.
const TXT_BAD_REQUEST_LINE: &str = "malformed request line";
/// Text of an invalid method token.
const TXT_BAD_METHOD: &str = "invalid method token";
/// Text of an unsupported HTTP version.
const TXT_BAD_VERSION: &str = "unsupported HTTP version";
/// Text of a duplicate Host field.
const TXT_DUP_HOST: &str = "duplicate Host field";
/// Text of an empty Host field.
const TXT_EMPTY_HOST: &str = "empty Host field";
/// Text of a duplicate Content-Length.
const TXT_DUP_CL: &str = "duplicate Content-Length";
/// Text of a missing Host field.
const TXT_MISSING_HOST: &str = "missing Host field";
/// Text of Transfer-Encoding on an HTTP/1.0 request.
const TXT_TE_HTTP10: &str = "Transfer-Encoding requires HTTP/1.1";

/// Completed result of one request-head scan.
pub(crate) struct HeadMeta {
  /// Bytes of the head, blank line included.
  pub(crate) head_len: usize,
  /// Protocol version.
  pub(crate) version: Version,
  /// Parsed method.
  pub(crate) method: Method,
  /// Method span.
  pub(crate) method_span: Span,
  /// Request-target span.
  pub(crate) target: Span,
  /// Index of the first occurrence of each known field, indexed by
  /// [`KNOWN_FIELD_CNT`].
  pub(crate) known: [Option<u32>; KNOWN_FIELD_CNT],
  /// Whether the connection may carry another request.
  pub(crate) keep_alive: bool,
  /// Framing of the following body.
  pub(crate) body: BodyMode,
  /// Field spans in wire order.
  pub(crate) field_li: SmallVec<[HeaderSpan; INLINE_SPAN_CNT]>,
}

/// Request-head grammar and fold state driven by [`hio_http1::HeadScan`].
pub(crate) struct HeadParse {
  /// Parsed version.
  version: Version,
  /// Parsed method.
  method: Method,
  /// Method span.
  method_span: Span,
  /// Request-target span.
  target: Span,
  /// Field spans.
  field_li: SmallVec<[HeaderSpan; INLINE_SPAN_CNT]>,
  /// Index of the first occurrence of each known field.
  known: [Option<u32>; KNOWN_FIELD_CNT],
  /// Folded connection and framing fields.
  framing: Framing,
  /// Whether a `Host` field was seen.
  host: bool,
}

impl HeadParse {
  /// Starts a request-head parser.
  pub(crate) fn new() -> Self {
    Self {
      version: Version::Http11,
      method: Method::Other,
      method_span: Span::ZERO,
      target: Span::ZERO,
      field_li: SmallVec::new(),
      known: [None; KNOWN_FIELD_CNT],
      framing: Framing::default(),
      host: false,
    }
  }
}

impl HeadLine for HeadParse {
  type Meta = HeadMeta;
  type Err = SrvError;

  /// Parses `METHOD SP request-target SP HTTP/1.x`.
  fn start_line(&mut self, line: &[u8], start: usize) -> Result<()> {
    if has_bad_ctl(line) {
      return Err(SrvError::BadRequest(TXT_BAD_START));
    }
    let Some(sp1) = memchr(b' ', line) else {
      return Err(SrvError::BadRequest(TXT_BAD_REQUEST_LINE));
    };
    let rest = &line[sp1 + 1..];
    let Some(sp2) = memchr(b' ', rest) else {
      return Err(SrvError::BadRequest(TXT_BAD_REQUEST_LINE));
    };
    let method = &line[..sp1];
    if !is_token(method) {
      return Err(SrvError::BadRequest(TXT_BAD_METHOD));
    }
    let target = &rest[..sp2];
    if target.is_empty() {
      return Err(SrvError::BadRequest(TXT_BAD_TARGET));
    }
    // Every span rendered as text must hold visible ASCII only, which keeps the
    // `Span::text_unchecked` UTF-8 contract intact. `valid_path` and
    // `valid_authority` already reject bytes outside that range, so an
    // origin-form, authority-form or asterisk-form target needs no extra scan.
    // `absolute_target` drops the query before splitting the authority from the
    // path, so absolute-form keeps one scan for query bytes that no other check
    // covers.
    let form_ok = if target == b"*" {
      method == b"OPTIONS"
    } else if method == b"CONNECT" {
      valid_authority(target)
    } else if target.first() == Some(&b'/') {
      valid_path(target)
    } else if let Some((authority, path)) = absolute_target(target) {
      target.iter().all(|&byte| matches!(byte, 0x21..=0x7e))
        && valid_authority(authority)
        && (path.is_empty() || valid_path(path))
    } else {
      false
    };
    if !form_ok {
      return Err(SrvError::BadRequest(TXT_BAD_TARGET));
    }
    let version = match &rest[sp2 + 1..] {
      b"HTTP/1.1" => Version::Http11,
      b"HTTP/1.0" => Version::Http10,
      _ => return Err(SrvError::BadRequest(TXT_BAD_VERSION)),
    };
    self.method = Method::from_bytes(method);
    self.method_span = Span::new(start, start + method.len())?;
    let target_start = start + sp1 + 1;
    self.target = Span::new(target_start, target_start + target.len())?;
    self.version = version;
    Ok(())
  }

  /// Parses one field line and folds its framing meaning in.
  fn field(&mut self, line: &[u8], start: usize) -> Result<()> {
    let field = field_split(line)?;
    let name_end = start + field.colon;
    let val_start = start + field.colon + 1 + field.val_start;
    let span = HeaderSpan {
      name: Span::new(start, name_end)?,
      val: Span::new(val_start, val_start + field.val.len())?,
    };
    self.field_li.push(span);
    let known = known_field(field.name);
    if let Some((idx, _)) = known
      && self.known[idx].is_none()
    {
      // `field_li` accepted the span just above, so its index fits `u32`.
      self.known[idx] = Some((self.field_li.len() - 1) as u32);
    }
    match known.map(|(_, kind)| kind) {
      Some(Known::ContentLen) => self.take_content_len(field.val),
      Some(Known::TransferEncoding) => self.take_transfer_encoding(field.val),
      Some(Known::Connection) => self.take_connection(field.val),
      Some(Known::Host) => {
        if self.host {
          return Err(SrvError::BadRequest(TXT_DUP_HOST));
        }
        if field.val.is_empty() {
          return Err(SrvError::BadRequest(TXT_EMPTY_HOST));
        }
        self.host = true;
        Ok(())
      }
      Some(Known::Other) | None => Ok(()),
    }
  }

  /// Resolves framing and persistence once the blank line is reached.
  fn finish(&mut self, head_len: usize) -> Result<HeadMeta> {
    if self.framing.has_cl_te_conflict() {
      return Err(SrvError::BadRequest(TXT_CL_AND_TE));
    }
    // HTTP/1.1 requires `Host`; a synthesized HTTP/2 or HTTP/3 head always
    // carries one, from the wire or from `:authority`, so neither version may
    // skip the check. HTTP/1.0 keeps its historical freedom to omit it.
    if self.version != Version::Http10 && !self.host {
      return Err(SrvError::BadRequest(TXT_MISSING_HOST));
    }
    if self.version != Version::Http11 && self.framing.te_present() {
      return Err(SrvError::BadRequest(TXT_TE_HTTP10));
    }
    let body = if self.framing.te_chunked() {
      BodyMode::Chunked
    } else {
      match self.framing.content_len() {
        None | Some(0) => BodyMode::Empty,
        Some(len) => BodyMode::Length(len),
      }
    };
    let keep_alive = match self.version {
      Version::Http11 | Version::Http10 => self.framing.keep_alive(self.version == Version::Http11),
      // An HTTP/2 stream carries exactly one request; persistence is the
      // connection's business and never this head's.
      Version::Http2 | Version::Http3 => true,
    };
    Ok(HeadMeta {
      head_len,
      version: self.version,
      method: self.method,
      method_span: self.method_span,
      target: self.target,
      known: self.known,
      keep_alive,
      body,
      field_li: mem::take(&mut self.field_li),
    })
  }

  fn too_large(&self) -> SrvError {
    SrvError::HeadTooLarge
  }

  fn bare_lf(&self) -> SrvError {
    SrvError::BadRequest(TXT_BARE_LF)
  }
}

impl HeadParse {
  /// Folds one `Content-Length` value in, rejecting every duplicate.
  fn take_content_len(&mut self, val: &[u8]) -> Result<()> {
    self
      .framing
      .fold_content_len(val, ContentLenPolicy::Reject)
      .map_err(framing_err)
  }

  /// Folds one `Transfer-Encoding` value in.
  ///
  /// Requests accept exactly one `chunked` coding and nothing else: a coding
  /// this server does not decode would move the message boundary, so it is
  /// rejected instead of guessed.
  fn take_transfer_encoding(&mut self, val: &[u8]) -> Result<()> {
    self
      .framing
      .fold_transfer_encoding(val, false)
      .map_err(framing_err)
  }

  /// Folds one `Connection` value in.
  fn take_connection(&mut self, val: &[u8]) -> Result<()> {
    self.framing.fold_connection(val).map_err(framing_err)
  }
}

/// Maps a shared framing failure to this server's error.
fn framing_err(err: FramingErr) -> SrvError {
  match err {
    FramingErr::BadContentLen => SrvError::BadRequest(TXT_BAD_CL),
    FramingErr::DuplicateContentLen | FramingErr::ContentLenMismatch => {
      SrvError::BadRequest(TXT_DUP_CL)
    }
    FramingErr::BadTransferEncoding => SrvError::BadRequest(TXT_BAD_TE),
    FramingErr::DuplicateChunked => SrvError::BadRequest(TXT_DUP_CHUNKED),
    FramingErr::UnsupportedCoding => SrvError::Unsupported(TXT_TE_CODING),
    FramingErr::BadConnection => SrvError::BadRequest(TXT_BAD_CONNECTION),
  }
}

/// Authority and path slices of an absolute-form request target.
type AbsoluteParts<'a> = (&'a [u8], &'a [u8]);

/// Splits an absolute-form request target into its authority and path.
///
/// The shared [`super::target_parts`] splitter strips the query first, then the
/// scheme, so a value that looks like a path inside the query is never mistaken
/// for one. A target with no path after the authority yields an empty path,
/// which [`RequestHead::path`] maps to `/`.
///
/// [`RequestHead::path`]: super::RequestHead::path
fn absolute_target(target: &[u8]) -> Option<AbsoluteParts<'_>> {
  let parts = super::target_parts(target);
  if parts.scheme_len == 0 {
    return None;
  }
  Some((&target[parts.authority], &target[parts.path]))
}
