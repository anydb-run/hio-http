//! End-to-end behaviour of the generic middleware.

use core::{
  cell::{Cell, RefCell},
  net::IpAddr,
  time::Duration,
};
use std::{rc::Rc, sync::OnceLock};

use hio_buf::LocalBuf;
use hio_exec::{Executor, sleep, spawn_local, yield_now};
use hio_http_base::vocab::{Method, StatusCode};
use hio_mock::MockDriver;
use hio_signal::ShutdownFlag;
use hio_srv::{
  Ctx, HeaderLi, Layer, Response, Router, Server, Service, SrvCfg, StreamBody, Version,
};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, DurFmt, RealIp, TraceLog, real_ip_of};
use hio_test_http::{Resp, connect, listen, request, request_once, run_once};
use hio_trait::DriverCfg;
use log::{Level, LevelFilter, Log, Metadata, Record, kv::Key};

thread_local! {
  /// Records written through the test logger on this core.
  static LOG_CNT: Cell<usize> = const { Cell::new(0) };
  /// Body of the last record written on this core.
  static LOG_MSG: RefCell<String> = const { RefCell::new(String::new()) };
  /// Level of the last record written on this core.
  static LOG_LVL: Cell<Option<Level>> = const { Cell::new(None) };
  /// Byte count kv of the last record written on this core.
  static LOG_BYTE: Cell<Option<u64>> = const { Cell::new(None) };
  /// Stream outcome kv of the last record written on this core.
  static LOG_OUTCOME: RefCell<Option<String>> = const { RefCell::new(None) };
  /// Highest level this thread captures; `None` leaves the thread unarmed.
  static LOG_MAX: Cell<Option<Level>> = const { Cell::new(None) };
}

/// Ensures the test logger is installed once per process.
static LOG_INIT: OnceLock<()> = OnceLock::new();

/// Routes every `log` record into the thread-local counters.
struct TestLogger;

impl Log for TestLogger {
  fn enabled(&self, meta: &Metadata<'_>) -> bool {
    // The capture level is thread-local, so a test that silences the target
    // cannot silence another test running concurrently.
    meta.target() == "hio_srv_mw::trace"
      && LOG_MAX.with(|max| max.get().is_some_and(|max| meta.level() <= max))
  }

  fn log(&self, record: &Record<'_>) {
    if !self.enabled(record.metadata()) {
      return;
    }
    LOG_CNT.with(|cnt| cnt.set(cnt.get() + 1));
    LOG_MSG.with(|msg| *msg.borrow_mut() = record.args().to_string());
    LOG_LVL.with(|lvl| lvl.set(Some(record.level())));
    let byte = record
      .key_values()
      .get(Key::from_str("byte"))
      .and_then(|v| v.to_u64());
    LOG_BYTE.with(|cell| cell.set(byte));
    let outcome = record
      .key_values()
      .get(Key::from_str("outcome"))
      .map(|v| v.to_string());
    LOG_OUTCOME.with(|cell| *cell.borrow_mut() = outcome);
  }

  fn flush(&self) {}
}

/// Installs the thread-local test logger and resets counters.
///
/// `LevelFilter::Off` leaves only this thread unarmed: the process-wide cap
/// stays at [`LevelFilter::Trace`] and the logger arbitrates the per-thread
/// level through [`TestLogger::enabled`].
fn init_test_logger(filter: LevelFilter) {
  LOG_INIT.get_or_init(|| {
    log::set_logger(&TestLogger).expect("test logger installs once");
    // Never lower the global cap: the logger filters per thread instead, so no
    // test can drop another test's records.
    log::set_max_level(LevelFilter::Trace);
  });
  LOG_MAX.with(|max| max.set(filter.to_level()));
  LOG_CNT.with(|cnt| cnt.set(0));
  LOG_MSG.with(|msg| msg.borrow_mut().clear());
  LOG_LVL.with(|lvl| lvl.set(None));
  LOG_BYTE.with(|cell| cell.set(None));
  LOG_OUTCOME.with(|cell| *cell.borrow_mut() = None);
}

/// Handler echoing the resolved client IP.
async fn echo_ip(ctx: Ctx<()>) -> String {
  real_ip_of(&ctx).to_string()
}

