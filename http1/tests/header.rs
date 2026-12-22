//! `HeaderView` text access, lookup order and bounds.

use hio_http1::{HeaderSpan, HeaderView, Span, field_split};

/// Head with a start line and four field lines.
static RAW: &[u8] =
  b"GET /a?b HTTP/1.1\r\nHost: Example.COM\r\nX-Dup: 1\r\nX-Dup: 2\r\nX-Empty: \r\n\r\n";

fn span(raw: &[u8], sub: &[u8]) -> Span {
  let start = sub.as_ptr() as usize - raw.as_ptr() as usize;
  assert!(start + sub.len() <= raw.len());
  Span::new(start, start + sub.len()).unwrap()
}

fn line<'a>(raw: &'a [u8], needle: &[u8]) -> &'a [u8] {
  let at = raw
    .windows(needle.len())
    .position(|window| window == needle)
    .unwrap();
  &raw[at..at + needle.len()]
}

fn field_span(raw: &[u8], line: &[u8]) -> HeaderSpan {
  let field = field_split(line).unwrap();
  HeaderSpan {
    name: span(raw, field.name),
    val: span(raw, field.val),
  }
}

#[test]
fn text_lookup_and_bounds() {
  let span_li = [
    field_span(RAW, line(RAW, b"Host: Example.COM")),
    field_span(RAW, line(RAW, b"X-Dup: 1")),
    field_span(RAW, line(RAW, b"X-Dup: 2")),
    field_span(RAW, line(RAW, b"X-Empty: ")),
  ];
  // SAFETY: every span was split from `RAW`, whose bytes are all ASCII and
  // therefore valid UTF-8.
  let view = unsafe { HeaderView::new(RAW, &span_li) };

  assert_eq!(view.text(span(RAW, &RAW[..3])), "GET");
  assert_eq!(view.header("host"), Some("Example.COM"));
  assert_eq!(view.header("HOST"), Some("Example.COM"));
  assert_eq!(view.header("missing"), None);

  let val_li: Vec<_> = view.header_all("x-dup").collect();
  assert_eq!(val_li, ["1", "2"]);
  assert_eq!(view.header_all("x-dup").count(), 2);
  assert_eq!(view.header_all("host").collect::<Vec<_>>(), ["Example.COM"]);
  assert_eq!(view.header_all("missing").count(), 0);

  assert_eq!(view.field(0), Some(("Host", "Example.COM")));
  assert_eq!(view.field(2), Some(("X-Dup", "2")));
  assert_eq!(view.field(3), Some(("X-Empty", "")));
  assert_eq!(view.field(4), None);
  assert_eq!(view.field(u32::MAX), None);

  let name_li: Vec<_> = view.field_li().map(|(name, _)| name).collect();
  assert_eq!(name_li, ["Host", "X-Dup", "X-Dup", "X-Empty"]);
  assert_eq!(view.field_li().count(), 4);
}
