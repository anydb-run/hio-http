//! Real client IP middleware and the `Ip` value.

use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use hio_srv::{AttrValue, Ctx as SrvCtx, Layer, RequestHead, Response, Service};

/// Attribute carrying the resolved client IP before the router sees the request.
const ATTR_REAL_IP: &str = "hio.real_ip";

/// Resolves the client IP from proxy headers and falls back to the peer.
///
/// Header parsing is off by default: a direct client can forge every proxy
/// header, so only mount the layer with [`RealIp::trusted`] behind a proxy that
/// overwrites them. Without the layer, [`real_ip_of`] is the connected peer;
/// call [`RealIp::parse_head`] when header parsing is explicitly wanted.
#[derive(Debug, Clone, Copy, Default)]
pub struct RealIp {
  /// Whether proxy headers are trusted.
  trusted: bool,
}

impl RealIp {
  /// Builds the layer with proxy headers untrusted.
  #[inline]
  pub const fn new() -> Self {
    Self { trusted: false }
  }

  /// Trusts `CF-Connecting-IP`, `X-Real-IP` and `X-Forwarded-For`.
  #[inline]
  pub const fn trusted(mut self) -> Self {
    self.trusted = true;
    self
  }

  /// Sets whether proxy headers are trusted.
  #[inline]
  pub const fn with_trusted(mut self, trusted: bool) -> Self {
    self.trusted = trusted;
    self
  }

  /// Reads the client IP from the proxy headers, without mounting the layer.
  ///
  /// Only call this behind a proxy that overwrites the headers.
  #[inline]
  pub fn parse_head(head: &RequestHead) -> Option<IpAddr> {
    parse_proxy_head(head)
  }
}

/// Service produced by [`RealIp`].
pub struct RealIpSvc<Inner> {
  /// Wrapped service.
  inner: Inner,
  /// Whether proxy headers are trusted.
  trusted: bool,
}

impl<Inner> Layer<Inner> for RealIp {
  type Service = RealIpSvc<Inner>;

  #[inline]
  fn wrap(&self, inner: Inner) -> Self::Service {
    RealIpSvc {
      inner,
      trusted: self.trusted,
    }
  }
}

impl<S, Inner: Service<S>> Service<S> for RealIpSvc<Inner> {
  async fn call(&self, mut ctx: SrvCtx<S>) -> Response {
    let ip = if self.trusted {
      parse_proxy_head(ctx.head())
    } else {
      None
    }
    .unwrap_or_else(|| ctx.peer().ip());
    set_real_ip(&mut ctx, ip);
    self.inner.call(ctx).await
  }
}

/// Client IP wrapped as a request value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ip(pub IpAddr);

impl Ip {
  /// Inner address.
  #[inline]
  pub const fn get(self) -> IpAddr {
    self.0
  }
}

/// Stores the resolved client IP for later extractors.
///
/// This is the only typed write entry: an [`AttrValue::Ip`] always carries a
/// parsed address, so there is no way to store a malformed byte length.
#[inline]
pub fn set_real_ip<S>(ctx: &mut SrvCtx<S>, ip: IpAddr) {
  ctx.set_attr(ATTR_REAL_IP, AttrValue::Ip(ip));
}

/// Resolves the client IP from an already decoded attribute and the peer.
///
/// Only the layer attribute is used; without the layer the connected peer
/// wins, so a missing layer never trusts a forgeable request header.
fn ip_of(attr: Option<&AttrValue>, peer: IpAddr) -> IpAddr {
  match attr {
    Some(AttrValue::Ip(ip)) => *ip,
    _ => peer,
  }
}

/// Resolves the client IP from a raw attribute list and the peer.
pub fn real_ip_of_attr<'a>(
  mut attr_li: impl Iterator<Item = (&'static str, &'a AttrValue)>,
  peer: IpAddr,
) -> IpAddr {
  ip_of(
    attr_li.find_map(|(key, val)| (key == ATTR_REAL_IP).then_some(val)),
    peer,
  )
}

/// Resolves the client IP from the server request context.
pub fn real_ip_of<S>(srv: &SrvCtx<S>) -> IpAddr {
  real_ip_of_attr(srv.attr_li(), srv.peer().ip())
}