#[test]
fn real_ip_trusted_headers() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let app = || {
      Router::new()
        .get("/hi", echo_ip)
        .layer(RealIp::new().trusted())
    };

    // `CF-Connecting-IP` outranks the other headers.
    let resp = request_once(
      &driver,
      app(),
      &request(
        "GET",
        "/hi",
        "x",
        &[
          ("CF-Connecting-IP", "9.9.9.9"),
          ("X-Real-IP", "8.8.8.8"),
          ("X-Forwarded-For", "7.7.7.7, 6.6.6.6"),
        ],
        &[],
      ),
    )
    .await;
    assert_eq!(resp.text(), "9.9.9.9");

    // `X-Real-IP` wins when the CDN header is absent.
    let resp = request_once(
      &driver,
      app(),
      &request(
        "GET",
        "/hi",
        "x",
        &[("X-Real-IP", "8.8.8.8"), ("X-Forwarded-For", "7.7.7.7")],
        &[],
      ),
    )
    .await;
    assert_eq!(resp.text(), "8.8.8.8");

    // `X-Forwarded-For` keeps the last entry, the address the proxy appended.
    let resp = request_once(
      &driver,
      app(),
      &request(
        "GET",
        "/hi",
        "x",
        &[("X-Forwarded-For", "7.7.7.7, 10.0.0.1:443")],
        &[],
      ),
    )
    .await;
    assert_eq!(resp.text(), "10.0.0.1");

    // A proxy that appends a second field line wins over the client's line.
    let resp = request_once(
      &driver,
      app(),
      &request(
        "GET",
        "/hi",
        "x",
        &[
          ("X-Forwarded-For", "6.6.6.6"),
          ("X-Forwarded-For", "10.0.0.2"),
        ],
        &[],
      ),
    )
    .await;
    assert_eq!(resp.text(), "10.0.0.2");

    // A bracketed IPv6 entry with a port.
    let resp = request_once(
      &driver,
      app(),
      &request(
        "GET",
        "/hi",
        "x",
        &[("X-Forwarded-For", "[2001:db8::1]:8443")],
        &[],
      ),
    )
    .await;
    assert_eq!(resp.text(), "2001:db8::1");

    // Malformed entries are rejected instead of half-parsed.
    for bad in [
      "[127.0.0.1]:8080",
      "[1.2.3.4]:8080",
      "9.9.9.9:+80",
      "9.9.9.9:",
      "1:2:3:4:5:6:7:8:9",
      "[::1]:",
    ] {
      let resp = request_once(
        &driver,
        app(),
        &request("GET", "/hi", "x", &[("X-Forwarded-For", bad)], &[]),
      )
      .await;
      assert_eq!(resp.text(), "127.0.0.1", "value {bad}");
    }

    // Field names are matched case-insensitively.
    let resp = request_once(
      &driver,
      app(),
      &request("GET", "/hi", "x", &[("cF-CoNnEcTiNg-IP", "9.9.9.9")], &[]),
    )
    .await;
    assert_eq!(resp.text(), "9.9.9.9");

    // A higher-priority header later in wire order wins over the duplicate
    // state of a lower-priority one.
    let resp = request_once(
      &driver,
      app(),
      &request(
        "GET",
        "/hi",
        "x",
        &[
          ("X-Real-IP", "1.1.1.1"),
          ("X-Real-IP", "1.1.1.2"),
          ("CF-Connecting-IP", "9.9.9.9"),
        ],
        &[],
      ),
    )
    .await;
    assert_eq!(resp.text(), "9.9.9.9");

    // The last `X-Forwarded-For` line supplies the last entry.
    let resp = request_once(
      &driver,
      app(),
      &request(
        "GET",
        "/hi",
        "x",
        &[
          ("X-Forwarded-For", "1.1.1.1, 2.2.2.2"),
          ("X-Forwarded-For", "3.3.3.3, 10.0.0.3:80"),
        ],
        &[],
      ),
    )
    .await;
    assert_eq!(resp.text(), "10.0.0.3");

    // A malformed trailing line does not fall back to an earlier line.
    let resp = request_once(
      &driver,
      app(),
      &request(
        "GET",
        "/hi",
        "x",
        &[("X-Forwarded-For", "1.1.1.1"), ("X-Forwarded-For", "bad")],
        &[],
      ),
    )
    .await;
    assert_eq!(resp.text(), "127.0.0.1");

    // A single-value header must appear exactly once: a client-forged first
    // line plus a proxy-appended second line is ambiguous, and no lower-priority
    // header is consulted.
    for (high, low) in [
      ("CF-Connecting-IP", "X-Real-IP"),
      ("X-Real-IP", "X-Forwarded-For"),
    ] {
      let resp = request_once(
        &driver,
        app(),
        &request(
          "GET",
          "/hi",
          "x",
          &[(high, "1.1.1.1"), (high, "9.9.9.9"), (low, "8.8.8.8")],
          &[],
        ),
      )
      .await;
      assert_eq!(resp.text(), "127.0.0.1", "duplicate {high}");
    }

    // A single-value header is a bare address: a comma list is malformed, not
    // a value whose tail is trusted.
    for name in ["CF-Connecting-IP", "X-Real-IP"] {
      let resp = request_once(
        &driver,
        app(),
        &request("GET", "/hi", "x", &[(name, "garbage, 1.2.3.4")], &[]),
      )
      .await;
      assert_eq!(resp.text(), "127.0.0.1", "comma in {name}");
    }

    // A header that is present but malformed wins outright: no lower-priority
    // header is consulted, so the request falls back to the peer.
    for (high, low) in [
      ("CF-Connecting-IP", "X-Real-IP"),
      ("CF-Connecting-IP", "X-Forwarded-For"),
      ("X-Real-IP", "X-Forwarded-For"),
    ] {
      let resp = request_once(
        &driver,
        app(),
        &request(
          "GET",
          "/hi",
          "x",
          &[(high, "not-an-ip"), (low, "8.8.8.8")],
          &[],
        ),
      )
      .await;
      assert_eq!(resp.text(), "127.0.0.1", "{high} outranks {low}");
    }

    // No proxy header at all falls back to the connected peer.
    let resp = request_once(&driver, app(), &request("GET", "/hi", "x", &[], &[])).await;
    assert_eq!(resp.text(), "127.0.0.1");

    // No usable header falls back to the connected peer.
    let resp = request_once(
      &driver,
      app(),
      &request("GET", "/hi", "x", &[("X-Forwarded-For", "not-an-ip")], &[]),
    )
    .await;
    assert_eq!(resp.text(), "127.0.0.1");
  });
}

