//! Compact request authority and URL splitting.
//!
//! Ninety-five percent of host names fit in 19 bytes, so the inline form keeps
//! the whole `(scheme, host, port)` triple in a 24-byte value without touching
//! the heap. A longer host spills into a shared `Rc<str>` that clones without
//! copying the text, and both forms compare and hash through the same logical
//! fields, so they are interchangeable as map keys.

use core::{
  fmt::{Debug, Display, Formatter, Result as FmtResult},
  hash::{Hash, Hasher},
  mem::ManuallyDrop,
  str::from_utf8_unchecked,
};
use std::{borrow::Cow, rc::Rc};

use hio_http_base::grammar::{PortErr, scheme_prefix_len, split_port};
use hio_trait::assert_size;
use itoa::Buffer;

use crate::error::{ReqError, Result};

/// Bytes of host name stored inline before the value spills to the heap.
pub const HOST_INLINE_MAX: usize = 19;

/// Largest host slice the ihash folding core handles with portable scalar code.
const DIGEST_CHUNK: usize = 64;

/// URL scheme of one authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scheme {
  /// Plain HTTP.
  Http,
  /// HTTP over TLS.
  Https,
}

impl Scheme {
  /// Port used when the URL omits one.
  #[inline]
  pub const fn default_port(self) -> u16 {
    match self {
      Self::Http => 80,
      Self::Https => 443,
    }
  }

  /// Lower-case textual form used in a URL.
  #[inline]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Http => "http",
      Self::Https => "https",
    }
  }

  /// Byte that identifies the scheme in the hashed encoding of [`SmolAuth`].
  #[inline]
  const fn tag(self) -> u8 {
    match self {
      Self::Http => 0,
      Self::Https => 1,
    }
  }
}

/// Storage of one normalized authority.
///
/// The inline variant carries 23 payload bytes aligned to two, so the
/// discriminant takes the remaining byte and the whole enum stays at 24 bytes.
/// The [`assert_size`] call below pins that layout on every target.
#[derive(Clone)]
enum Repr {
  /// Host of at most [`HOST_INLINE_MAX`] bytes kept in place.
  Inline {
    /// Normalized host bytes, zero-filled past `len`.
    buf: [u8; HOST_INLINE_MAX],
    /// Number of valid bytes in `buf`.
    len: u8,
    /// Effective port.
    port: u16,
    /// URL scheme.
    scheme: Scheme,
  },
  /// Long host shared through a reference-counted string.
  Spill {
    /// Normalized host.
    host: SpillHost,
    /// Effective port.
    port: u16,
    /// URL scheme.
    scheme: Scheme,
  },
}

/// Reference-counted host of a spilled authority.
///
/// The handle owns its `Rc` manually so the release can live in an out-of-line
/// `Drop`: inline authorities then drop without any function call, and a
/// spilled one never reaches the allocator from the inlined drop glue of a
/// borrow/return hot path.
#[derive(Clone)]
struct SpillHost(ManuallyDrop<Rc<str>>);

impl Drop for SpillHost {
  /// Releases the shared host one call away from the borrow/return hot path.
  #[cold]
  #[inline(never)]
  fn drop(&mut self) {
    // SAFETY: this `Drop` runs exactly once and `ManuallyDrop` suppresses the
    // automatic field drop, so the handle leaves the value only here.
    release_spill(unsafe { ManuallyDrop::take(&mut self.0) });
  }
}

/// Normalized `scheme://host:port` key of one connection site.
///
/// The value is at most 24 bytes and stores a host of up to
/// [`HOST_INLINE_MAX`] bytes without a heap allocation. Equality and hashing
/// compare only the normalized logical fields, so an inline value and a spilled
/// value of the same authority are interchangeable as map keys.
#[derive(Clone)]
pub struct SmolAuth(Repr);

assert_size!(SmolAuth <= 24);

/// Drops the shared host of a spilled authority out of line.
///
/// The `Rc` release can free the host allocation, so keeping it here stops the
/// allocator call from appearing in the inlined drop glue of the hot path.
#[cold]
#[inline(never)]
fn release_spill(host: Rc<str>) {
  drop(host);
}

impl SmolAuth {
  /// Builds an authority and normalizes its host.
  ///
  /// `port` defaults to the standard port of `scheme`. The host is validated
  /// and ASCII-lowercased; an IPv6 literal keeps its brackets.
  #[inline]
  pub fn new(scheme: Scheme, host: &str, port: Option<u16>) -> Result<Self> {
    Self::with_port(scheme, host, port.unwrap_or_else(|| scheme.default_port()))
  }

