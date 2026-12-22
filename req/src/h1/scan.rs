//! Response start line, head parser and framing-field fold.
//!
//! The byte grammar, span type and field split come from `hio_http1`; this
//! module only adds the response-specific status line and the
//! `Content-Length` / `Transfer-Encoding` / `Connection` semantics a client
//! needs to frame the following body.

use core::mem;

use hio_http_base::grammar::{bodyless_status, has_bad_field_ctl, parse_status_code};
use hio_http1::{
  BodyMode, ContentLenPolicy, Framing, FramingErr, HeadLine, HeaderSpan, INLINE_SPAN_CNT, Span,
  TXT_BARE_LF, field_split,
  text::{
    TXT_BAD_CL, TXT_BAD_CONNECTION, TXT_BAD_TE, TXT_CL_AND_TE, TXT_DUP_CHUNKED, TXT_TE_CODING,
  },
};
use smallvec::SmallVec;

use super::head::Version;
use crate::error::{ReqError, Result};

/// Text of two `Content-Length` fields with different values.
const TXT_CL_MISMATCH: &str = "conflicting Content-Length fields";
/// Text of a malformed status line.
const TXT_BAD_STATUS_LINE: &str = "malformed status line";

/// Result of one completed head scan.
pub(super) struct HeadMeta {
  /// Bytes of the head, blank line included.
  pub(super) head_len: usize,
  /// Protocol version.
  pub(super) version: Version,
  /// Three-digit status code.
  pub(super) status: u16,
  /// Whether the connection may carry another message.
  pub(super) keep_alive: bool,
  /// Framing of the following body.
  pub(super) body: BodyMode,
  /// Field spans.
  pub(super) span_li: SmallVec<[HeaderSpan; INLINE_SPAN_CNT]>,
}

/// Response-head grammar and fold state driven by [`hio_http1::HeadScan`].
pub(super) struct HeadParse {
  /// Whether the request that produced the response used HEAD.
  is_head: bool,
  /// Parsed version.
  version: Version,
  /// Parsed status code.
  status: u16,
  /// Field spans relative to the start of the head.
  span_li: SmallVec<[HeaderSpan; INLINE_SPAN_CNT]>,
  /// Folded connection and framing fields.
  framing: Framing,
}

impl HeadParse {
  /// Starts a response-head parser.
  pub(super) fn new(is_head: bool) -> Self {
    Self {
      is_head,
      version: Version::Http11,
      status: 0,
      span_li: SmallVec::new(),
      framing: Framing::default(),
    }
  }
}

impl HeadLine for HeadParse {
  type Meta = HeadMeta;
  type Err = ReqError;

  /// Parses `HTTP/1.x SP status [SP reason]`.
  fn start_line(&mut self, line: &[u8], _start: usize) -> Result<()> {
    if line.len() < 12 || &line[..7] != b"HTTP/1." {
      return Err(ReqError::H1(TXT_BAD_STATUS_LINE));
    }
    self.version = match line[7] {
      b'0' => Version::Http10,
      b'1' => Version::Http11,
      _ => return Err(ReqError::H1(TXT_BAD_STATUS_LINE)),
    };
    if line[8] != b' ' {
      return Err(ReqError::H1(TXT_BAD_STATUS_LINE));
    }
    let status = parse_status_code(&line[9..12]).ok_or(ReqError::InvalidStatus)?;
    match line.get(12) {
      None => {}
      Some(b' ') => {
        if has_bad_field_ctl(&line[13..]) {
          return Err(ReqError::Smuggling(TXT_BAD_STATUS_LINE));
        }
      }
      Some(_) => return Err(ReqError::H1(TXT_BAD_STATUS_LINE)),
    }
    self.status = status;
    Ok(())
  }

