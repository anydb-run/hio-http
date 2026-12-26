//! Response compression and request decompression over HTTP/3: negotiation,
//! `Vary`, weak ETags, deferred and streaming bodies and rejection paths.

use std::{rc::Rc, time::Duration};

use hio_buf::LocalBuf;
use hio_compress::{
  BuiltinCodec, CodecChain, DecodeLimit, Encoding, NoCodec, OneShotEncoder, StreamDecoder,
  zstd::{ZstdCfg, ZstdCodec},
};
use hio_exec::{spawn_local, timeout};
use hio_h3::{HeaderField, RequestHead};
use hio_http_base::vocab::StatusCode;
use hio_srv::{CompressCfg, CompressLayer, Response, Router, Service, SrvCfg, StreamBody};
use hio_sync::Notify;

use super::common::{Runtime, connect_h3, h3_head, start_app};

// Negotiation cases shared with the other protocols.
#[path = "../support/negotiation.rs"]
mod negotiation;

/// Body long enough to pass the default compression threshold.
const BIG: &str = "abcdefghijklmnopqrstuvwxyz0123456789abcdefghijklmnopqrstuvwxyz0123456789";

/// Repeats [`BIG`] to a multi-kilobyte payload.
fn big_body() -> String {
  BIG.repeat(1024)
}

/// Decodes one body with the coding named on the wire.
fn decode(encoding: &str, body: &[u8]) -> Vec<u8> {
  let encoding = Encoding::from_token(encoding.as_bytes()).expect("known coding");
  let mut decoder = BuiltinCodec::for_encoding(encoding)
    .expect("built-in codec")
    .decoder(DecodeLimit::new())
    .expect("decoder");
  let mut out = Vec::new();
  decoder.push(body, &mut out).expect("decode");
  decoder.finish(&mut out).expect("decode end");
  out
}

/// Encodes `src` with one built-in coding.
fn encode(encoding: Encoding, src: &[u8]) -> Vec<u8> {
  let mut encoder = BuiltinCodec::for_encoding(encoding)
    .expect("built-in codec")
    .one_shot()
    .expect("one-shot encoder");
  let mut out = Vec::new();
  encoder.compress_into(src, &mut out).expect("encode");
  out
}

/// One literal request field used by [`head_with`].
type FieldSpec = (&'static [u8], &'static [u8]);

/// Builds a request head carrying extra regular fields.
fn head_with(method: &str, path: &str, field_li: &[FieldSpec]) -> RequestHead {
  let mut head = h3_head(method, path);
  for &(name, value) in field_li {
    head.field_li.push(HeaderField::new(
      LocalBuf::from_static(name),
      LocalBuf::copy_from_slice(value),
    ));
  }
  head
}

/// Returns one response field by case-insensitive name.
fn resp_header<'a>(resp: &'a hio_h3::H3Response, name: &str) -> Option<&'a [u8]> {
  resp
    .header_li
    .iter()
    .find(|field| field.name.as_slice().eq_ignore_ascii_case(name.as_bytes()))
    .map(|field| field.value.as_slice())
}

/// Whether a response varies on `Accept-Encoding`.
fn varies_on_accept_encoding(resp: &hio_h3::H3Response) -> bool {
  resp_header(resp, "vary").is_some_and(|vary| {
    String::from_utf8_lossy(vary)
      .to_ascii_lowercase()
      .contains("accept-encoding")
  })
}

