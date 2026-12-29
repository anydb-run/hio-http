//! Per-connection HTTP/1.1, HTTP/2 upgrade, and TLS dispatch helpers.

use core::{cell::Cell, net::SocketAddr, pin::pin, time::Duration};
use std::rc::Rc;

use hio_buf::{LocalBuf, LocalBufMut, WriteRentExt};
use hio_exec::{Deadline, Either, select, timeout, timeout_at as exec_timeout_at, try_now_ns};
use hio_tcp::TcpStream;
#[cfg(feature = "tls")]
use hio_tls::TlsAcceptor;
#[cfg(feature = "tls")]
use hio_trait::AsKtlsFd;
use hio_trait::{AsyncReadRent, AsyncWriteRent, AsyncWriteRentVec, TcpDriver};
use itoa::Buffer;
use log::{debug, warn};

#[cfg(feature = "compress")]
use crate::compress::decompress_request_body;
#[cfg(feature = "h2")]
use crate::h2::{H2Cfg, PrefixedIo, Probe, ServeCfg, probe_preface, serve};
#[cfg(feature = "h2")]
use crate::server::SrvCfg;
use crate::{
  ctx::{Ctx, PeerAddr},
  error::{Result, SrvError},
  h1::{BodyMode, H1Cfg, H1Conn, RequestHead},
  http::{RespCompress, StatusCode, Version},
  layer::Service,
  req_body::{ExpectGate, REQ_STREAM_CAP, REQ_STREAM_CHUNK_MAX, ReqBody, ReqBodyTx},
  server::{CONN_TARGET, ConnEnv, dur_to_ns, wait_shutdown},
  write::{RespMeta, write_response},
  write_file::{FileWriteIo, PlainTcpIo},
};

/// Runs one accepted connection, optionally through a TLS handshake.
#[cfg(feature = "tls")]
pub(super) async fn serve_one<D, S, C>(
  stream: TcpStream<D>,
  peer: SocketAddr,
  env: ConnEnv<S, C, D>,
  tls: Option<TlsAcceptor>,
) -> Result<()>
where
  D: TcpDriver,
  D::Sock: AsKtlsFd,
  S: 'static,
  C: Service<S> + 'static,
{
  match tls {
    Some(acceptor) => {
      // A peer that stalls before its ClientHello is closed once the head
      // budget elapses instead of parking the handshake and its drain guard
      // forever.
      let tls_stream = match timeout(env.cfg.head_timeout, acceptor.accept(stream)).await {
        Ok(Ok(stream)) => stream,
        Ok(Err(err)) => {
          debug!(target: CONN_TARGET, "tls accept failed peer={peer}: {err}");
          return Ok(());
        }
        Err(_) => {
          warn!(
            target: CONN_TARGET,
            "tls handshake timeout peer={peer} budget_ms={}",
            env.cfg.head_timeout.as_millis()
          );
          return Ok(());
        }
      };
      #[cfg(feature = "h2")]
      if tls_stream.alpn_protocol() == Some(b"h2".as_slice()) {
        let (rx, tx) = tls_stream.into_split_with(|tcp| tcp.into_split());
        return serve(
          rx,
          tx,
          ServeCfg {
            peer,
            router: env.router,
            cfg: h2cfg(&env.cfg),
            flag: env.flag,
            notify: env.notify,
            prefaced: false,
            alt_svc: env.alt_svc,
          },
        )
        .await;
      }
      if tls_stream
        .alpn_protocol()
        .is_some_and(|proto| proto != b"http/1.1")
      {
        return Ok(());
      }
      handle_conn(tls_stream, peer, env).await
    }
    None => serve_plain(stream, peer, env).await,
  }
}

/// Runs one accepted plain connection, probing for the HTTP/2 preface.
#[cfg(all(not(feature = "tls"), feature = "h2"))]
pub(super) async fn serve_one<D, S, C>(
  stream: TcpStream<D>,
  peer: SocketAddr,
  env: ConnEnv<S, C, D>,
) -> Result<()>
where
  D: TcpDriver,
  S: 'static,
  C: Service<S> + 'static,
{
  serve_plain(stream, peer, env).await
}

