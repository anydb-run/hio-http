//! RFC 9112 connection and framing-field fold shared by the client and server.
//!
//! Both directions split `Content-Length`, `Transfer-Encoding` and `Connection`
//! the same way; only the policy for a repeated length and for a coding this
//! side does not decode differs. Keeping the token walk here means a change to
//! the comma list, the `chunked` ordering rule or the keep-alive meaning lands
//! once and the two parsers cannot drift apart.

use hio_http_base::grammar::{is_token, parse_decimal_u64, trim_ows};

/// Why one framing field cannot be folded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FramingErr {
  /// `Content-Length` is not a decimal `u64`.
  BadContentLen,
  /// A second `Content-Length` appeared on a side that rejects repeats.
  DuplicateContentLen,
  /// Repeated `Content-Length` values disagree.
  ContentLenMismatch,
  /// `Transfer-Encoding` is not a comma list of tokens, or `chunked` is
  /// followed by another coding on a side that admits other codings.
  BadTransferEncoding,
  /// `chunked` appeared twice.
  DuplicateChunked,
  /// The peer selected a coding this side does not decode, including a coding
  /// after `chunked` when this side rejects unknown codings outright.
  UnsupportedCoding,
  /// `Connection` is not a comma list of tokens.
  BadConnection,
}

/// Policy for a second `Content-Length` field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentLenPolicy {
  /// Accept a repeat only when it carries the same value.
  MergeEqual,
  /// Reject every repeat.
  Reject,
}

/// Folded framing fields of one HTTP/1.1 head.
#[derive(Debug, Default, Clone, Copy)]
pub struct Framing {
  /// Last accepted `Content-Length`, if any.
  content_len: Option<u64>,
  /// Whether any `Transfer-Encoding` field was seen.
  te_present: bool,
  /// Whether a `chunked` coding was seen.
  te_chunked: bool,
  /// Whether a coding this side does not decode was seen before `chunked`.
  te_other: bool,
  /// Whether `Connection: close` was seen.
  conn_close: bool,
  /// Whether `Connection: keep-alive` was seen.
  conn_keep_alive: bool,
}

impl Framing {
  /// Folds one `Content-Length` value in.
  #[inline]
  pub fn fold_content_len(
    &mut self,
    val: &[u8],
    policy: ContentLenPolicy,
  ) -> Result<(), FramingErr> {
    let len = parse_decimal_u64(val).ok_or(FramingErr::BadContentLen)?;
    match (policy, self.content_len) {
      (_, None) => {
        self.content_len = Some(len);
        Ok(())
      }
      (ContentLenPolicy::Reject, Some(_)) => Err(FramingErr::DuplicateContentLen),
      (ContentLenPolicy::MergeEqual, Some(prev)) if prev == len => Ok(()),
      (ContentLenPolicy::MergeEqual, Some(_)) => Err(FramingErr::ContentLenMismatch),
    }
  }

  /// Folds one `Transfer-Encoding` value in.
  ///
  /// `allow_other` admits a coding before `chunked`; the caller reports it at
  /// the end of the head through [`Framing::te_other`]. A coding after
  /// `chunked` moves the message boundary and is rejected on both sides; the
  /// variant is [`FramingErr::BadTransferEncoding`] only when `allow_other`
  /// admits it, otherwise the earlier unknown-coding check wins.
  #[inline]
  pub fn fold_transfer_encoding(
    &mut self,
    val: &[u8],
    allow_other: bool,
  ) -> Result<(), FramingErr> {
    self.te_present = true;
    for token in val.split(|&byte| byte == b',') {
      let token = trim_ows(token);
      if !is_token(token) {
        return Err(FramingErr::BadTransferEncoding);
      }
      if token.eq_ignore_ascii_case(b"chunked") {
        if self.te_chunked {
          return Err(FramingErr::DuplicateChunked);
        }
        self.te_chunked = true;
      } else if !allow_other {
        return Err(FramingErr::UnsupportedCoding);
      } else if self.te_chunked {
        return Err(FramingErr::BadTransferEncoding);
      } else {
        self.te_other = true;
      }
    }
    Ok(())
  }

  /// Folds one `Connection` value in.
  #[inline]
  pub fn fold_connection(&mut self, val: &[u8]) -> Result<(), FramingErr> {
    for token in val.split(|&byte| byte == b',') {
      let token = trim_ows(token);
      if !is_token(token) {
        return Err(FramingErr::BadConnection);
      }
      if token.eq_ignore_ascii_case(b"close") {
        self.conn_close = true;
      } else if token.eq_ignore_ascii_case(b"keep-alive") {
        self.conn_keep_alive = true;
      }
    }
    Ok(())
  }

  /// Last accepted `Content-Length`, if any.
  #[inline]
  pub const fn content_len(&self) -> Option<u64> {
    self.content_len
  }

  /// Whether any `Transfer-Encoding` field was seen.
  #[inline]
  pub const fn te_present(&self) -> bool {
    self.te_present
  }

  /// Whether a `chunked` coding was seen.
  #[inline]
  pub const fn te_chunked(&self) -> bool {
    self.te_chunked
  }

  /// Whether an unsupported coding was seen before `chunked`.
  #[inline]
  pub const fn te_other(&self) -> bool {
    self.te_other
  }

  /// Whether both `Content-Length` and `Transfer-Encoding` were seen.
  #[inline]
  pub const fn has_cl_te_conflict(&self) -> bool {
    self.te_present && self.content_len.is_some()
  }

  /// Whether the connection may carry another message.
  #[inline]
  pub const fn keep_alive(&self, http11: bool) -> bool {
    if http11 {
      !self.conn_close
    } else {
      self.conn_keep_alive && !self.conn_close
    }
  }
}