#[test]
fn real_ip_untrusted_ignores_headers() {
  let resp = run_once(
    Router::new().get("/hi", echo_ip).layer(RealIp::new()),
    &request("GET", "/hi", "x", &[("CF-Connecting-IP", "9.9.9.9")], &[]),
  );
  assert_eq!(resp.text(), "127.0.0.1");

  // Without the layer the context uses the peer, never a forgeable header.
  let resp = run_once(
    Router::new().get("/hi", echo_ip),
    &request("GET", "/hi", "x", &[("X-Real-IP", "8.8.8.8")], &[]),
  );
  assert_eq!(resp.text(), "127.0.0.1");
}

/// Layer that injects a fixed client IP through the typed entry point.
struct FixedIp(IpAddr);

/// Service produced by [`FixedIp`].
struct FixedIpSvc<C>(C, IpAddr);

impl<C> Layer<C> for FixedIp {
  type Service = FixedIpSvc<C>;

  fn wrap(&self, inner: C) -> Self::Service {
    FixedIpSvc(inner, self.0)
  }
}

impl<S, C: Service<S>> Service<S> for FixedIpSvc<C> {
  async fn call(&self, mut ctx: Ctx<S>) -> Response {
    hio_srv_mw::set_real_ip(&mut ctx, self.1);
    self.0.call(ctx).await
  }
}

#[test]
fn real_ip_typed_entry_injects_address() {
  let ip: IpAddr = "203.0.113.9".parse().expect("ip");
  let resp = run_once(
    Router::new().get("/hi", echo_ip).layer(FixedIp(ip)),
    &request("GET", "/hi", "x", &[("X-Real-IP", "8.8.8.8")], &[]),
  );
  assert_eq!(resp.text(), "203.0.113.9");
}

