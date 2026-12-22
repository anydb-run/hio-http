//! Request head parsing and sender-side validation share one rule set.

use hio_buf::LocalBuf;
use hio_h3::{
  Error, HeaderField, RequestHead, ResponseHead, response_from_field, trailer_from_field,
};

/// One pseudo-header set plus its regular fields.
#[derive(Clone, Copy)]
struct Case<'a> {
  method: &'a str,
  scheme: Option<&'a str>,
  authority: Option<&'a str>,
  path: Option<&'a str>,
  extra: &'a [(&'a str, &'a str)],
}

impl Case<'_> {
  /// Flattens the case into the wire field order.
  fn field_li(&self) -> Vec<HeaderField> {
    let mut field_li = vec![HeaderField::new(
      b":method".to_vec(),
      self.method.as_bytes().to_vec(),
    )];
    for (name, value) in [
      (":scheme", self.scheme),
      (":authority", self.authority),
      (":path", self.path),
    ] {
      if let Some(value) = value {
        field_li.push(HeaderField::new(
          name.as_bytes().to_vec(),
          value.as_bytes().to_vec(),
        ));
      }
    }
    field_li.extend(
      self
        .extra
        .iter()
        .map(|(name, value)| HeaderField::new(name.as_bytes().to_vec(), value.as_bytes().to_vec())),
    );
    field_li
  }

  /// Builds the owned head the client validates before sending.
  fn head(&self) -> RequestHead {
    RequestHead {
      method: LocalBuf::copy_from_slice(self.method.as_bytes()),
      scheme: self
        .scheme
        .map(|value| LocalBuf::copy_from_slice(value.as_bytes())),
      authority: self
        .authority
        .map(|value| LocalBuf::copy_from_slice(value.as_bytes())),
      path: self
        .path
        .map(|value| LocalBuf::copy_from_slice(value.as_bytes())),
      field_li: self
        .extra
        .iter()
        .map(|(name, value)| HeaderField::new(name.as_bytes().to_vec(), value.as_bytes().to_vec()))
        .collect(),
      content_length: None,
    }
  }
}

const GET: Case<'static> = Case {
  method: "GET",
  scheme: Some("https"),
  authority: Some("example.com"),
  path: Some("/"),
  extra: &[],
};

/// Regular fields whose value carries surrounding OWS, which RFC 9114
/// section 4.1.2 treats as malformed.
const OWS_EXTRA_LI: [&[(&str, &str)]; 4] = [
  &[("x-test", " v ")],
  &[("x-test", "\tv\t")],
  &[("host", " example.com ")],
  &[("content-length", " 5 ")],
];

#[test]
fn legal_head_passes_both_paths() {
  let case = GET;
  assert!(RequestHead::from_field(case.field_li(), usize::MAX).is_ok());
  assert!(case.head().validate().is_ok());
}

#[test]
fn pseudo_header_value_moves_without_copy() {
  // A path longer than the inline capacity lives in a heap block, so its
  // address must survive the move into the head.
  let path = LocalBuf::copy_from_slice(b"/path/longer/than/the/inline/cap");
  let want = path.as_slice().as_ptr();
  let field_li = vec![
    HeaderField::new(b":method".as_slice(), LocalBuf::from_static(b"GET")),
    HeaderField::new(b":scheme".as_slice(), LocalBuf::from_static(b"https")),
    HeaderField::new(
      b":authority".as_slice(),
      LocalBuf::from_static(b"example.com"),
    ),
    HeaderField::new(b":path".as_slice(), path),
  ];
  let head = RequestHead::from_field(field_li, usize::MAX).expect("valid head");
  assert_eq!(head.path.as_deref().expect(":path").as_ptr(), want);
}

#[test]
fn invalid_heads_fail_both_paths_with_the_same_category() {
  let cases = [
    // Missing :scheme on a non-CONNECT request.
    Case {
      scheme: None,
      ..GET
    },
    // Path must start with `/` or be `*`.
    Case {
      path: Some("x"),
      ..GET
    },
    // Path carries a space.
    Case {
      path: Some("/a b"),
      ..GET
    },
    // `http` needs a non-empty authority.
    Case {
      authority: Some(""),
      path: Some("/"),
      ..GET
    },
    // `:authority` carries CRLF.
    Case {
      authority: Some("bad\r\n"),
      ..GET
    },
    // CONNECT cannot carry :scheme or :path.
    Case {
      method: "CONNECT",
      scheme: Some("https"),
      path: None,
      ..GET
    },
    // Non-token method.
    Case {
      method: "GE T",
      ..GET
    },
    // Connection-specific field.
    Case {
      extra: &[("connection", "close")],
      ..GET
    },
    // `te` other than `trailers`.
    Case {
      extra: &[("te", "gzip")],
      ..GET
    },
    // Uppercase field name.
    Case {
      extra: &[("X-Test", "v")],
      ..GET
    },
  ];
  for case in cases {
    let parsed = RequestHead::from_field(case.field_li(), usize::MAX);
    assert!(
      matches!(parsed, Err(Error::Head(_))),
      "from_field accepted {:?}",
      case.method
    );
    let validated = case.head().validate();
    assert!(
      matches!(validated, Err(Error::Head(_))),
      "validate accepted {:?}",
      case.method
    );
  }
}

