//! Span-backed header text and lookup shared by the client and server parsers.
//!
//! A parsed head keeps one backing buffer and a list of [`HeaderSpan`]s. Both
//! directions need the same span-to-text conversion and the same
//! case-insensitive first/all lookup, so the buffer pairing invariant and the
//! UTF-8 contract live here instead of in each protocol layer.

use core::str::from_utf8;

use crate::{HeaderSpan, Span};

/// Borrowed view over the backing bytes and field spans of one parsed head.
#[derive(Debug, Clone, Copy)]
pub struct HeaderView<'a> {
  /// Backing storage of every span.
  raw: &'a [u8],
  /// Field spans into `raw`, in wire order.
  span_li: &'a [HeaderSpan],
}

impl<'a> HeaderView<'a> {
  /// Builds a view over the buffer and spans of one parsed head.
  ///
  /// # Safety
  ///
  /// Every span in `span_li` must come from a scan of `raw` that validated the
  /// bytes it recorded as UTF-8. The head parsers satisfy this by keeping the
  /// spans and the buffer that produced them together.
  #[inline]
  pub const unsafe fn new(raw: &'a [u8], span_li: &'a [HeaderSpan]) -> Self {
    Self { raw, span_li }
  }

  /// Text of one start-line span recorded by the head that owns this view.
  ///
  /// Start-line spans are not part of `span_li`, so this validates the bytes
  /// instead of relying on [`HeaderView::new`]'s contract. The scan already
  /// checked them, so the check never fails in practice; it keeps the method
  /// safe even if a caller passes a span that did not come from this scan.
  ///
  /// # Panics
  ///
  /// Panics if `span` lies outside `raw` or covers bytes that are not UTF-8.
  #[inline]
  pub fn text(&self, span: Span) -> &'a str {
    let Ok(s) = from_utf8(span.of(self.raw)) else {
      panic!("head span is valid UTF-8");
    };
    s
  }

  /// Name and trimmed value of the field at `idx` in wire order.
  ///
  /// `known` slots in the head parsers store these indices instead of spans,
  /// so the lookup stays bounds-checked and needs no `unsafe` at the call site.
  #[inline]
  pub fn field(&self, idx: u32) -> Option<(&'a str, &'a str)> {
    let span = *self.span_li.get(usize::try_from(idx).ok()?)?;
    // SAFETY: the span comes from `span_li`, and `new` requires every recorded
    // span to be valid UTF-8 in `raw`.
    Some(unsafe {
      (
        span.name.text_unchecked(self.raw),
        span.val.text_unchecked(self.raw),
      )
    })
  }

  /// Name and trimmed value of every field, in wire order.
  #[inline]
  pub fn field_li(self) -> impl Iterator<Item = (&'a str, &'a str)> + 'a {
    let raw = self.raw;
    self.span_li.iter().map(move |span| {
      // SAFETY: as in `field`, every span comes from a scan of `raw`.
      unsafe { (span.name.text_unchecked(raw), span.val.text_unchecked(raw)) }
    })
  }

  /// First value of the field named `name`, compared case-insensitively.
  #[inline]
  pub fn header(&self, name: &str) -> Option<&'a str> {
    self
      .field_li()
      .find(|(field, _)| field.eq_ignore_ascii_case(name))
      .map(|(_, val)| val)
  }

  /// Every value of the field named `name`, compared case-insensitively.
  #[inline]
  pub fn header_all<'n>(self, name: &'n str) -> impl Iterator<Item = &'a str> + 'a
  where
    'n: 'a,
  {
    self
      .field_li()
      .filter(move |(field, _)| field.eq_ignore_ascii_case(name))
      .map(|(_, val)| val)
  }
}
