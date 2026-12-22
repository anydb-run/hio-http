//! Redirect resolution and replay decisions.

use std::borrow::Cow;

use hio_http_base::grammar::scheme_prefix_len;
use hio_trait::Clock;

use super::{
  ReqDriver,
  request::{Body, HeaderLi, Method, Request},
  response::Response,
};
use crate::{
  auth::{SmolAuth, parse_url},
  error::{ReqError, Result, is_stale_kind},
};

/// Redirect status codes the client follows.
const REDIRECT_LI: [u16; 5] = [301, 302, 303, 307, 308];

/// Status and `Location` of a response a client may follow.
pub(super) fn redirect_status<D: ReqDriver, C: Clock + 'static>(
  resp: &Response<D, C>,
) -> Option<(u16, &str)> {
  let status = resp.status.as_u16();
  if !REDIRECT_LI.contains(&status) {
    return None;
  }
  resp.header("location").map(|location| (status, location))
}

/// Rewrites `req` into the request that follows one redirect, in place.
///
/// `307` and `308` keep the method and the body. `301` and `302` keep both for
/// every method except `POST`, which becomes a body-less `GET`. `303` becomes a
/// body-less `GET` unless the method is `HEAD`. Dropped bodies also drop the
/// fields that described them, so the new request never advertises bytes it
/// does not carry.
///
/// Returns `false` and leaves `req` untouched when the hop cannot be replayed,
/// such as a `307` whose body is an open file.
pub(super) fn redirect_apply<D: ReqDriver>(
  req: &mut Request<'_, D>,
  status: u16,
  location: &str,
) -> bool {
  let Ok((auth, target)) = redirect_target(&req.auth, req.target(), location) else {
    return false;
  };
  let cross_origin = auth != req.auth;
  let keep_body = match status {
    307 | 308 => true,
    301 | 302 => req.method != Method::Post,
    _ => false,
  };
  if keep_body {
    if matches!(&req.body, Body::File { .. }) {
      return false;
    }
  } else {
    req.method = if (status == 303 && req.method != Method::Head)
      || (matches!(status, 301 | 302) && req.method == Method::Post)
    {
      Method::Get
    } else {
      req.method
    };
    req.method_raw = None;
    req.body = Body::Empty;
  }
  req.auth = auth;
  req.target = Cow::Owned(target);
  if cross_origin {
    strip_origin_header(&mut req.header_li);
  }
  if !keep_body {
    strip_body_header(&mut req.header_li);
  }
  true
}

/// Removes credentials and the old `Host` before a cross-origin redirect.
fn strip_origin_header<'a>(header_li: &mut HeaderLi<'a>) {
  header_li.retain(|pair| {
    !matches!(
      pair.name.as_ref(),
      "authorization" | "proxy-authorization" | "cookie" | "host"
    )
  });
}

/// Whether `name` describes a request body.
fn is_body_field(name: &str) -> bool {
  matches!(
    name,
    "content-length"
      | "content-type"
      | "content-encoding"
      | "content-language"
      | "content-location"
      | "transfer-encoding"
  )
}

/// Removes every field that describes a dropped request body.
fn strip_body_header<'a>(header_li: &mut HeaderLi<'a>) {
  header_li.retain(|pair| !is_body_field(&pair.name));
}

/// Resolves one `Location` value against the current request.
fn redirect_target(auth: &SmolAuth, current: &str, location: &str) -> Result<(SmolAuth, String)> {
  let absolute = scheme_prefix_len(location.as_bytes()).is_some();
  if absolute {
    let (auth, target) = parse_url(location)?;
    return Ok((auth, normalize_target(target)));
  }
  // Any other absolute URI, such as `ftp://`, cannot be followed by this
  // client; reporting the location as unusable keeps the caller from mangling
  // the target into a relative merge.
  if has_scheme_prefix(location) {
    return Err(ReqError::InvalidUrl(
      "redirect location is not http or https",
    ));
  }
  // A network-path reference borrows the scheme of the current request.
  if let Some(rest) = location.strip_prefix("//") {
    let raw = format!("{}://{rest}", auth.scheme().as_str());
    let (auth, target) = parse_url(&raw)?;
    return Ok((auth, normalize_target(target)));
  }
  // An empty or fragment-only reference keeps the whole current target; a
  // fragment never reaches the wire.
  if location.is_empty() || location.starts_with('#') {
    return Ok((auth.clone(), current.into()));
  }
  // A query-only reference keeps the current path. Its fragment never reaches
  // the wire, so it is stripped before the query is appended.
  if location.starts_with('?') {
    let path = target_path(current);
    let query = strip_fragment(location);
    let mut out = String::with_capacity(path.len() + query.len());
    out.push_str(path);
    out.push_str(query);
    return Ok((auth.clone(), out));
  }
  if location.starts_with('/') {
    return Ok((auth.clone(), normalize_target(strip_fragment(location))));
  }
  // A relative path reference is merged with the directory of the target.
  let base = target_path(current);
  let dir = match base.rfind('/') {
    Some(pos) => &base[..=pos],
    None => "/",
  };
  let joined = format!("{dir}{location}");
  Ok((auth.clone(), normalize_target(strip_fragment(&joined))))
}

