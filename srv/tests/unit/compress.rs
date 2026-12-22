//! Compression decision table: negotiation, skip rules, `Vary` and `ETag`.

use std::borrow::Cow;

use hio_buf::LocalBuf;
use hio_http1::HeadScan;
use hio_sync::mpsc;

use super::*;
use crate::h1::{DEFAULT_MAX_FIELD_CNT, DEFAULT_MAX_HEAD_LEN, scan::HeadParse};

/// Parses one complete HTTP/1.1 head.
fn head(raw: &[u8]) -> RequestHead {
  let mut scan = HeadScan::new(
    HeadParse::new(),
    DEFAULT_MAX_HEAD_LEN,
    DEFAULT_MAX_FIELD_CNT,
  );
  let meta = scan.feed(raw).expect("valid head").expect("complete head");
  RequestHead::new(LocalBuf::copy_from_slice(&raw[..meta.head_len]), meta)
}

/// Empty response header list.
fn header_li() -> HeaderLi {
  HeaderLi::new()
}

/// Appends one field.
fn push(header_li: &mut HeaderLi, name: &'static str, val: &'static str) {
  header_li.push((Cow::Borrowed(name), Cow::Borrowed(val)));
}

/// First value of `name`.
fn field<'a>(header_li: &'a HeaderLi, name: &str) -> Option<&'a str> {
  header_li
    .iter()
    .find(|(key, _)| key.eq_ignore_ascii_case(name))
    .map(|(_, val)| val.as_ref())
}

/// Header list carrying one `Content-Type` value.
fn mime_li(val: &'static str) -> HeaderLi {
  let mut li = header_li();
  push(&mut li, "content-type", val);
  li
}

/// Number of cached one-shot encoders on this thread.
fn pool_one_shot_len() -> usize {
  POOL.with(|pool| pool.borrow().one_shot.len())
}

/// Empties the thread-local pool so a pool assertion starts from a known state.
///
/// A test harness that runs several tests on one thread would otherwise leave
/// encoders cached by an earlier test.
fn pool_clear() {
  POOL.with(|pool| {
    let mut pool = pool.borrow_mut();
    pool.one_shot.clear();
    pool.stream.clear();
  });
}

/// Compression input with an explicit negotiated coding.
fn comp(cfg: CompressCfg, accept: Encoding) -> RespCompress {
  RespCompress {
    cfg,
    accept: Some(accept),
    no_compress: false,
  }
}

