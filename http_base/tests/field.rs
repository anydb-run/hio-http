//! Shared request pseudo-header semantics for HTTP/2 and HTTP/3.

use hio_http_base::field::{Pseudo, PseudoReqErr, validate_request_pseudo};

fn pseudo<'a>(
  method: Option<&'a [u8]>,
  scheme: Option<&'a [u8]>,
  path: Option<&'a [u8]>,
  authority: Option<&'a [u8]>,
) -> Pseudo<'a> {
  Pseudo {
    method,
    scheme,
    path,
    authority,
  }
}

#[test]
fn normal_request_requires_method_scheme_and_path() {
  assert_eq!(
    validate_request_pseudo(&pseudo(Some(b"GET"), Some(b"https"), Some(b"/a"), None)),
    Ok(&b"GET"[..])
  );
  assert_eq!(
    validate_request_pseudo(&pseudo(Some(b"GET"), Some(b"https"), Some(b"*"), None)),
    Ok(&b"GET"[..])
  );
  assert_eq!(
    validate_request_pseudo(&pseudo(None, Some(b"https"), Some(b"/a"), None)),
    Err(PseudoReqErr::MissingMethod)
  );
  assert_eq!(
    validate_request_pseudo(&pseudo(Some(b"G ET"), Some(b"https"), Some(b"/a"), None)),
    Err(PseudoReqErr::BadMethod)
  );
  assert_eq!(
    validate_request_pseudo(&pseudo(Some(b"GET"), None, Some(b"/a"), None)),
    Err(PseudoReqErr::MissingScheme)
  );
  assert_eq!(
    validate_request_pseudo(&pseudo(Some(b"GET"), Some(b"ht tps"), Some(b"/a"), None)),
    Err(PseudoReqErr::BadScheme)
  );
  assert_eq!(
    validate_request_pseudo(&pseudo(Some(b"GET"), Some(b"https"), None, None)),
    Err(PseudoReqErr::MissingPath)
  );
  assert_eq!(
    validate_request_pseudo(&pseudo(Some(b"GET"), Some(b"https"), Some(b"a"), None)),
    Err(PseudoReqErr::BadPath)
  );
  assert_eq!(
    validate_request_pseudo(&pseudo(
      Some(b"GET"),
      Some(b"https"),
      Some(b"/a"),
      Some(b"bad host"),
    )),
    Err(PseudoReqErr::BadAuthority)
  );
}

#[test]
fn connect_carries_only_method_and_authority() {
  assert_eq!(
    validate_request_pseudo(&pseudo(
      Some(b"CONNECT"),
      None,
      None,
      Some(b"example.com:443"),
    )),
    Ok(&b"CONNECT"[..])
  );
  assert_eq!(
    validate_request_pseudo(&pseudo(Some(b"CONNECT"), None, None, None)),
    Err(PseudoReqErr::MissingAuthority)
  );
  assert_eq!(
    validate_request_pseudo(&pseudo(
      Some(b"CONNECT"),
      Some(b"https"),
      None,
      Some(b"example.com:443"),
    )),
    Err(PseudoReqErr::BadConnect)
  );
  assert_eq!(
    validate_request_pseudo(&pseudo(
      Some(b"CONNECT"),
      None,
      Some(b"/a"),
      Some(b"example.com:443"),
    )),
    Err(PseudoReqErr::BadConnect)
  );
  assert_eq!(
    validate_request_pseudo(&pseudo(Some(b"CONNECT"), None, None, Some(b"bad host"),)),
    Err(PseudoReqErr::BadConnect)
  );
}