/// Whether `target` opens with a URI scheme, per RFC 3986 appendix A.
fn has_scheme_prefix(target: &str) -> bool {
  let Some(pos) = target.find(':') else {
    return false;
  };
  let mut char_iter = target[..pos].chars();
  matches!(char_iter.next(), Some(first) if first.is_ascii_alphabetic())
    && char_iter.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, '+' | '-' | '.'))
}

/// Whether a pooled connection failed before the peer sent any response byte.
///
/// Only these failures are safe to replay on a fresh connection: the request may
/// have been written, but the peer closed the socket instead of answering, which
/// is what an idle keep-alive connection looks like after the server timed it
/// out.
pub(super) fn stale_conn_err(err: &ReqError) -> bool {
  match err {
    ReqError::UnexpectedEof => true,
    ReqError::Io(err) => is_stale_kind(err.kind()),
    _ => false,
  }
}

/// Removes the fragment of a request target.
fn strip_fragment(target: &str) -> &str {
  match target.find('#') {
    Some(idx) => &target[..idx],
    None => target,
  }
}

/// The path of an origin-form target, without its query.
fn target_path(target: &str) -> &str {
  target.split_once('?').map_or(target, |(path, _)| path)
}

/// Resolves an origin-form target.
///
/// The path goes through [`remove_dot_segments`], an empty path becomes `/` as
/// RFC 9112 §3.2.1 requires, and the query is appended verbatim.
fn normalize_target(target: &str) -> String {
  let (path, query) = match target.split_once('?') {
    Some((path, query)) => (path, Some(query)),
    None => (target, None),
  };
  let mut out = remove_dot_segments(path);
  if out.is_empty() {
    out.push('/');
  }
  if let Some(query) = query {
    out.push('?');
    out.push_str(query);
  }
  out
}

/// Removes dot segments from `path` exactly as RFC 3986 §5.2.4 does.
///
/// Empty segments survive (`//a` stays `//a`), and a trailing `.` or `..`
/// leaves a trailing slash behind, because the algorithm replaces the removed
/// prefix with `/` and then moves that slash to the output.
fn remove_dot_segments(path: &str) -> String {
  let mut input = path;
  let mut out = String::with_capacity(path.len());
  while !input.is_empty() {
    if let Some(rest) = input.strip_prefix("../") {
      input = rest;
    } else if let Some(rest) = input.strip_prefix("./") {
      input = rest;
    } else if input.starts_with("/./") {
      // Replacing the three-byte prefix with `/` keeps the slash at index 1.
      input = &input[2..];
    } else if input == "/." {
      input = "/";
    } else if input.starts_with("/../") {
      // Replacing the four-byte prefix with `/` keeps the slash at index 2.
      input = &input[3..];
      pop_segment(&mut out);
    } else if input == "/.." {
      pop_segment(&mut out);
      input = "/";
    } else if input == "." || input == ".." {
      input = "";
    } else {
      let (seg, rest) = input.split_at(segment_end(input));
      out.push_str(seg);
      input = rest;
    }
  }
  out
}

/// Returns the end offset of the first path segment of `input`.
///
/// The segment carries a leading `/` when present and stops before the next
/// `/`, so a doubled slash yields an empty segment instead of collapsing.
fn segment_end(input: &str) -> usize {
  let from = usize::from(input.starts_with('/'));
  input[from..]
    .find('/')
    .map_or(input.len(), |idx| idx + from)
}

/// Drops the last segment of `out` and its leading `/`, per RFC 3986 §5.2.4.
fn pop_segment(out: &mut String) {
  if out.ends_with('/') {
    // The trailing slash is the leading slash of the emptied segment.
    out.pop();
  } else if let Some(pos) = out.rfind('/') {
    out.truncate(pos);
  } else {
    out.clear();
  }
}