/// Runs one accepted plain connection without HTTP/2.
#[cfg(all(not(feature = "tls"), not(feature = "h2")))]
pub(super) async fn serve_one<D, S, C>(
  stream: TcpStream<D>,
  peer: SocketAddr,
  env: ConnEnv<S, C, D>,
) -> Result<()>
where
  D: TcpDriver,
  C: Service<S>,
{
  serve_plain(stream, peer, env).await
}

/// Probes the first bytes of a plain connection for the HTTP/2 preface.
#[cfg(feature = "h2")]
async fn serve_plain<D, S, C>(
  mut stream: TcpStream<D>,
  peer: SocketAddr,
  env: ConnEnv<S, C, D>,
) -> Result<()>
where
  D: TcpDriver,
  S: 'static,
  C: Service<S> + 'static,
{
  let probe = match timeout(env.cfg.head_timeout, probe_preface(&mut stream)).await {
    Ok(probe) => probe,
    Err(_) => {
      warn!(
        target: CONN_TARGET,
        "h2 preface probe timeout peer={peer} budget_ms={}",
        env.cfg.head_timeout.as_millis()
      );
      return Ok(());
    }
  };
  match probe {
    Probe::H2 => {
      let (rx, tx) = stream.into_split();
      serve(
        rx,
        tx,
        ServeCfg {
          peer,
          router: env.router,
          cfg: h2cfg(&env.cfg),
          flag: env.flag,
          notify: env.notify,
          prefaced: true,
          alt_svc: env.alt_svc,
        },
      )
      .await
    }
    Probe::H1(prefix) => {
      let send_file = env.send_file;
      handle_conn(
        PlainTcpIo::new(PrefixedIo::new(stream, prefix), send_file),
        peer,
        env,
      )
      .await
    }
    Probe::Eof => Ok(()),
  }
}

/// Serves a plain connection without HTTP/2.
#[cfg(not(feature = "h2"))]
async fn serve_plain<D, S, C>(
  stream: TcpStream<D>,
  peer: SocketAddr,
  env: ConnEnv<S, C, D>,
) -> Result<()>
where
  D: TcpDriver,
  C: Service<S>,
{
  let send_file = env.send_file;
  handle_conn(PlainTcpIo::new(stream, send_file), peer, env).await
}

/// Builds the HTTP/2 tuning from the server configuration.
#[cfg(feature = "h2")]
fn h2cfg(cfg: &SrvCfg) -> H2Cfg {
  H2Cfg {
    max_head_len: cfg.max_head_len,
    max_header_cnt: cfg.max_header_cnt,
    max_body_len: cfg.max_body_len,
    max_stream: cfg.max_stream_limit,
    drain_timeout: cfg.drain_timeout,
    read_timeout: cfg.read_timeout,
    head_timeout: cfg.head_timeout,
    body_timeout: cfg.body_timeout,
    stream_body: cfg.stream_body,
    #[cfg(feature = "compress")]
    compress: cfg.compress,
  }
}

