//! RFC 9113 pseudo-header scanning shared by request and response validation.

use crate::grammar::{is_token, valid_authority, valid_path};

/// Pseudo-headers collected from one header list.
#[derive(Debug, Default)]
pub struct Pseudo<'a> {
  /// `:method` value.
  pub method: Option<&'a [u8]>,
  /// `:scheme` value.
  pub scheme: Option<&'a [u8]>,
  /// `:path` value.
  pub path: Option<&'a [u8]>,
  /// `:authority` value.
  pub authority: Option<&'a [u8]>,
}

/// Why a header list is not a legal HTTP/2 field block.
#[derive(Debug)]
pub enum FieldErr<E> {
  /// Pseudo-header after a regular field.
  Order,
  /// Second copy of a pseudo-header.
  Duplicate,
  /// Pseudo-header the endpoint does not implement.
  Unknown,
  /// Regular field rejected by the endpoint.
  Regular(E),
}

/// Scans `field_li` for the pseudo-headers of RFC 9113 section 8.3.
///
/// The four request pseudo-headers are collected in order, rejecting a
/// pseudo-header after a regular field, a duplicate, and an unknown name.
/// Every regular field is handed to `on_regular`, which applies the endpoint's
/// field grammar and framing rules.
pub fn scan_pseudo<'a, E, I>(
  field_li: I,
  mut on_regular: impl FnMut(&'a [u8], &'a [u8]) -> Result<(), E>,
) -> Result<Pseudo<'a>, FieldErr<E>>
where
  I: IntoIterator<Item = (&'a [u8], &'a [u8])>,
{
  let mut pseudo = Pseudo::default();
  let mut regular = false;
  for (name, val) in field_li {
    let Some(rest) = name.strip_prefix(b":") else {
      regular = true;
      on_regular(name, val).map_err(FieldErr::Regular)?;
      continue;
    };
    if regular {
      return Err(FieldErr::Order);
    }
    let slot = match rest {
      b"method" => &mut pseudo.method,
      b"scheme" => &mut pseudo.scheme,
      b"path" => &mut pseudo.path,
      b"authority" => &mut pseudo.authority,
      _ => return Err(FieldErr::Unknown),
    };
    if slot.replace(val).is_some() {
      return Err(FieldErr::Duplicate);
    }
  }
  Ok(pseudo)
}

/// Why a request pseudo-header set is not a legal HTTP/2 or HTTP/3 request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PseudoReqErr {
  /// `:method` is absent.
  MissingMethod,
  /// `:method` is not an RFC 9110 token.
  BadMethod,
  /// `:scheme` is absent on a non-CONNECT request.
  MissingScheme,
  /// `:scheme` is not an RFC 9110 token.
  BadScheme,
  /// `:path` is absent on a non-CONNECT request.
  MissingPath,
  /// `:path` is not a legal path or asterisk form.
  BadPath,
  /// `:authority` is absent on a CONNECT request.
  MissingAuthority,
  /// `:authority` is not a legal authority.
  BadAuthority,
  /// A CONNECT request carries `:scheme` or `:path`.
  BadConnect,
}

/// Validates the semantics of one request pseudo-header set.
///
/// The wire shape (order, duplicates, unknown names) is already checked by
/// [`scan_pseudo`]. RFC 9113 section 8.3.1 requires `:method`, `:scheme` and
/// `:path` on a normal request, with an optional `:authority`; CONNECT carries
/// only `:method` and `:authority`. The validated method is returned so the
/// caller does not repeat the token check.
pub fn validate_request_pseudo<'a>(pseudo: &Pseudo<'a>) -> Result<&'a [u8], PseudoReqErr> {
  let method = pseudo.method.ok_or(PseudoReqErr::MissingMethod)?;
  if !is_token(method) {
    return Err(PseudoReqErr::BadMethod);
  }
  if method == b"CONNECT" {
    let authority = pseudo.authority.ok_or(PseudoReqErr::MissingAuthority)?;
    if pseudo.scheme.is_some() || pseudo.path.is_some() || !valid_authority(authority) {
      return Err(PseudoReqErr::BadConnect);
    }
    return Ok(method);
  }
  let scheme = pseudo.scheme.ok_or(PseudoReqErr::MissingScheme)?;
  let path = pseudo.path.ok_or(PseudoReqErr::MissingPath)?;
  if !is_token(scheme) {
    return Err(PseudoReqErr::BadScheme);
  }
  if !valid_path(path) {
    return Err(PseudoReqErr::BadPath);
  }
  if let Some(authority) = pseudo.authority
    && !valid_authority(authority)
  {
    return Err(PseudoReqErr::BadAuthority);
  }
  Ok(method)
}