#[test]
fn h3_negotiates_all_field_lines() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let app = Router::new().get("/big", || async {
      Response::text(StatusCode::OK, negotiation::plain())
    });
    let (addr, flag, server_task) = start_app(app, SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr).await;
    for &(value_li, expected) in negotiation::CASE_LI {
      let field_li = value_li
        .iter()
        .map(|val| (b"accept-encoding".as_slice(), val.as_bytes()))
        .collect::<Vec<_>>();
      let head = head_with("GET", "/big", &field_li);
      let resp = h3.request(head, b"").await.expect("response");
      assert_eq!(resp.status, 200);
      assert_eq!(
        resp_header(&resp, "content-encoding"),
        expected.map(str::as_bytes)
      );
      negotiation::check_body(expected, &resp.body);
    }
    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn h3_negotiates_compression_and_weakens_etag() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let app = Router::new().get("/big", || async {
      Response::text(StatusCode::OK, BIG.repeat(1024))
        .header("content-type", "text/plain")
        .header("etag", "\"v1\"")
    });
    let (addr, flag, server_task) = start_app(app, SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr).await;

    let head = head_with(
      "GET",
      "/big",
      &[(b"accept-encoding", b"gzip, deflate, br, zstd")],
    );
    let resp = h3.request(head, b"").await.expect("big response");
    assert_eq!(resp.status, 200);
    assert_eq!(
      resp_header(&resp, "content-encoding"),
      Some(b"zstd".as_slice())
    );
    assert!(varies_on_accept_encoding(&resp));
    assert_eq!(resp_header(&resp, "etag"), Some(b"W/\"v1\"".as_slice()));
    assert_eq!(decode("zstd", &resp.body), big_body().into_bytes());

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn h3_vary_tracks_negotiation_not_the_request() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let app = Router::new()
      .get("/big", || async {
        Response::text(StatusCode::OK, BIG.repeat(1024)).header("content-type", "text/plain")
      })
      .get("/small", || async {
        Response::text(StatusCode::OK, "small body")
      });
    let (addr, flag, server_task) = start_app(app, SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr).await;

    // No coding was offered: the body stays plain, but the response entered
    // negotiation so a shared cache must still key on the field.
    let resp = h3
      .request(h3_head("GET", "/big"), b"")
      .await
      .expect("big response");
    assert_eq!(resp.status, 200);
    assert_eq!(resp_header(&resp, "content-encoding"), None);
    assert!(varies_on_accept_encoding(&resp));
    assert_eq!(resp.body, BIG.repeat(1024).into_bytes());

    // A body below the threshold never negotiates, so it emits no `Vary`.
    let head = head_with("GET", "/small", &[(b"accept-encoding", b"zstd")]);
    let resp = h3.request(head, b"").await.expect("small response");
    assert_eq!(resp.status, 200);
    assert_eq!(resp_header(&resp, "content-encoding"), None);
    assert_eq!(resp_header(&resp, "vary"), None);
    assert_eq!(resp.body, b"small body");

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn h3_ineligible_responses_carry_no_vary() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let app = Router::new()
      .get("/small", || async {
        Response::text(StatusCode::OK, "small body")
      })
      .get("/skip", || async {
        Response::text(StatusCode::OK, BIG.repeat(1024))
          .header("content-type", "text/plain")
          .no_compress()
      })
      .get("/png", || async {
        Response::text(StatusCode::OK, BIG.repeat(1024)).header("content-type", "image/png")
      });
    let cfg = SrvCfg::new().with_compress(CompressCfg::new().with_min_len(64 * 1024));
    let (addr, flag, server_task) = start_app(app, cfg).await;
    let (h3, client_flag) = connect_h3(addr).await;

    for path in ["/small", "/skip", "/png"] {
      let head = head_with("GET", path, &[(b"accept-encoding", b"zstd")]);
      let resp = h3.request(head, b"").await.expect("path response");
      assert_eq!(resp.status, 200, "{path}");
      assert_eq!(resp_header(&resp, "content-encoding"), None, "{path}");
      assert_eq!(resp_header(&resp, "vary"), None, "{path}");
    }

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn h3_disabled_compression_leaves_headers_untouched() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let app = Router::new().get("/big", || async {
      Response::text(StatusCode::OK, BIG.repeat(1024)).header("content-type", "text/plain")
    });
    let cfg = SrvCfg::new().with_compress(CompressCfg::disabled());
    let (addr, flag, server_task) = start_app(app, cfg).await;
    let (h3, client_flag) = connect_h3(addr).await;

    let head = head_with("GET", "/big", &[(b"accept-encoding", b"zstd")]);
    let resp = h3.request(head, b"").await.expect("big response");
    assert_eq!(resp.status, 200);
    assert_eq!(resp_header(&resp, "content-encoding"), None);
    assert_eq!(resp_header(&resp, "vary"), None);
    assert_eq!(resp.body, big_body().into_bytes());

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn h3_deferred_short_stream_collapses_to_content_length() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let app = Router::new().get("/deferred", || async {
      let (tx, body) = StreamBody::channel(4);
      spawn_local(async move {
        let _ = tx.send(BIG.repeat(512).into_bytes()).await;
        let _ = tx.send(BIG.repeat(512).into_bytes()).await;
      })
      .detach();
      Response::stream_deferred(body)
    });
    let (addr, flag, server_task) = start_app(app, SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr).await;

    let head = head_with("GET", "/deferred", &[(b"accept-encoding", b"zstd")]);
    let resp = h3.request(head, b"").await.expect("deferred response");
    assert_eq!(resp.status, 200);
    assert_eq!(
      resp_header(&resp, "content-encoding"),
      Some(b"zstd".as_slice())
    );
    assert_eq!(
      resp_header(&resp, "content-length").map(|len| str::from_utf8(len).unwrap().parse::<usize>()),
      Some(Ok(resp.body.len()))
    );
    assert_eq!(decode("zstd", &resp.body), big_body().into_bytes());

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn h3_streaming_flushes_before_the_sender_closes() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let release = Rc::new(Notify::new());
    let app = Router::new().get("/live", {
      let release = Rc::clone(&release);
      move || {
        let release = Rc::clone(&release);
        async move {
          let (tx, body) = StreamBody::channel(4);
          spawn_local(async move {
            let _ = tx.send(BIG.repeat(16).into_bytes()).await;
            release.notified().await;
            let _ = tx.send(BIG.repeat(16).into_bytes()).await;
          })
          .detach();
          Response::stream(body)
        }
      }
    });
    let (addr, flag, server_task) = start_app(app, SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr).await;

    let head = head_with("GET", "/live", &[(b"accept-encoding", b"zstd")]);
    let mut reader = h3.open_request(head, b"").await.expect("live request");
    let (status, header_li) = reader.recv_head().await.expect("live head");
    assert_eq!(status, 200);
    assert!(header_li.iter().any(|field| {
      field.name.as_slice() == b"content-encoding" && field.value.as_slice() == b"zstd"
    }));

    // The sender is still open, so only a per-chunk flush can produce these
    // bytes before the release below.
    let first = timeout(Duration::from_secs(2), reader.next_chunk(4096))
      .await
      .expect("a chunk must reach the client while the sender is open")
      .expect("chunk result")
      .expect("a chunk is present");
    let mut wire = first;

    release.notify_one();
    wire.extend(reader.read_all(1 << 20).await.expect("remaining body"));
    assert_eq!(decode("zstd", &wire), BIG.repeat(32).into_bytes());

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn h3_custom_stack_skips_a_deferred_head() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let cfg = CompressCfg::new().with_pref_li(&[Encoding::Zstd]);
    let stack = CodecChain::new(ZstdCodec::new(ZstdCfg::new()), NoCodec);
    let app = Router::new()
      .get("/deferred", || async {
        let (tx, body) = StreamBody::channel(4);
        spawn_local(async move {
          let _ = tx.send(BIG.repeat(16).into_bytes()).await;
          let _ = tx.send(BIG.repeat(16).into_bytes()).await;
        })
        .detach();
        Response::stream_deferred(body)
      })
      .layer(CompressLayer::with_stack(cfg, Encoding::Zstd, stack));
    let (addr, flag, server_task) = start_app(app, SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr).await;

    let head = head_with("GET", "/deferred", &[(b"accept-encoding", b"zstd")]);
    let resp = h3.request(head, b"").await.expect("deferred response");
    assert_eq!(resp.status, 200);
    // A custom stack cannot fix a representation before the head is released,
    // so the deferred body passes through as identity without `Vary`.
    assert_eq!(resp_header(&resp, "content-encoding"), None);
    assert_eq!(resp_header(&resp, "vary"), None);
    assert_eq!(resp.body, BIG.repeat(32).into_bytes());

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