/// Serves every request of one connection.
async fn handle_conn<I, S, C, D>(io: I, peer: SocketAddr, env: ConnEnv<S, C, D>) -> Result<()>
where
  I: AsyncReadRent + FileWriteIo,
  C: Service<S>,
  D: TcpDriver,
{
  let h1 = H1Cfg::new()
    .with_max_head_len(env.cfg.max_head_len)
    .with_max_header_cnt(env.cfg.max_header_cnt);
  let mut conn = H1Conn::with_cfg(io, h1);
  conn.set_read_timeout(env.cfg.read_timeout);
  conn.set_head_timeout(env.cfg.head_timeout);
  // The first head is read even after the latch is hit: the connection was
  // already accepted, so resetting it would lose a client request during a
  // listener handover. Later heads honour the latch and close keep-alive.
  let mut first_head = true;
  loop {
    if !first_head && env.flag.as_ref().is_some_and(|flag| flag.hit()) {
      break;
    }
    let Some(head) = next_head(&mut conn, &env, !first_head, peer).await? else {
      break;
    };
    first_head = false;
    let version = head.version();
    let Some(_guard) = env.router.enter() else {
      respond_error(conn.io_mut(), StatusCode::SERVICE_UNAVAILABLE, version).await;
      return Ok(());
    };
    let expect = check_expect(conn.io_mut(), &head, version, env.cfg.max_body_len).await?;
    if expect == ExpectMode::Rejected {
      return Ok(());
    }
    let is_head = head.method().is_head();
    let req_keep = head.keep_alive() && expect != ExpectMode::EmptyBodyContinue;
    #[cfg(feature = "compress")]
    let compress = RespCompress::for_head(&head, env.cfg.compress);
    #[cfg(not(feature = "compress"))]
    let compress = RespCompress::default();
    let (resp, body_drained) = if env.cfg.stream_body {
      if let BodyMode::Length(len) = conn.body_mode()
        && len > env.cfg.max_body_len as u64
      {
        warn!(target: CONN_TARGET, "h1 bad body peer={peer}: body too large");
        respond_error(conn.io_mut(), StatusCode::PAYLOAD_TOO_LARGE, version).await;
        return Ok(());
      }
      if matches!(conn.body_mode(), BodyMode::Empty | BodyMode::Length(0)) {
        if let Err(err) = conn.read_body(0).await {
          debug!(target: CONN_TARGET, "h1 empty body closed peer={peer}: {err}");
          return Ok(());
        }
        let ctx = Ctx::with_stream_body(
          PeerAddr::new(peer),
          head,
          ReqBody::empty(),
          Rc::clone(&env.router.state),
        );
        (env.router.call(ctx, env.alt_svc).await, true)
      } else {
        let len_hint = match conn.body_mode() {
          BodyMode::Length(n) => Some(n),
          _ => None,
        };
        let expect_gate = (expect == ExpectMode::DelayContinue).then(ExpectGate::new);
        let (tx, req_body) = ReqBody::channel(REQ_STREAM_CAP, len_hint);
        let req_body = req_body.with_expect(expect_gate.clone());
        let ctx = Ctx::with_stream_body(
          PeerAddr::new(peer),
          head,
          req_body,
          Rc::clone(&env.router.state),
        )
        .with_expect_continue(expect_gate.clone());
        let drained = Cell::new(false);
        let mut pump = pin!(pump_h1_req_body(
          &mut conn,
          tx,
          env.cfg.max_body_len,
          env.cfg.body_timeout,
          &drained,
          expect_gate,
        ));
        let mut fut = pin!(env.router.call(ctx, env.alt_svc));
        match select(&mut pump, &mut fut).await {
          Either::Left(_) => (fut.await, drained.get()),
          Either::Right(resp) => (resp, drained.get()),
        }
      }
    } else {
      // Buffered mode (`stream_body == false`) must collect the entire request
      // body before invoking the router, so `100 Continue` cannot be deferred
      // to the handler and is confirmed eagerly before reading the payload.
      if expect == ExpectMode::DelayContinue
        && let Err(err) = send_100_continue(conn.io_mut()).await
      {
        debug!(target: CONN_TARGET, "h1 100-continue write failed peer={peer}: {err}");
        return Ok(());
      }
      let body = match timeout(env.cfg.body_timeout, conn.read_body(env.cfg.max_body_len))
        .await
        .unwrap_or(Err(SrvError::Timeout))
      {
        Ok(body) => body,
        Err(err) => {
          if matches!(err, SrvError::Timeout) {
            warn!(target: CONN_TARGET, "h1 body timeout peer={peer}: {err}");
          } else if SrvError::is_client_error(&err) {
            warn!(target: CONN_TARGET, "h1 bad body peer={peer}: {err}");
          } else {
            debug!(target: CONN_TARGET, "h1 body read closed peer={peer}: {err}");
          }
          if SrvError::is_client_error(&err) {
            respond_error(conn.io_mut(), err.status(), version).await;
          }
          return Ok(());
        }
      };
      #[cfg(feature = "compress")]
      let body = match decompress_request_body(&head, body, env.cfg.compress, env.cfg.max_body_len)
      {
        Ok(body) => body,
        Err(err) => {
          warn!(target: CONN_TARGET, "h1 body decode peer={peer}: {err:?}");
          respond_error(conn.io_mut(), err.status(), version).await;
          return Ok(());
        }
      };
      let ctx = Ctx::new(
        PeerAddr::new(peer),
        head,
        body,
        Rc::clone(&env.router.state),
      );
      (env.router.call(ctx, env.alt_svc).await, true)
    };
    let meta = RespMeta {
      version,
      is_head,
      req_keep_alive: req_keep,
      keep_alive: env.cfg.keep_alive && body_drained,
      compress,
    };
    let keep = match write_response(conn.io_mut(), resp, meta).await {
      Ok(keep) => keep,
      Err(err) => {
        debug!(target: CONN_TARGET, "h1 write failed peer={peer}: {err}");
        return Ok(());
      }
    };
    if !keep {
      break;
    }
  }
  let _ = conn.io_mut().shutdown().await;
  Ok(())
}