#[test]
fn cors_preflight_and_actual_request() {
  let resp = run_once(
    Router::new().get("/hi", || async { "ok" }).layer(
      Cors::new()
        .with_origin(CorsOrigin::Echo)
        .with_credential(true),
    ),
    &request(
      "OPTIONS",
      "/hi",
      "x",
      &[
        ("Origin", "https://a.example"),
        ("Access-Control-Request-Method", "PUT"),
      ],
      &[],
    ),
  );
  assert_eq!(resp.status, 204);
  assert_eq!(
    resp.header("access-control-allow-origin"),
    Some("https://a.example")
  );
  assert_eq!(resp.header("vary"), Some("Origin"));
  assert_eq!(
    resp.header("access-control-allow-credentials"),
    Some("true")
  );
  assert_eq!(resp.header("access-control-max-age"), Some("86400"));
  let method = resp
    .header("access-control-allow-methods")
    .expect("allowed methods");
  assert!(method.contains("PUT"), "methods: {method}");
  let header_li = resp
    .header("access-control-allow-headers")
    .expect("allowed headers")
    .split(',')
    .map(str::trim)
    .collect::<Vec<_>>();
  // The default policy allows no application-specific header.
  assert_eq!(header_li, ["content-type"]);

  // An actual request echoes the origin and keeps the body.
  let resp = run_once(
    Router::new().get("/hi", || async { "ok" }).layer(
      Cors::new()
        .with_origin(CorsOrigin::Echo)
        .with_credential(true),
    ),
    &request("GET", "/hi", "x", &[("Origin", "https://a.example")], &[]),
  );
  assert_eq!(resp.status, 200);
  assert_eq!(resp.body, b"ok");
  assert_eq!(
    resp.header("access-control-allow-origin"),
    Some("https://a.example")
  );
  assert_eq!(resp.header("vary"), Some("Origin"));
}

#[test]
fn cors_options_without_one_valid_method_reaches_the_router() {
  const METHOD: &str = "Access-Control-Request-Method";
  let field_li = [
    &[] as &[(&str, &str)],
    &[(METHOD, "")],
    &[(METHOD, "PUT, GET")],
    &[(METHOD, "PUT GET")],
    &[(METHOD, "PUT"), (METHOD, "PUT")],
    &[(METHOD, "PUT"), ("access-control-request-method", "GET")],
  ];
  for field in field_li {
    // Keep the origin last: a rejected method still gets ordinary CORS handling.
    let mut req = field.to_vec();
    req.push(("Origin", "https://a.example"));
    let resp = run_once(
      Router::new()
        .route("/hi", Method::Options, || async { "options" })
        .layer(Cors::new().with_origin(CorsOrigin::Echo)),
      &request("OPTIONS", "/hi", "x", &req, &[]),
    );
    assert_eq!(resp.status, 200, "{field:?}");
    assert_eq!(resp.body, b"options");
    assert_eq!(
      resp.header("access-control-allow-origin"),
      Some("https://a.example")
    );
    assert_eq!(resp.header("access-control-allow-methods"), None);
    assert_eq!(resp.header("access-control-allow-headers"), None);
    assert_eq!(resp.header("access-control-max-age"), None);
  }
}

#[test]
fn cors_duplicate_origin_is_rejected() {
  // Two `Origin` lines are ambiguous: nothing is reflected, and a preflight is
  // not answered by the layer, so the request reaches the router.
  let resp = run_once(
    Router::new().get("/hi", || async { "ok" }).layer(
      Cors::new()
        .with_origin(CorsOrigin::Echo)
        .with_credential(true),
    ),
    &request(
      "GET",
      "/hi",
      "x",
      &[
        ("Origin", "https://a.example"),
        ("Origin", "https://b.example"),
      ],
      &[],
    ),
  );
  assert_eq!(resp.status, 200);
  assert_eq!(resp.header("access-control-allow-origin"), None);
  assert_eq!(resp.header("vary"), Some("Origin"));

  let resp = run_once(
    Router::new()
      .route("/hi", Method::Options, || async { "options" })
      .layer(Cors::new().with_origin(CorsOrigin::Echo)),
    &request(
      "OPTIONS",
      "/hi",
      "x",
      &[
        ("Origin", "https://a.example"),
        ("Origin", "https://b.example"),
        ("Access-Control-Request-Method", "PUT"),
      ],
      &[],
    ),
  );
  assert_eq!(resp.status, 200);
  assert_eq!(resp.body, b"options");
  assert_eq!(resp.header("access-control-allow-origin"), None);
  assert_eq!(resp.header("access-control-allow-methods"), None);
}

#[test]
fn cors_extra_header_is_explicit() {
  // A caller that needs another header appends it.
  let resp = run_once(
    Router::new()
      .get("/hi", || async { "ok" })
      .layer(Cors::new().allow_header("c")),
    &request(
      "OPTIONS",
      "/hi",
      "x",
      &[
        ("Origin", "https://a.example"),
        ("Access-Control-Request-Method", "PUT"),
      ],
      &[],
    ),
  );
  let header_li = resp
    .header("access-control-allow-headers")
    .expect("allowed headers")
    .split(',')
    .map(str::trim)
    .collect::<Vec<_>>();
  assert_eq!(header_li, ["content-type", "c"]);
}