#[test]
fn ows_fields_are_rejected_on_both_paths() {
  for extra in OWS_EXTRA_LI {
    let case = Case { extra, ..GET };
    assert!(
      matches!(
        RequestHead::from_field(case.field_li(), usize::MAX),
        Err(Error::Head(_))
      ),
      "from_field accepted {extra:?}"
    );
    assert!(
      matches!(case.head().validate(), Err(Error::Head(_))),
      "validate accepted {extra:?}"
    );
  }

  // The response direction of the client shares the same value rule.
  let field_li = vec![
    HeaderField::new(b":status".to_vec(), b"200".to_vec()),
    HeaderField::new(b"x-test".to_vec(), b" v ".to_vec()),
  ];
  assert!(matches!(
    response_from_field(field_li, usize::MAX),
    Err(Error::Head(_))
  ));
  assert!(matches!(
    ResponseHead::new(200)
      .header("x-test", b" v ".to_vec())
      .validate(),
    Err(Error::Head(_))
  ));
}

#[test]
fn authority_is_checked_against_the_shared_grammar() {
  // Values rejected by the HTTP/2 `valid_authority` byte set.
  for authority in ["a b", "a/b", "a\"b", "例.com"] {
    let case = Case {
      authority: Some(authority),
      ..GET
    };
    assert!(
      matches!(
        RequestHead::from_field(case.field_li(), usize::MAX),
        Err(Error::Head(_))
      ),
      "from_field accepted :authority {authority:?}"
    );
    assert!(
      matches!(case.head().validate(), Err(Error::Head(_))),
      "validate accepted :authority {authority:?}"
    );
  }
  // Legal authorities keep passing on both paths.
  for authority in [
    "example.test",
    "example.test:8443",
    "[::1]:443",
    "user@example.test",
  ] {
    let case = Case {
      authority: Some(authority),
      ..GET
    };
    assert!(
      RequestHead::from_field(case.field_li(), usize::MAX).is_ok(),
      "from_field rejected :authority {authority:?}"
    );
    assert!(
      case.head().validate().is_ok(),
      "validate rejected :authority {authority:?}"
    );
  }
  // An empty `:authority` is rejected for CONNECT and regular requests alike.
  for method in ["GET", "CONNECT"] {
    let case = Case {
      method,
      scheme: (method == "GET").then_some("https"),
      authority: Some(""),
      path: (method == "GET").then_some("/"),
      ..GET
    };
    assert!(
      matches!(
        RequestHead::from_field(case.field_li(), usize::MAX),
        Err(Error::Head(_))
      ),
      "from_field accepted an empty :authority for {method}"
    );
    assert!(
      matches!(case.head().validate(), Err(Error::Head(_))),
      "validate accepted an empty :authority for {method}"
    );
  }
}

#[test]
fn duplicate_pseudo_header_fails_both_paths() {
  let case = GET;
  let mut field_li = case.field_li();
  field_li.push(HeaderField::new(b":method".to_vec(), b"GET".to_vec()));
  assert!(matches!(
    RequestHead::from_field(field_li, usize::MAX),
    Err(Error::Head(_))
  ));
  // The client stores pseudo-headers as struct fields, so a repeated
  // pseudo-header can only reach `validate` through the regular field list.
  let mut head = case.head();
  head
    .field_li
    .push(HeaderField::new(b":method".to_vec(), b"GET".to_vec()));
  assert!(matches!(head.validate(), Err(Error::Head(_))));
}

#[test]
fn content_length_field_must_match_the_declared_length() {
  let mut head = GET.head();
  head
    .field_li
    .push(HeaderField::new(b"content-length".to_vec(), b"5".to_vec()));
  head.content_length = Some(5);
  assert!(head.validate().is_ok());

  head.content_length = Some(6);
  assert!(matches!(head.validate(), Err(Error::Head(_))));

  head.content_length = None;
  assert!(matches!(head.validate(), Err(Error::Head(_))));
}