  /// Builds an authority with an explicit port.
  ///
  /// Returns [`ReqError::InvalidUrl`] for an empty host, a forbidden byte, a
  /// mismatched IPv6 bracket or a zero port.
  pub fn with_port(scheme: Scheme, host: &str, port: u16) -> Result<Self> {
    if port == 0 {
      return Err(ReqError::InvalidUrl(PortErr::Zero.text()));
    }
    Ok(Self(build_repr(scheme, host, port)?))
  }

  /// Parses an absolute URL into its authority and request target.
  ///
  /// See [`parse_url`] for the target contract.
  #[inline]
  pub fn parse(raw: &str) -> Result<(Self, &str)> {
    parse_url(raw)
  }

  /// Scheme of the authority.
  #[inline]
  pub const fn scheme(&self) -> Scheme {
    match self.0 {
      Repr::Inline { scheme, .. } | Repr::Spill { scheme, .. } => scheme,
    }
  }

  /// Effective port, always non-zero.
  #[inline]
  pub const fn port(&self) -> u16 {
    match self.0 {
      Repr::Inline { port, .. } | Repr::Spill { port, .. } => port,
    }
  }

  /// Normalized host, with the brackets of an IPv6 literal preserved.
  #[inline]
  pub fn host(&self) -> &str {
    // SAFETY: `build_repr` validates the whole host as ASCII before copying it,
    // and both storage forms originate from a `&str`, so these bytes are valid
    // UTF-8.
    unsafe { from_utf8_unchecked(self.host_raw()) }
  }

  /// Authority text of the `Host` field and the `:authority` pseudo-field.
  ///
  /// The standard port of the scheme is omitted and borrowed straight from the
  /// stored host, so the common `http://host` and `https://host` forms cost no
  /// copy. Only a non-default port materializes an owned `host:port`.
  #[inline]
  pub fn authority(&self) -> Cow<'_, str> {
    if self.port() == self.scheme().default_port() {
      Cow::Borrowed(self.host())
    } else {
      let mut out = String::with_capacity(self.host_raw().len() + 6);
      out.push_str(self.host());
      out.push(':');
      let mut num = Buffer::new();
      out.push_str(num.format(self.port()));
      Cow::Owned(out)
    }
  }

  /// Normalized host bytes without a UTF-8 check.
  #[inline]
  fn host_raw(&self) -> &[u8] {
    match &self.0 {
      Repr::Inline { buf, len, .. } => &buf[..usize::from(*len)],
      Repr::Spill { host, .. } => host.0.as_bytes(),
    }
  }

  /// Feeds the normalized fields into `state`.
  ///
  /// The host is folded in [`DIGEST_CHUNK`] slices: the ihash core handles a
  /// slice of at most 64 bytes with portable scalar code, while a longer slice
  /// would dispatch to a hardware backend that an interpreter cannot execute.
  /// Host names are short, so the scalar path is also the faster one here.
  #[inline]
  fn feed<H: Hasher>(&self, state: &mut H) {
    state.write_u8(self.scheme().tag());
    state.write_u16(self.port());
    for chunk in self.host_raw().chunks(DIGEST_CHUNK) {
      state.write(chunk);
    }
  }
}

impl PartialEq for SmolAuth {
  #[inline]
  fn eq(&self, other: &Self) -> bool {
    self.scheme() == other.scheme()
      && self.port() == other.port()
      && self.host_raw() == other.host_raw()
  }
}

impl Eq for SmolAuth {}

impl Hash for SmolAuth {
  #[inline]
  fn hash<H: Hasher>(&self, state: &mut H) {
    self.feed(state);
  }
}

impl Display for SmolAuth {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    write!(
      f,
      "{}://{}:{}",
      self.scheme().as_str(),
      self.host(),
      self.port()
    )
  }
}

impl Debug for SmolAuth {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    Display::fmt(self, f)
  }
}

/// Splits an absolute HTTP or HTTPS URL into its authority and request target.
///
/// The target is the borrowed byte range starting at `/` or `?`, or an empty
/// slice when the URL carries neither; the caller writes a leading `/` in that
/// case. The fragment is removed because it is never sent on the wire, and no
/// component is allocated.
///
/// Returns [`ReqError::InvalidUrl`] when the scheme is neither `http` nor
/// `https` (case-insensitively), the host is missing or malformed, the port is
/// not a non-zero decimal `u16`, or the authority carries userinfo.
pub fn parse_url(raw: &str) -> Result<(SmolAuth, &str)> {
  let (scheme, head_len) = scheme_of(raw)?;
  let rest = &raw[head_len..];
  let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
  let authority = &rest[..auth_end];
  if authority.contains('@') {
    return Err(ReqError::InvalidUrl("userinfo in a URL is not supported"));
  }
  let auth = parse_authority(authority, scheme)?;
  let rest = &rest[auth_end..];
  let target = match rest.find('#') {
    Some(idx) => &rest[..idx],
    None => rest,
  };
  Ok((auth, target))
}