#[test]
fn cors_fixed_origin_rejects_unknown() {
  let app = || {
    Router::new().get("/hi", || async { "ok" }).layer(
      Cors::new()
        .with_origin(CorsOrigin::Fixed(vec!["https://ok.example".to_owned()]))
        .with_credential(false),
    )
  };
  let resp = run_once(
    app(),
    &request("GET", "/hi", "x", &[("Origin", "https://ok.example")], &[]),
  );
  assert_eq!(
    resp.header("access-control-allow-origin"),
    Some("https://ok.example")
  );
  assert_eq!(resp.header("access-control-allow-credentials"), None);

  let resp = run_once(
    app(),
    &request("GET", "/hi", "x", &[("Origin", "https://bad.example")], &[]),
  );
  assert_eq!(resp.header("access-control-allow-origin"), None);
  assert_eq!(resp.header("vary"), Some("Origin"));
}

#[test]
fn cors_any_origin() {
  // The default policy carries no credentials, so the wildcard is emitted.
  let resp = run_once(
    Router::new()
      .get("/hi", || async { "ok" })
      .layer(Cors::new()),
    &request("GET", "/hi", "x", &[("Origin", "https://a.example")], &[]),
  );
  assert_eq!(resp.header("access-control-allow-origin"), Some("*"));
  assert_eq!(resp.header("access-control-allow-credentials"), None);
  assert_eq!(resp.header("vary"), None);

  // The wildcard answer does not depend on the request origin, so a duplicate
  // or an empty `Origin` still yields `*` and no `Vary`.
  for origin_li in [
    &[("Origin", "https://a.example")][..],
    &[
      ("Origin", "https://a.example"),
      ("Origin", "https://b.example"),
    ],
    &[("Origin", "")],
  ] {
    let resp = run_once(
      Router::new()
        .get("/hi", || async { "ok" })
        .layer(Cors::new()),
      &request("GET", "/hi", "x", origin_li, &[]),
    );
    assert_eq!(resp.status, 200);
    assert_eq!(resp.header("access-control-allow-origin"), Some("*"));
    assert_eq!(resp.header("access-control-allow-credentials"), None);
    assert_eq!(resp.header("vary"), None);
  }

  // A duplicate `Origin` is ambiguous, so even with
  // `Access-Control-Request-Method` the request is not answered as a preflight
  // and reaches the router.
  let resp = run_once(
    Router::new()
      .route("/hi", Method::Options, || async { "options" })
      .layer(Cors::new()),
    &request(
      "OPTIONS",
      "/hi",
      "x",
      &[
        ("Origin", "https://a.example"),
        ("Origin", "https://b.example"),
        ("Access-Control-Request-Method", "PUT"),
      ],
      &[],
    ),
  );
  assert_eq!(resp.status, 200);
  assert_eq!(resp.body, b"options");
  assert_eq!(resp.header("access-control-allow-origin"), Some("*"));
  assert_eq!(resp.header("access-control-allow-methods"), None);
  assert_eq!(resp.header("vary"), None);

  // Credentials cannot pair with `*`, so the request origin is reflected.
  let resp = run_once(
    Router::new()
      .get("/hi", || async { "ok" })
      .layer(Cors::new().with_credential(true)),
    &request("GET", "/hi", "x", &[("Origin", "https://a.example")], &[]),
  );
  assert_eq!(
    resp.header("access-control-allow-origin"),
    Some("https://a.example")
  );
  assert_eq!(
    resp.header("access-control-allow-credentials"),
    Some("true")
  );
  assert_eq!(resp.header("vary"), Some("Origin"));
}

#[test]
fn cors_credential_without_origin() {
  // Credentials never pair with `*`; without an origin there is nothing to
  // reflect, and the response still varies on `Origin`.
  let resp = run_once(
    Router::new()
      .get("/hi", || async { "ok" })
      .layer(Cors::new().with_credential(true)),
    &request("GET", "/hi", "x", &[], &[]),
  );
  assert_eq!(resp.status, 200);
  assert_eq!(resp.header("access-control-allow-origin"), None);
  assert_eq!(resp.header("access-control-allow-credentials"), None);
  assert_eq!(resp.header("vary"), Some("Origin"));

  // `Echo` depends on the request origin even when it is absent.
  let resp = run_once(
    Router::new()
      .get("/hi", || async { "ok" })
      .layer(Cors::new().with_origin(CorsOrigin::Echo)),
    &request("GET", "/hi", "x", &[], &[]),
  );
  assert_eq!(resp.header("access-control-allow-origin"), None);
  assert_eq!(resp.header("vary"), Some("Origin"));

  // An empty origin is not reflected either.
  let resp = run_once(
    Router::new()
      .get("/hi", || async { "ok" })
      .layer(Cors::new().with_credential(true)),
    &request("GET", "/hi", "x", &[("Origin", "")], &[]),
  );
  assert_eq!(resp.header("access-control-allow-origin"), None);
  assert_eq!(resp.header("access-control-allow-credentials"), None);
  assert_eq!(resp.header("vary"), Some("Origin"));
}