#[test]
fn negotiation_prefers_zstd_then_br_then_gzip() {
  let cfg = CompressCfg::new();
  assert_eq!(
    accept_encoding(
      &head(b"GET / HTTP/1.1\r\nHost: x\r\nAccept-Encoding: gzip, deflate, br, zstd\r\n\r\n"),
      cfg
    ),
    Some(Encoding::Zstd)
  );
  assert_eq!(
    accept_encoding(
      &head(b"GET / HTTP/1.1\r\nHost: x\r\nAccept-Encoding: br, gzip\r\n\r\n"),
      cfg
    ),
    Some(Encoding::Br)
  );
  assert_eq!(
    accept_encoding(
      &head(b"GET / HTTP/1.1\r\nHost: x\r\nAccept-Encoding: zstd;q=0, gzip\r\n\r\n"),
      cfg
    ),
    Some(Encoding::Gzip)
  );
  assert_eq!(
    accept_encoding(&head(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n"), cfg),
    None
  );
}

#[test]
fn plan_skips_ineligible_responses() {
  let cfg = CompressCfg::new();
  let mut li = header_li();
  push(&mut li, "content-type", "image/png");
  assert_eq!(
    plan_response(
      StatusCode::OK,
      false,
      &mut li,
      comp(cfg, Encoding::Zstd),
      None
    ),
    None
  );

  let mut li = header_li();
  push(&mut li, "content-range", "bytes 0-1/2");
  assert_eq!(
    plan_response(
      StatusCode::OK,
      false,
      &mut li,
      comp(cfg, Encoding::Zstd),
      None
    ),
    None
  );

  let mut li = header_li();
  assert_eq!(
    plan_response(
      StatusCode::OK,
      false,
      &mut li,
      comp(cfg, Encoding::Zstd).with_no_compress(true),
      None
    ),
    None
  );

  let mut li = header_li();
  assert_eq!(
    plan_response(
      StatusCode::OK,
      false,
      &mut li,
      comp(cfg, Encoding::Zstd),
      Some(cfg.min_len - 1)
    ),
    None
  );

  // A HEAD response advertises the identity representation, so it carries no
  // coding and no dependency on `Accept-Encoding`.
  let mut li = header_li();
  assert_eq!(
    plan_response(
      StatusCode::OK,
      true,
      &mut li,
      comp(cfg, Encoding::Zstd),
      Some(4096)
    ),
    None
  );
  assert_eq!(field(&li, "vary"), None);

  // A partial response is a byte range of the identity form.
  let mut li = header_li();
  assert_eq!(
    plan_response(
      StatusCode::from_u16(206),
      false,
      &mut li,
      comp(cfg, Encoding::Zstd),
      Some(4096)
    ),
    None
  );

  // A handler that already named a coding is never encoded twice.
  let mut li = header_li();
  push(&mut li, "content-encoding", "gzip");
  assert_eq!(
    plan_response(
      StatusCode::OK,
      false,
      &mut li,
      comp(cfg, Encoding::Zstd),
      Some(4096)
    ),
    None
  );
  assert_eq!(field(&li, "content-encoding"), Some("gzip"));

  // `Cache-Control: no-transform` forbids re-coding a stored representation.
  let mut li = header_li();
  push(&mut li, "cache-control", "public, no-transform");
  assert_eq!(
    plan_response(
      StatusCode::OK,
      false,
      &mut li,
      comp(cfg, Encoding::Zstd),
      Some(4096)
    ),
    None
  );

  // An absent content type stays compressible.
  let mut li = header_li();
  assert_eq!(
    plan_response(
      StatusCode::OK,
      false,
      &mut li,
      comp(cfg, Encoding::Gzip),
      None
    ),
    Some(Encoding::Gzip)
  );
  assert_eq!(field(&li, "vary"), Some("accept-encoding"));
}

#[test]
fn plan_merges_vary_and_weakens_strong_etag() {
  let cfg = CompressCfg::new();
  let mut li = header_li();
  push(&mut li, "vary", "origin");
  push(&mut li, "etag", "\"abc\"");
  let encoding = plan_response(
    StatusCode::OK,
    false,
    &mut li,
    comp(cfg, Encoding::Gzip),
    Some(4096),
  );
  assert_eq!(encoding, Some(Encoding::Gzip));
  assert_eq!(field(&li, "vary"), Some("origin, accept-encoding"));
  mark_encoded(&mut li, Encoding::Gzip);
  assert_eq!(field(&li, "content-encoding"), Some("gzip"));
  assert_eq!(field(&li, "etag"), Some("W/\"abc\""));
}

#[test]
fn plan_keeps_existing_vary_accept_encoding() {
  let cfg = CompressCfg::new();
  let mut li = header_li();
  push(&mut li, "vary", "Accept-Encoding, origin");
  assert_eq!(
    plan_response(
      StatusCode::OK,
      false,
      &mut li,
      comp(cfg, Encoding::Br),
      None
    ),
    Some(Encoding::Br)
  );
  assert_eq!(field(&li, "vary"), Some("Accept-Encoding, origin"));
}

#[test]
fn vary_follows_negotiation_not_eligibility() {
  let cfg = CompressCfg::new();

  // An ineligible response never negotiates, so it keeps its headers as-is.
  let mut li = mime_li("image/png");
  assert_eq!(
    plan_response(
      StatusCode::OK,
      false,
      &mut li,
      comp(cfg, Encoding::Zstd),
      None
    ),
    None
  );
  assert_eq!(field(&li, "vary"), None);

  // A request that offered no coding still enters negotiation: the response is
  // a codable representation, so a shared cache must key on `Accept-Encoding`.
  let mut li = header_li();
  let identity = RespCompress {
    cfg,
    accept: None,
    no_compress: false,
  };
  assert_eq!(
    plan_response(StatusCode::OK, false, &mut li, identity, None),
    None
  );
  assert_eq!(field(&li, "vary"), Some("accept-encoding"));

  // A body below the threshold is never negotiated, so no `Vary` either.
  let mut li = header_li();
  assert_eq!(
    plan_response(
      StatusCode::OK,
      false,
      &mut li,
      comp(cfg, Encoding::Zstd),
      Some(cfg.min_len - 1)
    ),
    None
  );
  assert_eq!(field(&li, "vary"), None);

  // Encoding a body announces the dependency by itself.
  let mut li = header_li();
  mark_encoded(&mut li, Encoding::Br);
  assert_eq!(field(&li, "vary"), Some("accept-encoding"));
  assert_eq!(field(&li, "content-encoding"), Some("br"));
}

#[test]
fn vary_covers_requests_without_a_supported_coding() {
  let cfg = CompressCfg::new();
  let req_li = [
    &b"GET / HTTP/1.1\r\nHost: x\r\n\r\n"[..],
    &b"GET / HTTP/1.1\r\nHost: x\r\nAccept-Encoding: identity\r\n\r\n"[..],
    &b"GET / HTTP/1.1\r\nHost: x\r\nAccept-Encoding: deflate\r\n\r\n"[..],
  ];
  for raw in req_li {
    let head = head(raw);
    let req_comp = RespCompress::for_head(&head, cfg);
    assert_eq!(req_comp.accept, None, "no supported coding offered");
    let mut li = header_li();
    // A streaming response has no known length, so it always negotiates.
    assert_eq!(
      plan_response(StatusCode::OK, false, &mut li, req_comp, None),
      None
    );
    assert_eq!(field(&li, "vary"), Some("accept-encoding"));
  }
}

#[test]
fn no_vary_outside_negotiation() {
  let cfg = CompressCfg::new();

  // A known-short body is plain for every client, so its cache key is stable.
  let mut li = header_li();
  assert_eq!(
    plan_response(
      StatusCode::OK,
      false,
      &mut li,
      comp(cfg, Encoding::Zstd),
      Some(cfg.min_len - 1)
    ),
    None
  );
  assert_eq!(field(&li, "vary"), None);

  // Opaque media types, a handler opt-out and a disabled layer all skip it too.
  let mut li = mime_li("image/png");
  assert_eq!(
    plan_response(
      StatusCode::OK,
      false,
      &mut li,
      comp(cfg, Encoding::Zstd),
      None
    ),
    None
  );
  assert_eq!(field(&li, "vary"), None);

  let mut li = header_li();
  assert_eq!(
    plan_response(
      StatusCode::OK,
      false,
      &mut li,
      comp(cfg, Encoding::Zstd).with_no_compress(true),
      None
    ),
    None
  );
  assert_eq!(field(&li, "vary"), None);

  let mut li = header_li();
  assert_eq!(
    plan_response(
      StatusCode::OK,
      false,
      &mut li,
      comp(CompressCfg::disabled(), Encoding::Zstd),
      None
    ),
    None
  );
  assert_eq!(field(&li, "vary"), None);
}

#[test]
fn content_type_skip_ignores_ascii_case() {
  assert!(!content_type_skip(&mime_li("TEXT/PLAIN; charset=utf-8")));
  assert!(!content_type_skip(&mime_li("Image/Svg+Xml")));
  assert!(!content_type_skip(&mime_li("application/json")));
  assert!(content_type_skip(&mime_li("IMAGE/PNG")));
  assert!(content_type_skip(&mime_li("Audio/Mpeg")));
  assert!(content_type_skip(&mime_li("FONT/WOFF2")));
  assert!(content_type_skip(&mime_li("Application/Zstd")));
  assert!(content_type_skip(&mime_li("application/pdf; qs=1")));
  // An absent type stays compressible.
  assert!(!content_type_skip(&header_li()));
}

#[test]
fn drain_ready_stops_at_a_full_batch() {
  let cfg = CompressCfg::new().with_stream_batch_max(4);
  let mut coder = StreamCoder::new(Encoding::Zstd, cfg).expect("coder");
  let (tx, mut rx) = mpsc::channel(4);

  // The chunk already pushed fills the batch, so the queued one must stay.
  coder.push(b"abcd").expect("push");
  tx.try_send(LocalBuf::copy_from_slice(b"tail"))
    .expect("queue");
  assert!(coder.drain_ready(&mut rx).expect("drain"));
  assert_eq!(rx.len(), 1, "a full batch must not pull another chunk");

  // A partial batch still drains what the channel holds, up to the threshold.
  let mut coder = StreamCoder::new(Encoding::Zstd, cfg).expect("coder");
  coder.push(b"ab").expect("push");
  assert!(coder.drain_ready(&mut rx).expect("drain"));
  assert_eq!(rx.len(), 0, "the partial batch absorbed the queued chunk");

  // An empty channel reports that the batch is still open.
  let mut coder = StreamCoder::new(Encoding::Zstd, cfg).expect("coder");
  assert!(!coder.drain_ready(&mut rx).expect("drain"));
}

#[test]
fn pool_separates_codec_configs() {
  pool_clear();
  let fast = codec(Encoding::Zstd, CompressCfg::new()).expect("default codec");
  let slow = codec(
    Encoding::Zstd,
    CompressCfg::new().with_zstd(ZstdCfg::new().with_level(9).expect("level")),
  )
  .expect("level-9 codec");
  assert_ne!(fast, slow);

  put_one_shot(slow, slow.one_shot().expect("encoder"));
  assert_eq!(pool_one_shot_len(), 1);

  // A default-level request must not borrow the level-9 encoder.
  let borrowed = take_one_shot(fast).expect("encoder");
  assert_eq!(pool_one_shot_len(), 1, "the level-9 encoder stays cached");
  drop(borrowed);

  // The matching configuration picks it up again.
  let _same = take_one_shot(slow).expect("encoder");
  assert_eq!(pool_one_shot_len(), 0);
}

#[test]
fn pool_caps_cached_encoders() {
  pool_clear();
  let key = codec(Encoding::Gzip, CompressCfg::new()).expect("codec");
  for _ in 0..POOL_CAP + 4 {
    put_one_shot(key, key.one_shot().expect("encoder"));
  }
  assert_eq!(pool_one_shot_len(), POOL_CAP);
}

#[test]
fn decompress_passes_identity_and_rejects_unknown() {
  let cfg = CompressCfg::new();

  let raw = LocalBuf::copy_from_slice(b"plain");
  let out = decompress_request_body(
    &head(b"POST / HTTP/1.1\r\nHost: x\r\nContent-Encoding: identity\r\nContent-Length: 5\r\n\r\n"),
    raw,
    cfg,
    1024,
  )
  .expect("identity");
  assert_eq!(out.as_slice(), b"plain");

  let err = decompress_request_body(
    &head(b"POST / HTTP/1.1\r\nHost: x\r\nContent-Encoding: x-evil\r\nContent-Length: 1\r\n\r\n"),
    LocalBuf::copy_from_slice(b"x"),
    cfg,
    1024,
  )
  .expect_err("unknown coding");
  assert_eq!(err, DecompressErr::Unsupported);
}