/// Waits for the next request head, or `None` when the connection must close.
///
/// `honor_shutdown` is false for the first head of an already accepted
/// connection: the peer owns that request even if the latch was hit between
/// `accept` and the first read.
async fn next_head<I, S, C, D>(
  conn: &mut H1Conn<I>,
  env: &ConnEnv<S, C, D>,
  honor_shutdown: bool,
  peer: SocketAddr,
) -> Result<Option<RequestHead>>
where
  I: AsyncReadRent + AsyncWriteRentVec,
  D: TcpDriver,
{
  let head = if honor_shutdown {
    match select(
      conn.read_head(),
      wait_shutdown(env.flag.clone(), Rc::clone(&env.notify)),
    )
    .await
    {
      Either::Left(head) => head,
      Either::Right(()) => return Ok(None),
    }
  } else {
    conn.read_head().await
  };
  match head {
    Ok(head) => Ok(Some(head)),
    Err(err) => {
      if matches!(err, SrvError::Timeout) && !honor_shutdown {
        warn!(target: CONN_TARGET, "h1 head timeout peer={peer}: {err}");
      } else if matches!(err, SrvError::Timeout) {
        debug!(target: CONN_TARGET, "h1 keep-alive timeout peer={peer}: {err}");
      } else if SrvError::is_client_error(&err) {
        warn!(target: CONN_TARGET, "h1 bad head peer={peer}: {err}");
      }
      if SrvError::is_client_error(&err) {
        respond_error(conn.io_mut(), err.status(), Version::Http11).await;
      }
      Ok(None)
    }
  }
}

/// Classification of a request's `Expect` header for HTTP/1.x handling.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ExpectMode {
  /// No `Expect: 100-continue` handling applies.
  None,
  /// HTTP/1.x request with an empty body carried `Expect: 100-continue`:
  /// suppress `100 Continue` and disable keep-alive.
  EmptyBodyContinue,
  /// HTTP/1.1 non-empty request carried `Expect: 100-continue`: confirm lazily
  /// on handler body pull or `Ctx::send_continue`.
  DelayContinue,
  /// Expectation check failed (`417` or `413` already written).
  Rejected,
}

/// Validates every `Expect` field and determines whether `100 Continue` applies.
async fn check_expect<I: AsyncWriteRent>(
  io: &mut I,
  head: &RequestHead,
  version: Version,
  max_body_len: usize,
) -> Result<ExpectMode> {
  let mut expect_continue = false;
  for val in head.header_all("expect") {
    for token in val.split(',') {
      let token = token.trim();
      if token.eq_ignore_ascii_case("100-continue") {
        expect_continue = true;
      } else {
        respond_error(io, StatusCode::EXPECTATION_FAILED, version).await;
        return Ok(ExpectMode::Rejected);
      }
    }
  }
  if !expect_continue {
    return Ok(ExpectMode::None);
  }
  if head.body_mode() == BodyMode::Empty {
    return Ok(ExpectMode::EmptyBodyContinue);
  }
  if version != Version::Http11 {
    return Ok(ExpectMode::None);
  }
  if let BodyMode::Length(len) = head.body_mode()
    && len > max_body_len as u64
  {
    respond_error(io, StatusCode::PAYLOAD_TOO_LARGE, version).await;
    return Ok(ExpectMode::Rejected);
  }
  Ok(ExpectMode::DelayContinue)
}