#[test]
fn body_limit_rejects_oversized_body() {
  let app = || {
    Router::new()
      .put("/hi", || async { "ok" })
      .layer(BodyLimit::new(32))
  };

  // A body above the limit is rejected before dispatch.
  let resp = run_once(app(), &request("PUT", "/hi", "x", &[], &[0u8; 64]));
  assert_eq!(resp.status, 413);

  // A body inside the limit still reaches the handler.
  let resp = run_once(app(), &request("PUT", "/hi", "x", &[], &[0u8; 16]));
  assert_eq!(resp.status, 200);
  assert_eq!(resp.body, b"ok");
}

#[test]
fn trace_log_counts_only_when_enabled() {
  let app = || {
    Router::new()
      .get("/hi", || async { "ok" })
      .layer(TraceLog::new())
  };

  // A disabled target measures nothing.
  init_test_logger(LevelFilter::Off);
  let resp = run_once(app(), &request("GET", "/hi", "x", &[], &[]));
  assert_eq!(resp.status, 200);
  assert_eq!(LOG_CNT.with(Cell::get), 0);

  // An enabled target writes exactly one line per request.
  init_test_logger(LevelFilter::Info);
  let resp = run_once(app(), &request("GET", "/hi", "x", &[], &[]));
  assert_eq!(resp.status, 200);
  assert_eq!(LOG_CNT.with(Cell::get), 1);
  let msg = LOG_MSG.with(|msg| msg.borrow().clone());
  assert!(msg.starts_with("GET /hi 200 127.0.0.1 "), "message: {msg}");
}

#[test]
fn trace_log_records_real_ip_and_stream_completion() {
  init_test_logger(LevelFilter::Info);
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let app = || {
      Router::new()
        .get("/stream", || async {
          let (tx, body) = StreamBody::channel(4);
          spawn_local(async move {
            sleep(Duration::from_millis(5)).await;
            tx.set_status(StatusCode::CREATED);
            let _ = tx.release_head();
            let _ = tx.send(LocalBuf::from_static(b"hello")).await;
            // The trace log must still be deferred while the stream is open.
            assert_eq!(LOG_CNT.with(Cell::get), 0);
            let _ = tx.send(LocalBuf::from_static(b"world")).await;
          })
          .detach();
          Response::stream_deferred(body)
        })
        .layer(TraceLog::new())
        .layer(RealIp::new().trusted())
    };
    let resp = request_once(
      &driver,
      app(),
      &request("GET", "/stream", "x", &[("x-real-ip", "203.0.113.9")], &[]),
    )
    .await;
    assert_eq!(resp.status, 201);
    assert_eq!(resp.body, b"helloworld");
    for _ in 0..16 {
      if LOG_CNT.with(Cell::get) > 0 {
        break;
      }
      yield_now().await;
    }
    assert_eq!(LOG_CNT.with(Cell::get), 1);
    assert_eq!(LOG_LVL.with(Cell::get), Some(Level::Info));
    assert_eq!(LOG_BYTE.with(Cell::get), Some(10));
    let msg = LOG_MSG.with(|msg| msg.borrow().clone());
    assert!(
      msg.starts_with("GET /stream 201 203.0.113.9 "),
      "unexpected trace message: {msg}"
    );
    assert!(
      msg.ends_with("us") || msg.ends_with("ms") || msg.ends_with('s'),
      "expected duration suffix: {msg}"
    );
  });
}

