//! Request timing log middleware.

use core::{
  fmt::{Display, Formatter, Result as FmtResult},
  net::IpAddr,
  time::Duration,
};
use std::{borrow::Cow, time::Instant};

use hio_http_base::vocab::Method;
use hio_srv::{Ctx as SrvCtx, Layer, Response, Service, StreamDone, StreamOutcome};
use log::{
  Level, Record,
  kv::{Error as KvError, Key, Source, Value, VisitSource},
  log_enabled, logger,
};

use crate::real_ip::real_ip_of;

/// Log target of the middleware.
const TARGET: &str = "hio_srv_mw::trace";

/// Logs method, path, status, resolved client IP, elapsed time and byte count.
///
/// For buffered responses, `byte` records `Response::body_len` when the inner
/// service returns, before builtin write-time compression or
/// `CompressLayer::new` / `with_cfg`; place a custom `CompressLayer::with_stack`
/// inside `TraceLog` if `byte` should reflect the encoded buffered length.
/// For streaming responses (including deferred-head RPC batches), logging is
/// deferred until the stream completes, aborts or errors, so elapsed time,
/// status and `byte` reflect the actual wire payload bytes written after
/// compression. No time is measured and nothing is allocated when the target
/// does not emit at `Error` or above.
#[derive(Debug, Clone, Copy, Default)]
pub struct TraceLog;

impl TraceLog {
  /// Builds the middleware.
  #[inline]
  pub const fn new() -> Self {
    Self
  }
}

/// Service produced by [`TraceLog`].
pub struct TraceLogSvc<Inner> {
  /// Wrapped service.
  inner: Inner,
}

impl<Inner> Layer<Inner> for TraceLog {
  type Service = TraceLogSvc<Inner>;

  #[inline]
  fn wrap(&self, inner: Inner) -> Self::Service {
    TraceLogSvc { inner }
  }
}

impl<S, Inner: Service<S>> Service<S> for TraceLogSvc<Inner> {
  async fn call(&self, ctx: SrvCtx<S>) -> Response {
    if !log_enabled!(target: TARGET, Level::Error) {
      return self.inner.call(ctx).await;
    }
    let method = match ctx.method() {
      Method::Other => Cow::Owned(ctx.method_str().to_owned()),
      method => Cow::Borrowed(method.as_str()),
    };
    let path = ctx.path().to_owned();
    let ip = real_ip_of(&ctx);
    let start = Instant::now();
    let resp = self.inner.call(ctx).await;
    if resp.is_stream() {
      return resp.on_stream_done(move |done| {
        emit(&method, &path, ip, start.elapsed(), done);
      });
    }
    let done = StreamDone {
      status: resp.status(),
      byte_cnt: resp.body_len().unwrap_or(0),
      outcome: StreamOutcome::Completed,
    };
    emit(&method, &path, ip, start.elapsed(), done);
    resp
  }
}

/// Concise human-readable duration (`us` / `ms` / `s`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DurFmt(pub Duration);

impl Display for DurFmt {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    let us = self.0.as_micros();
    if us < 1_000 {
      return write!(f, "{us}us");
    }
    if us < 1_000_000 {
      let ms = us / 1_000;
      let tenth = (us % 1_000) / 100;
      return if tenth == 0 {
        write!(f, "{ms}ms")
      } else {
        write!(f, "{ms}.{tenth}ms")
      };
    }
    let ms = us / 1_000;
    let sec = ms / 1_000;
    let hundredth = (ms % 1_000) / 10;
    if hundredth == 0 {
      write!(f, "{sec}s")
    } else {
      write!(f, "{sec}.{hundredth:02}s")
    }
  }
}

/// Stack-allocated structured metadata for one HTTP trace record.
struct TraceKv {
  /// Written or buffered response body length.
  byte_cnt: u64,
  /// Non-normal stream outcome label.
  outcome: Option<&'static str>,
}

impl Source for TraceKv {
  fn visit<'kvs>(&'kvs self, visitor: &mut dyn VisitSource<'kvs>) -> Result<(), KvError> {
    visitor.visit_pair(Key::from_str_static("byte"), Value::from(self.byte_cnt))?;
    if let Some(outcome) = self.outcome {
      visitor.visit_pair(Key::from_str_static("outcome"), Value::from(outcome))?;
    }
    Ok(())
  }
}

/// Emits one trace record with severity derived from status and stream outcome.
fn emit(method: &str, path: &str, ip: IpAddr, elapsed: Duration, done: StreamDone) {
  let status = done.status.as_u16();
  let level = if status >= 500 || done.outcome == StreamOutcome::IoErr {
    Level::Error
  } else if status >= 400 || done.outcome == StreamOutcome::Aborted {
    Level::Warn
  } else {
    Level::Info
  };
  if !log_enabled!(target: TARGET, level) {
    return;
  }
  let outcome = match done.outcome {
    StreamOutcome::Completed => None,
    StreamOutcome::Aborted => Some("aborted"),
    StreamOutcome::IoErr => Some("io_err"),
  };
  let kv = TraceKv {
    byte_cnt: done.byte_cnt,
    outcome,
  };
  let dur = DurFmt(elapsed);
  logger().log(
    &Record::builder()
      .level(level)
      .target(TARGET)
      .file_static(None)
      .line(None)
      .key_values(&kv)
      .args(format_args!("{method} {path} {status} {ip} {dur}"))
      .build(),
  );
}