/// Writes `HTTP/1.1 100 Continue` and flushes it to the transport.
async fn send_100_continue<I: AsyncWriteRent>(io: &mut I) -> Result<()> {
  let (res, _) = io
    .write_all(LocalBuf::from_static(b"HTTP/1.1 100 Continue\r\n\r\n"))
    .await;
  res.map_err(SrvError::Io)?;
  io.flush().await.map_err(SrvError::Io)
}

/// Marks a deferred `ExpectGate` as failed if the pump exits before sending `100 Continue`.
struct ExpectPumpGuard(Option<Rc<ExpectGate>>);

impl Drop for ExpectPumpGuard {
  fn drop(&mut self) {
    if let Some(gate) = self.0.take() {
      gate.mark_failed();
    }
  }
}

/// Writes a minimal error response and closes the connection.
async fn respond_error<I: AsyncWriteRent>(io: &mut I, status: StatusCode, version: Version) {
  let mut out = LocalBufMut::with_cap(96);
  out.put_slice(if version == Version::Http10 {
    b"HTTP/1.0 "
  } else {
    b"HTTP/1.1 "
  });
  let mut num = Buffer::new();
  out.put_slice(num.format(status.as_u16()).as_bytes());
  out.put_u8(b' ');
  out.put_slice(status.reason().as_bytes());
  out.put_slice(b"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
  let _ = io.write_all(out.freeze()).await;
}

/// Streams HTTP/1.1 body chunks into `tx` with bounded memory and timeout.
async fn pump_h1_req_body<I>(
  conn: &mut H1Conn<I>,
  tx: ReqBodyTx,
  max_len: usize,
  body_timeout: Duration,
  drained: &Cell<bool>,
  expect_gate: Option<Rc<ExpectGate>>,
) where
  I: AsyncReadRent + AsyncWriteRentVec,
{
  let _expect_guard = ExpectPumpGuard(expect_gate.as_ref().map(Rc::clone));
  if let Some(gate) = expect_gate {
    if !gate.wait_request().await {
      return;
    }
    if let Err(err) = send_100_continue(conn.io_mut()).await {
      gate.mark_failed();
      tx.fail(err);
      return;
    }
    gate.mark_sent();
  }
  let dl = match try_now_ns() {
    Ok(now) => now.saturating_add(dur_to_ns(body_timeout)),
    Err(err) => {
      tx.fail(SrvError::Io(err.into()));
      return;
    }
  };
  let mut total: usize = 0;
  loop {
    let now = match try_now_ns() {
      Ok(now) => now,
      Err(err) => {
        tx.fail(SrvError::Io(err.into()));
        return;
      }
    };
    let chunk_res = if now >= dl {
      Err(SrvError::Timeout)
    } else {
      match exec_timeout_at(Deadline::Ns(dl), conn.read_body_chunk()).await {
        Ok(res) => res,
        Err(_) => Err(SrvError::Timeout),
      }
    };
    let buf = match chunk_res {
      Ok(Some(chunk)) => {
        let take = chunk.len().min(REQ_STREAM_CHUNK_MAX);
        if take > max_len.saturating_sub(total) {
          tx.fail(SrvError::BodyTooLarge);
          return;
        }
        total += take;
        let out = LocalBuf::copy_from_slice(&chunk[..take]);
        conn.consume_body(take);
        out
      }
      Ok(None) => {
        drained.set(true);
        return;
      }
      Err(err) => {
        tx.fail(err);
        return;
      }
    };
    if buf.is_empty() {
      continue;
    }
    if tx.send(Ok(buf)).await.is_err() {
      return;
    }
  }
}