#[test]
fn trace_log_chains_with_user_on_done_callback() {
  init_test_logger(LevelFilter::Info);
  let user_done = Rc::new(Cell::new(None::<(u16, u64)>));
  let seen = Rc::clone(&user_done);
  let app = Router::new()
    .get("/chain", move || {
      let seen = Rc::clone(&seen);
      async move {
        let (tx, body) = StreamBody::channel(2);
        let body = body.on_done(move |done| {
          seen.set(Some((done.status.as_u16(), done.byte_cnt)));
        });
        let _ = tx.send(LocalBuf::from_static(b"abc")).await;
        Response::stream(body)
      }
    })
    .layer(TraceLog::new());

  let resp = run_once(app, &request("GET", "/chain", "x", &[], &[]));
  assert_eq!(resp.status, 200);
  assert_eq!(resp.body, b"abc");
  assert_eq!(user_done.get(), Some((200, 3)));
  assert_eq!(LOG_CNT.with(Cell::get), 1);
  assert_eq!(LOG_BYTE.with(Cell::get), Some(3));
}

/// Yields until the detached connection task emits at least one trace record.
async fn wait_for_log() {
  for _ in 0..20_000 {
    if LOG_CNT.with(Cell::get) > 0 {
      return;
    }
    yield_now().await;
  }
}

/// Outer test layer that drops the inner response before `write_response`.
#[derive(Clone, Copy)]
struct DropRespLayer;

/// Service produced by [`DropRespLayer`].
struct DropRespSvc<Inner> {
  /// Inner service whose response is dropped.
  inner: Inner,
}

impl<Inner> Layer<Inner> for DropRespLayer {
  type Service = DropRespSvc<Inner>;

  fn wrap(&self, inner: Inner) -> Self::Service {
    DropRespSvc { inner }
  }
}

impl<S, Inner: Service<S>> Service<S> for DropRespSvc<Inner> {
  async fn call(&self, ctx: Ctx<S>) -> Response {
    let _dropped = self.inner.call(ctx).await;
    Response::ok("aborted")
  }
}

/// Asserts compressed wire headers, `Vary` merge and `TraceLog` record.
async fn assert_compressed_trace(resp: &Resp, status: u16, raw_len: usize, prefix: &str) {
  assert_eq!(resp.status, status);
  assert_eq!(resp.header("content-encoding"), Some("zstd"));
  assert_eq!(resp.header("vary"), Some("Origin, accept-encoding"));
  assert_eq!(
    resp.header("access-control-allow-origin"),
    Some("https://app.example")
  );
  assert!(resp.body.len() < raw_len);
  wait_for_log().await;
  assert_eq!(LOG_CNT.with(Cell::get), 1);
  assert_eq!(LOG_LVL.with(Cell::get), Some(Level::Info));
  assert_eq!(LOG_BYTE.with(Cell::get), Some(resp.body.len() as u64));
  assert_eq!(LOG_OUTCOME.with(|cell| cell.borrow().clone()), None);
  let msg = LOG_MSG.with(|msg| msg.borrow().clone());
  assert!(msg.starts_with(prefix), "unexpected trace message: {msg}");
}

#[test]
fn trace_log_with_cors_real_ip_and_compression() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let payload = b"compressible-trace-payload-".repeat(32);
    let stream_payload = payload.clone();
    let deferred_payload = payload.clone();
    let app = move || {
      let stream_payload = stream_payload.clone();
      let deferred_payload = deferred_payload.clone();
      Router::new()
        .get("/stream", move || {
          let payload = stream_payload.clone();
          async move {
            let (tx, body) = StreamBody::channel(4);
            spawn_local(async move {
              let _ = tx.send(LocalBuf::from_vec(payload)).await;
            })
            .detach();
            Response::stream(body)
          }
        })
        .get("/deferred", move || {
          let payload = deferred_payload.clone();
          async move {
            let (tx, body) = StreamBody::channel(4);
            spawn_local(async move {
              tx.set_status(StatusCode::CREATED);
              let _ = tx.send(LocalBuf::from_vec(payload)).await;
            })
            .detach();
            Response::stream_deferred(body)
          }
        })
        .layer(Cors::new().with_origin(CorsOrigin::Echo))
        .layer(TraceLog::new())
        .layer(RealIp::new().trusted())
    };

    let header_li = [
      ("accept-encoding", "zstd"),
      ("origin", "https://app.example"),
      ("x-real-ip", "203.0.113.9"),
    ];

    // Streaming response with builtin compression enabled.
    init_test_logger(LevelFilter::Info);
    let resp = request_once(
      &driver,
      app(),
      &request("GET", "/stream", "x", &header_li, &[]),
    )
    .await;
    assert_compressed_trace(&resp, 200, payload.len(), "GET /stream 200 203.0.113.9 ").await;

    // Deferred-head response upgraded to compressed buffered body.
    init_test_logger(LevelFilter::Info);
    let resp = request_once(
      &driver,
      app(),
      &request("GET", "/deferred", "x", &header_li, &[]),
    )
    .await;
    assert_compressed_trace(&resp, 201, payload.len(), "GET /deferred 201 203.0.113.9 ").await;
  });
}