/// An echo app with a `GET /echo` health route and a `POST /echo` body echo.
fn echo_app() -> Router<(), impl Service<()>> {
  Router::new()
    .get("/echo", || async { Response::ok("hello") })
    .post("/echo", |ctx: hio_srv::Ctx<()>| async move {
      Response::from_vec(StatusCode::OK, ctx.body().to_vec())
    })
}

#[test]
fn h3_decodes_every_coding_and_repeated_fields() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let (addr, flag, server_task) = start_app(echo_app(), SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr).await;

    const PLAIN: &[u8] = b"hio request body decompression payload";
    // One layer per supported coding.
    for (coding, body) in [
      ("gzip", encode(Encoding::Gzip, PLAIN)),
      ("br", encode(Encoding::Br, PLAIN)),
      ("zstd", encode(Encoding::Zstd, PLAIN)),
    ] {
      let head = head_with("POST", "/echo", &[(b"content-encoding", coding.as_bytes())]);
      let resp = h3.request(head, &body).await.expect("coded response");
      assert_eq!(resp.status, 200, "coding {coding}");
      assert_eq!(resp.body, PLAIN, "coding {coding}");
    }

    // `gzip, zstd` is applied left to right, so it is encoded gzip then zstd
    // and must be decoded in reverse.
    let layered = encode(Encoding::Zstd, &encode(Encoding::Gzip, PLAIN));
    let head = head_with("POST", "/echo", &[(b"content-encoding", b"gzip, zstd")]);
    let resp = h3.request(head, &layered).await.expect("layered response");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, PLAIN);

    // Repeated fields form the same two-layer chain in wire order.
    let head = head_with(
      "POST",
      "/echo",
      &[
        (b"content-encoding", b"gzip"),
        (b"content-encoding", b"zstd"),
      ],
    );
    let resp = h3.request(head, &layered).await.expect("repeated response");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, PLAIN);

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn h3_rejects_unknown_coding_and_keeps_serving() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let (addr, flag, server_task) = start_app(echo_app(), SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr).await;

    let head = head_with("POST", "/echo", &[(b"content-encoding", b"x-evil")]);
    let resp = h3.request(head, b"payload").await.expect("bad response");
    assert_eq!(resp.status, 415);

    // Only the rejected request stream ends; the QUIC connection keeps serving.
    let resp = h3
      .request(h3_head("GET", "/echo"), b"")
      .await
      .expect("healthy response");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"hello");

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn h3_rejects_a_decompression_bomb_and_keeps_serving() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let cfg = SrvCfg::new().with_max_body_len(4096);
    let (addr, flag, server_task) = start_app(echo_app(), cfg).await;
    let (h3, client_flag) = connect_h3(addr).await;

    // One MiB of zeros compresses to a few dozen bytes, so only the decoded
    // size can trip the cap.
    let bomb = encode(Encoding::Zstd, &vec![0_u8; 1 << 20]);
    let head = head_with("POST", "/echo", &[(b"content-encoding", b"zstd")]);
    let resp = h3.request(head, &bomb).await.expect("bomb response");
    assert_eq!(resp.status, 413);

    let resp = h3
      .request(h3_head("GET", "/echo"), b"")
      .await
      .expect("healthy response");
    assert_eq!(resp.status, 200);

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn h3_rejects_a_corrupt_frame_and_keeps_serving() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let (addr, flag, server_task) = start_app(echo_app(), SrvCfg::new()).await;
    let (h3, client_flag) = connect_h3(addr).await;

    let full = encode(Encoding::Gzip, b"corrupt me");
    let head = head_with("POST", "/echo", &[(b"content-encoding", b"gzip")]);
    let resp = h3
      .request(head, &full[..full.len() / 2])
      .await
      .expect("corrupt response");
    assert_eq!(resp.status, 400);

    let resp = h3
      .request(h3_head("GET", "/echo"), b"")
      .await
      .expect("healthy response");
    assert_eq!(resp.status, 200);

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}

#[test]
fn h3_keeps_the_raw_body_when_decoding_is_disabled() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let cfg = SrvCfg::new().with_compress(CompressCfg::new().with_req_decompress(false));
    let (addr, flag, server_task) = start_app(echo_app(), cfg).await;
    let (h3, client_flag) = connect_h3(addr).await;

    let body = encode(Encoding::Gzip, b"raw body stays coded");
    let head = head_with("POST", "/echo", &[(b"content-encoding", b"gzip")]);
    let resp = h3.request(head, &body).await.expect("raw response");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, body);

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(5), server_task).await;
  });
}