/// Reads the scheme prefix and returns it with its byte length.
fn scheme_of(raw: &str) -> Result<(Scheme, usize)> {
  match scheme_prefix_len(raw.as_bytes()) {
    Some(7) => Ok((Scheme::Http, 7)),
    Some(8) => Ok((Scheme::Https, 8)),
    _ => Err(ReqError::InvalidUrl(
      "URL must start with http:// or https://",
    )),
  }
}

/// Parses `host[:port]` into a normalized authority.
fn parse_authority(authority: &str, scheme: Scheme) -> Result<SmolAuth> {
  let (host, port) = split_port(authority).map_err(|err| ReqError::InvalidUrl(err.text()))?;
  SmolAuth::new(scheme, host, port)
}

/// Builds the normalized storage of `host`.
fn build_repr(scheme: Scheme, host: &str, port: u16) -> Result<Repr> {
  validate_host(host)?;
  if host.len() <= HOST_INLINE_MAX {
    let mut buf = [0u8; HOST_INLINE_MAX];
    for (dst, src) in buf.iter_mut().zip(host.as_bytes()) {
      *dst = src.to_ascii_lowercase();
    }
    Ok(Repr::Inline {
      buf,
      // The branch above bounds the length by `HOST_INLINE_MAX`, which fits a
      // `u8`.
      len: host.len() as u8,
      port,
      scheme,
    })
  } else {
    let host = if host.as_bytes().iter().any(u8::is_ascii_uppercase) {
      Rc::from(host.to_ascii_lowercase())
    } else {
      Rc::from(host)
    };
    Ok(Repr::Spill {
      host: SpillHost(ManuallyDrop::new(host)),
      port,
      scheme,
    })
  }
}

/// Rejects a host that cannot appear in a request authority.
fn validate_host(host: &str) -> Result<()> {
  match host.as_bytes().first() {
    None => Err(ReqError::InvalidUrl("host is empty")),
    Some(b'[') => validate_ipv6_host(host.as_bytes()),
    Some(_) => {
      if is_reg_name(host.as_bytes()) {
        Ok(())
      } else {
        Err(ReqError::InvalidUrl(
          "host contains a byte that is not allowed in an authority",
        ))
      }
    }
  }
}

/// Whether `raw` is an RFC 3986 `reg-name`.
///
/// A percent escape must be followed by exactly two hexadecimal digits; every
/// other byte must belong to the unreserved or sub-delimiter set.
fn is_reg_name(raw: &[u8]) -> bool {
  let mut idx = 0;
  while idx < raw.len() {
    match raw[idx] {
      b'%' => {
        let Some(high) = raw.get(idx + 1) else {
          return false;
        };
        let Some(low) = raw.get(idx + 2) else {
          return false;
        };
        if !high.is_ascii_hexdigit() || !low.is_ascii_hexdigit() {
          return false;
        }
        idx += 3;
      }
      byte if is_host_byte(byte) => idx += 1,
      _ => return false,
    }
  }
  true
}

/// Validates the bracket form of an IPv6 literal, keeping the brackets.
fn validate_ipv6_host(raw: &[u8]) -> Result<()> {
  let inner = match raw.split_first() {
    Some((&b'[', rest)) => match rest.split_last() {
      Some((&b']', inner)) => inner,
      _ => return Err(ReqError::InvalidUrl(PortErr::Unclosed.text())),
    },
    _ => return Err(ReqError::InvalidUrl("host must start with '['")),
  };
  if inner.is_empty() || !inner.contains(&b':') {
    return Err(ReqError::InvalidUrl("IPv6 literal must contain a colon"));
  }
  if !inner.iter().all(|&b| is_ipv6_byte(b)) {
    return Err(ReqError::InvalidUrl(
      "IPv6 literal contains a forbidden byte",
    ));
  }
  Ok(())
}

/// Whether `b` may appear inside the brackets of an IPv6 literal.
///
/// The set also covers a `%scope` suffix, whose spelling is system defined.
const fn is_ipv6_byte(b: u8) -> bool {
  matches!(
    b,
    b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' | b':' | b'.' | b'%' | b'-' | b'_'
  )
}

pub(crate) use hio_http_base::grammar::is_host_byte;