#[test]
fn trace_log_records_aborted_outcome() {
  init_test_logger(LevelFilter::Info);
  let app = Router::new()
    .get("/abort", || async {
      let (_tx, body) = StreamBody::channel(2);
      Response::stream(body)
    })
    .layer(TraceLog::new())
    .layer(DropRespLayer);

  let resp = run_once(app, &request("GET", "/abort", "x", &[], &[]));
  assert_eq!(resp.status, 200);
  assert_eq!(resp.body, b"aborted");
  assert_eq!(LOG_CNT.with(Cell::get), 1);
  assert_eq!(LOG_LVL.with(Cell::get), Some(Level::Warn));
  assert_eq!(LOG_BYTE.with(Cell::get), Some(0));
  assert_eq!(
    LOG_OUTCOME.with(|cell| cell.borrow().clone()),
    Some("aborted".to_owned())
  );
}

#[test]
fn trace_log_records_io_err_on_client_drop() {
  init_test_logger(LevelFilter::Info);
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let dropped = Rc::new(Cell::new(false));
    let dropped_in = Rc::clone(&dropped);
    let app = Router::new()
      .get("/io-err", move || {
        let dropped = Rc::clone(&dropped_in);
        async move {
          let (tx, body) = StreamBody::channel(2);
          spawn_local(async move {
            let _ = tx.send(LocalBuf::from_static(b"first")).await;
            while !dropped.get() {
              yield_now().await;
            }
            for _ in 0..4096 {
              if tx.send(LocalBuf::from_vec(vec![b'z'; 4096])).await.is_err() {
                break;
              }
            }
          })
          .detach();
          Response::stream(body)
        }
      })
      .layer(TraceLog::new());

    let (listener, addr) = listen(&driver);
    let flag = ShutdownFlag::new();
    let srv = Server::with_listener(listener)
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(50)))
      .with_shutdown_flag(flag);
    let srv_task = spawn_local(async move { srv.serve(app).await });

    let mut client = connect(&driver, addr).await;
    client.send(&request("GET", "/io-err", "x", &[], &[])).await;
    let _ = client.recv_head().await;
    drop(client);
    dropped.set(true);

    wait_for_log().await;
    drop(srv_task);

    assert_eq!(LOG_CNT.with(Cell::get), 1);
    assert_eq!(LOG_LVL.with(Cell::get), Some(Level::Error));
    assert_eq!(
      LOG_OUTCOME.with(|cell| cell.borrow().clone()),
      Some("io_err".to_owned())
    );
  });
}

#[test]
fn trace_log_maps_4xx_and_5xx_status() {
  let app = || {
    Router::new()
      .get("/err", || async {
        Response::new(StatusCode::INTERNAL_SERVER_ERROR)
      })
      .layer(TraceLog::new())
  };

  init_test_logger(LevelFilter::Info);
  let resp = run_once(app(), &request("GET", "/missing", "x", &[], &[]));
  assert_eq!(resp.status, 404);
  assert_eq!(LOG_CNT.with(Cell::get), 1);
  assert_eq!(LOG_LVL.with(Cell::get), Some(Level::Warn));
  assert_eq!(LOG_OUTCOME.with(|cell| cell.borrow().clone()), None);
  let msg = LOG_MSG.with(|msg| msg.borrow().clone());
  assert!(msg.starts_with("GET /missing 404 127.0.0.1 "), "msg: {msg}");

  init_test_logger(LevelFilter::Info);
  let resp = run_once(app(), &request("GET", "/err", "x", &[], &[]));
  assert_eq!(resp.status, 500);
  assert_eq!(LOG_CNT.with(Cell::get), 1);
  assert_eq!(LOG_LVL.with(Cell::get), Some(Level::Error));
  assert_eq!(LOG_OUTCOME.with(|cell| cell.borrow().clone()), None);
  let msg = LOG_MSG.with(|msg| msg.borrow().clone());
  assert!(msg.starts_with("GET /err 500 127.0.0.1 "), "msg: {msg}");
  assert_eq!(DurFmt(Duration::from_micros(42)).to_string(), "42us");
  assert_eq!(DurFmt(Duration::from_millis(12)).to_string(), "12ms");
  let _header_li: HeaderLi = Default::default();
  let _ver = Version::Http11;
}