  /// Parses one field line and folds its framing meaning in.
  fn field(&mut self, line: &[u8], start: usize) -> Result<()> {
    let field = field_split(line)?;
    let name_end = start + field.colon;
    let val_start = start + field.colon + 1 + field.val_start;
    let name_span = Span::new(start, name_end)?;
    let val_span = Span::new(val_start, val_start + field.val.len())?;
    self.span_li.push(HeaderSpan {
      name: name_span,
      val: val_span,
    });
    let name = field.name;
    // Dispatch on the length first so a common unrelated field never runs the
    // case-insensitive comparison.
    match name.len() {
      14 if name.eq_ignore_ascii_case(b"content-length") => self.take_content_len(field.val),
      17 if name.eq_ignore_ascii_case(b"transfer-encoding") => {
        self.take_transfer_encoding(field.val)
      }
      10 if name.eq_ignore_ascii_case(b"connection") => self.take_connection(field.val),
      _ => Ok(()),
    }
  }

  /// Resolves framing and persistence once the blank line is reached.
  fn finish(&mut self, head_len: usize) -> Result<HeadMeta> {
    if self.framing.has_cl_te_conflict() {
      return Err(ReqError::Smuggling(TXT_CL_AND_TE));
    }
    if self.framing.te_other() {
      return Err(ReqError::Unsupported(TXT_TE_CODING));
    }
    let keep_alive = self.framing.keep_alive(self.version == Version::Http11);
    let body = if self.is_head || bodyless_status(self.status) {
      BodyMode::Empty
    } else if self.framing.te_chunked() {
      BodyMode::Chunked
    } else if let Some(len) = self.framing.content_len() {
      if len == 0 {
        BodyMode::Empty
      } else {
        BodyMode::Length(len)
      }
    } else {
      BodyMode::Eof
    };
    let keep_alive = keep_alive && body != BodyMode::Eof;
    Ok(HeadMeta {
      head_len,
      version: self.version,
      status: self.status,
      keep_alive,
      body,
      span_li: mem::take(&mut self.span_li),
    })
  }

  fn too_large(&self) -> ReqError {
    ReqError::FrameTooLarge
  }

  fn bare_lf(&self) -> ReqError {
    ReqError::Smuggling(TXT_BARE_LF)
  }
}

impl HeadParse {
  /// Folds one `Content-Length` value in.
  fn take_content_len(&mut self, val: &[u8]) -> Result<()> {
    self
      .framing
      .fold_content_len(val, ContentLenPolicy::MergeEqual)
      .map_err(framing_err)
  }

  /// Folds one `Transfer-Encoding` value in.
  ///
  /// RFC 9112 section 6.1 puts `chunked` last and allows a coding before it,
  /// such as `gzip, chunked`, so a preceding coding is legal wire syntax and is
  /// remembered rather than rejected: the body is still framed by `chunked`,
  /// and `finish` reports that this client decodes no such coding. A coding
  /// after `chunked` would move the message boundary, so it stays a smuggling
  /// rejection.
  fn take_transfer_encoding(&mut self, val: &[u8]) -> Result<()> {
    self
      .framing
      .fold_transfer_encoding(val, true)
      .map_err(framing_err)
  }

  /// Folds one `Connection` value in.
  fn take_connection(&mut self, val: &[u8]) -> Result<()> {
    self.framing.fold_connection(val).map_err(framing_err)
  }
}

/// Maps a shared framing failure to this client's error.
fn framing_err(err: FramingErr) -> ReqError {
  match err {
    FramingErr::BadContentLen => ReqError::Smuggling(TXT_BAD_CL),
    FramingErr::DuplicateContentLen | FramingErr::ContentLenMismatch => {
      ReqError::Smuggling(TXT_CL_MISMATCH)
    }
    FramingErr::BadTransferEncoding => ReqError::Smuggling(TXT_BAD_TE),
    FramingErr::DuplicateChunked => ReqError::Smuggling(TXT_DUP_CHUNKED),
    FramingErr::UnsupportedCoding => ReqError::Unsupported(TXT_TE_CODING),
    FramingErr::BadConnection => ReqError::InvalidHeader(TXT_BAD_CONNECTION),
  }
}
