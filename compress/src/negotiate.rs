//! RFC 9110 §12.5.3 `Accept-Encoding` negotiation.
//!
//! The negotiator makes one pass over the peer's field values and keeps only
//! stack state: one weight slot per server preference plus one slot for `*`.
//! A malformed element is skipped, never fatal, because the field is
//! untrusted input; the returned coding is always an element of `pref_li`.

use alloc::vec::Vec;

use crate::encoding::{Encoding, is_token, trim_ows};

/// Weight of an acceptable coding, in thousandths.
const Q_FULL: i16 = 1000;
/// Maximum number of server preferences recorded on the stack.
pub const NEGOTIATE_MAX_PREF: usize = 32;

/// Picks the client's most preferred coding that the server also offers.
///
/// `header_val_li` holds every `Accept-Encoding` field value in arrival order
/// (a peer may split one logical list over several fields). `pref_li` is the
/// server's order, best first.
///
/// Rules:
///
/// - An explicit coding overrides `*` for that coding, including `q=0`.
/// - `*` never becomes the result: it only assigns a weight to every offered
///   coding that has no explicit element, and the first offered coding with
///   that weight wins.
/// - `q=0` rejects a coding; a malformed parameter, token or `q` value skips
///   that element.
/// - Equal weights are decided by `pref_li` order.
///
/// Returns `None` when no offered coding is acceptable. Callers that may fall
/// back to an untransformed response should include [`Encoding::Identity`] in
/// `pref_li`.
///
/// Preferences past [`NEGOTIATE_MAX_PREF`] are ignored to keep the state on
/// the stack.
#[must_use]
pub fn negotiate_accept_encoding(
  header_val_li: &[&[u8]],
  pref_li: &[Encoding],
) -> Option<Encoding> {
  negotiate_iter(header_val_li.iter().copied(), pref_li)
}

/// Negotiates over `Accept-Encoding` field values in arrival order.
///
/// Applies the rules of [`negotiate_accept_encoding`] in one pass without
/// collecting the fields into a temporary slice.
#[must_use]
pub fn negotiate_iter<'a>(
  header_val_li: impl IntoIterator<Item = &'a [u8]>,
  pref_li: &[Encoding],
) -> Option<Encoding> {
  let pref_cnt = pref_li.len().min(NEGOTIATE_MAX_PREF);
  if pref_cnt == 0 {
    return None;
  }
  let mut explicit = [-1i16; NEGOTIATE_MAX_PREF];
  let mut wildcard = -1i16;
  for value in header_val_li {
    for elem in value.split(|byte| *byte == b',') {
      parse_elem(elem, pref_li, pref_cnt, &mut explicit, &mut wildcard);
    }
  }
  let mut best_q = 0;
  let mut best = None;
  for (idx, slot) in explicit.iter().enumerate().take(pref_cnt) {
    let q = if *slot >= 0 { *slot } else { wildcard };
    if q > best_q {
      best_q = q;
      best = Some(idx);
    }
  }
  best.map(|idx| pref_li[idx])
}

/// Parses one list element and records its weight, skipping invalid input.
fn parse_elem(
  elem: &[u8],
  pref_li: &[Encoding],
  pref_cnt: usize,
  explicit: &mut [i16; NEGOTIATE_MAX_PREF],
  wildcard: &mut i16,
) {
  let elem = trim_ows(elem);
  if elem.is_empty() {
    return;
  }
  let (coding, params) = match elem.iter().position(|byte| *byte == b';') {
    Some(semi) => (&elem[..semi], Some(&elem[semi + 1..])),
    None => (elem, None),
  };
  let coding = trim_ows(coding);
  if !is_token(coding) {
    return;
  }
  let q = match params {
    Some(params) => {
      let Some(q) = parse_params(params) else {
        return;
      };
      q
    }
    None => Q_FULL,
  };
  if coding == b"*" {
    *wildcard = (*wildcard).max(q);
    return;
  }
  for (idx, pref) in pref_li.iter().enumerate().take(pref_cnt) {
    if coding.eq_ignore_ascii_case(pref.as_token().as_bytes()) {
      explicit[idx] = explicit[idx].max(q);
    }
  }
}

/// Parses the parameter list of one element, returning its `q` weight.
///
/// Only `q` is legal in `Accept-Encoding`. A missing `q`, a duplicate `q`, an
/// unknown parameter or a non-canonical value returns `None`.
fn parse_params(params: &[u8]) -> Option<i16> {
  let mut found = None;
  for part in params.split(|byte| *byte == b';') {
    let part = trim_ows(part);
    if part.is_empty() {
      continue;
    }
    let (name, value) = {
      let eq = part.iter().position(|byte| *byte == b'=')?;
      (trim_ows(&part[..eq]), trim_ows(&part[eq + 1..]))
    };
    if !name.eq_ignore_ascii_case(b"q") || found.is_some() {
      return None;
    }
    found = Some(parse_qvalue(value)?);
  }
  found
}

/// Parses an RFC 9110 `qvalue` into thousandths, rejecting non-canonical text.
fn parse_qvalue(value: &[u8]) -> Option<i16> {
  let (int, frac) = match value.iter().position(|byte| *byte == b'.') {
    Some(dot) => (&value[..dot], Some(&value[dot + 1..])),
    None => (value, None),
  };
  match int {
    b"0" => {
      let mut q = 0;
      if let Some(frac) = frac {
        if frac.len() > 3 || !frac.iter().all(u8::is_ascii_digit) {
          return None;
        }
        for (idx, digit) in frac.iter().enumerate() {
          q += i16::from(*digit - b'0') * [100, 10, 1][idx];
        }
      }
      Some(q)
    }
    b"1" => {
      if let Some(frac) = frac
        && (frac.len() > 3 || !frac.iter().all(|byte| *byte == b'0'))
      {
        return None;
      }
      Some(Q_FULL)
    }
    _ => None,
  }
}

/// Convenience wrapper for owned field values.
#[must_use]
pub fn negotiate_accept_encoding_owned(
  header_val_li: &[Vec<u8>],
  pref_li: &[Encoding],
) -> Option<Encoding> {
  negotiate_iter(header_val_li.iter().map(Vec::as_slice), pref_li)
}