#[test]
fn non_ascii_path_is_rejected() {
  let mut field_li = GET.field_li();
  field_li
    .iter_mut()
    .find(|field| field.name.as_slice() == b":path")
    .expect(":path")
    .value = b"/\xff".to_vec().into();
  assert!(matches!(
    RequestHead::from_field(field_li, usize::MAX),
    Err(Error::Head(_))
  ));

  let mut head = GET.head();
  head.path = Some(LocalBuf::copy_from_slice(b"/\xff"));
  assert!(matches!(head.validate(), Err(Error::Head(_))));
}

#[test]
fn response_validate_matches_the_receive_rules() {
  let ok = ResponseHead::new(204)
    .header("set-cookie", b"a=b".to_vec())
    .header("content-type", b"text/plain".to_vec())
    .header("x-custom", b"value".to_vec());
  assert!(ok.validate().is_ok());

  for head in [
    ResponseHead::new(700),
    ResponseHead::new(200).header("connection", b"close".to_vec()),
    ResponseHead::new(200).header("X-Upper", b"1".to_vec()),
    ResponseHead::new(200).header("x", b"bad\r\nvalue".to_vec()),
    ResponseHead::new(200)
      .header("content-length", b"1".to_vec())
      .header("content-length", b"1".to_vec()),
    ResponseHead::new(200).header("transfer-encoding", b"chunked".to_vec()),
  ] {
    assert!(
      matches!(head.validate(), Err(Error::Head(_))),
      "validate accepted {head:?}"
    );
  }
}

#[test]
fn response_validate_leaves_the_head_untouched() {
  let head = ResponseHead::new(200)
    .header("x-custom", b"value".to_vec())
    .header("transfer-encoding", b"chunked".to_vec());
  let field_li = head.field_li.clone();
  assert!(matches!(head.validate(), Err(Error::Head(_))));
  assert_eq!(head.status, 200);
  assert_eq!(head.field_li, field_li);
}

#[test]
fn response_and_trailer_rules_cover_both_paths() {
  let field =
    |name: &str, value: &str| HeaderField::new(name.as_bytes().to_vec(), value.as_bytes().to_vec());
  let status = || HeaderField::new(b":status".to_vec(), b"200".to_vec());

  for (name, value) in [
    ("X-Upper", "v"),
    ("x", "bad\r\nvalue"),
    ("connection", "close"),
    ("transfer-encoding", "chunked"),
    ("te", "trailers"),
  ] {
    let field_li = vec![status(), field(name, value)];
    assert!(
      response_from_field(field_li, usize::MAX).is_err(),
      "response_from_field accepted {name}"
    );
    let head = ResponseHead::new(200).header(name.as_bytes().to_vec(), value.as_bytes().to_vec());
    assert!(
      matches!(head.validate(), Err(Error::Head(_))),
      "validate accepted {name}"
    );
  }

  let duplicated = vec![
    status(),
    field("content-length", "1"),
    field("content-length", "1"),
  ];
  assert!(response_from_field(duplicated, usize::MAX).is_err());
  assert!(matches!(
    ResponseHead::new(200)
      .header("content-length", b"1".to_vec())
      .header("content-length", b"1".to_vec())
      .validate(),
    Err(Error::Head(_))
  ));

  for name in ["content-length", "host", "te", "connection"] {
    assert!(
      trailer_from_field(vec![field(name, "v")], usize::MAX).is_err(),
      "trailer_from_field accepted {name}"
    );
  }
  assert!(trailer_from_field(vec![field("x-checksum", "v")], usize::MAX).is_ok());
}

#[test]
fn invalid_content_length_fails_both_response_paths() {
  let field =
    |name: &str, value: &str| HeaderField::new(name.as_bytes().to_vec(), value.as_bytes().to_vec());
  let status = HeaderField::new(b":status".to_vec(), b"200".to_vec());
  for value in ["abc", "12x", "", "-1"] {
    assert!(
      matches!(
        response_from_field(
          vec![status.clone(), field("content-length", value)],
          usize::MAX
        ),
        Err(Error::Head(_))
      ),
      "response_from_field accepted content-length {value:?}"
    );
    assert!(
      matches!(
        ResponseHead::new(200)
          .header("content-length", value.as_bytes().to_vec())
          .validate(),
        Err(Error::Head(_))
      ),
      "validate accepted content-length {value:?}"
    );
  }
  let field_li = vec![status, field("content-length", "42")];
  let (code, header_li) = response_from_field(field_li, usize::MAX).expect("valid content-length");
  assert_eq!(code, 200);
  assert_eq!(header_li[0].value.as_slice(), b"42");
}