/// Reads the client address from the proxy headers.
///
/// Headers are tried in trust order: `CF-Connecting-IP`, `X-Real-IP`, then
/// `X-Forwarded-For` (last because it is a comma list a client can extend). A
/// single-value header must appear exactly once: a duplicate is ambiguous, so
/// the value resolves to nothing rather than trusting a client-supplied first
/// line or falling through to a lower-priority header the client may control.
///
/// `X-Forwarded-For` keeps the last address of the last field line: a proxy that
/// appends leaves any earlier, client-supplied entry untouched. A malformed
/// trailing entry resolves to nothing, so an attacker cannot push the parser
/// onto an earlier entry.
fn parse_proxy_head(head: &RequestHead) -> Option<IpAddr> {
  let mut cf = Single::Absent;
  let mut real = Single::Absent;
  let mut fwd = None;
  // One pass over the fields: the distinct name lengths select at most one
  // comparison before the case-insensitive match, so a request that carries
  // only one of these headers still costs a single traversal.
  for (name, value) in head.field_li() {
    match name.len() {
      CF_CONNECTING_IP_LEN if name.eq_ignore_ascii_case(CF_CONNECTING_IP) => cf = cf.push(value),
      X_REAL_IP_LEN if name.eq_ignore_ascii_case(X_REAL_IP) => real = real.push(value),
      X_FORWARDED_FOR_LEN if name.eq_ignore_ascii_case(X_FORWARDED_FOR) => fwd = Some(value),
      _ => {}
    }
  }
  // A header that is present but duplicated or malformed wins outright: no
  // lower-priority header the client may control is consulted.
  cf.parse()
    .or_else(|| real.parse())
    .or_else(|| fwd.map(parse_value))
    .flatten()
}

/// `CF-Connecting-IP`, the highest-priority proxy header.
const CF_CONNECTING_IP: &str = "cf-connecting-ip";
/// Length of [`CF_CONNECTING_IP`].
const CF_CONNECTING_IP_LEN: usize = CF_CONNECTING_IP.len();
/// `X-Real-IP`, trusted only behind a proxy that overwrites it.
const X_REAL_IP: &str = "x-real-ip";
/// Length of [`X_REAL_IP`].
const X_REAL_IP_LEN: usize = X_REAL_IP.len();
/// `X-Forwarded-For`, a comma list whose tail the proxy appends.
const X_FORWARDED_FOR: &str = "x-forwarded-for";
/// Length of [`X_FORWARDED_FOR`].
const X_FORWARDED_FOR_LEN: usize = X_FORWARDED_FOR.len();

/// Presence state of a header that is trusted only when it appears once.
#[derive(Debug, Clone, Copy)]
enum Single<'a> {
  /// The header did not appear.
  Absent,
  /// The header appeared more than once and is ambiguous.
  Dup,
  /// The header appeared once with this value.
  Value(&'a str),
}

impl<'a> Single<'a> {
  /// Folds one occurrence into the state.
  #[inline]
  fn push(self, value: &'a str) -> Self {
    match self {
      Self::Absent => Self::Value(value),
      Self::Dup | Self::Value(_) => Self::Dup,
    }
  }

  /// Resolves the state: absent yields `None`, while a duplicate or a malformed
  /// value yields an unusable result that still blocks lower-priority headers.
  #[inline]
  fn parse(self) -> Option<Option<IpAddr>> {
    match self {
      Self::Absent => None,
      Self::Dup => Some(None),
      // A single-value header is a bare address: a comma is malformed, not a
      // list to pick the tail of.
      Self::Value(value) => Some(parse_addr(value.trim())),
    }
  }
}

/// Parses one header value, keeping the last entry of a comma list.
///
/// A proxy that appends to `X-Forwarded-For` leaves any client-supplied prefix
/// untouched, so only the trailing entry is the address the proxy itself saw.
fn parse_value(value: &str) -> Option<IpAddr> {
  parse_addr(value.rsplit(',').next()?.trim())
}

/// Parses a bare IP, `ip:port`, `[ipv6]:port` or `[ipv6]`.
fn parse_addr(text: &str) -> Option<IpAddr> {
  if let Ok(ip) = text.parse() {
    return Some(ip);
  }
  if let Some(rest) = text.strip_prefix('[') {
    let (host, tail) = rest.split_once(']')?;
    let ip = host.parse::<Ipv6Addr>().ok()?;
    if !tail.is_empty() {
      parse_port(tail.strip_prefix(':')?)?;
    }
    return Some(IpAddr::V6(ip));
  }
  let (host, port) = text.rsplit_once(':')?;
  parse_port(port)?;
  host.parse::<Ipv4Addr>().ok().map(IpAddr::V4)
}

/// Validates a decimal port, rejecting an empty value, a sign and an overflow.
fn parse_port(port: &str) -> Option<u16> {
  if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
    return None;
  }
  port.parse().ok()
}
