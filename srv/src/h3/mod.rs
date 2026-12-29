//! HTTP/3 feature integration: a dual TCP/UDP server and the HTTP/3 request
//! loop over one shared router.
//!
//! [`Server::serve_h3`] binds a UDP socket on the same address as the TCP
//! listener, drives [`hio_quic::Endpoint`] and accepts HTTP/3 connections.
//! Every decoded request goes through the same [`crate::Ctx`], router, deferred
//! head and streaming body as HTTP/1.1 and HTTP/2. On shutdown each connection
//! sends `GOAWAY` with the highest accepted stream identifier, keeps accepted
//! streams running and lets the QUIC endpoint drain short-header packets until
//! the in-flight gate closes.

pub(crate) mod head;
mod write;

use core::{net::SocketAddr, pin::pin, result::Result as StdResult, time::Duration};
use std::{
  io::{Error as IoError, Result as IoResultStd},
  rc::Rc,
};

use hio_buf::LocalBuf;
use hio_exec::{
  Deadline, Either, select, spawn_local, timeout, timeout_at as exec_timeout_at, try_now_ns,
};
use hio_h3::{Error as H3Error, H3ConnCfg, H3Request, H3ServerConn, RequestBody, code as h3_code};
use hio_quic::{Endpoint, Error as QuicError, ServerCfg};
use hio_signal::ShutdownFlag;
use hio_sync::{Gate, Notify};
use hio_trait::{IoResult, SignalDriver, TcpDriver, UdpDriver};
use hio_udp::UdpSock;
use log::{debug, warn};

#[cfg(feature = "compress")]
use crate::compress::{CompressCfg, decompress_request_body};
#[cfg(feature = "compress")]
use crate::response::Response;
use crate::{
  ctx::{Ctx, PeerAddr},
  error::SrvError,
  http::RespCompress,
  layer::Service,
  req_body::{REQ_STREAM_CAP, REQ_STREAM_CHUNK_MAX, ReqBody, ReqBodyTx},
  router::Router,
  server::{App, CONN_TARGET, Server, dur_to_ns, wait_shutdown},
};

/// Bound on the shutdown `GOAWAY` write, so a peer that stopped reading cannot
/// stall the drain.
const GOAWAY_TIMEOUT: Duration = Duration::from_secs(1);

/// HTTP/3 listener configuration of [`Server::serve_h3`].
///
/// The server-wide [`crate::SrvCfg`] fields drive every HTTP/3 connection, so
/// this type only carries the transport and the QPACK table tuning that
/// `SrvCfg` does not own.
pub struct H3Cfg {
  /// UDP address to bind; its port should match the TCP listener.
  pub bind: SocketAddr,
  /// QUIC endpoint and TLS configuration. The TLS configuration must list
  /// [`hio_h3::ALPN_H3`] in `alpn_protocols`.
  pub quic: ServerCfg,
  /// QPACK dynamic table capacity every connection advertises.
  pub qpack_max_table_capacity: u32,
  /// QPACK blocked streams every connection advertises.
  pub qpack_blocked_stream: u64,
}

impl H3Cfg {
  /// Builds a configuration with the crate defaults.
  #[inline]
  pub fn new(bind: SocketAddr, quic: ServerCfg) -> Self {
    let conn = H3ConnCfg::default();
    Self {
      bind,
      quic,
      qpack_max_table_capacity: conn.qpack_max_table_capacity,
      qpack_blocked_stream: conn.qpack_blocked_stream,
    }
  }

  /// Replaces the QPACK table tuning.
  #[inline]
  pub fn with_qpack(mut self, max_table_capacity: u32, blocked_stream: u64) -> Self {
    self.qpack_max_table_capacity = max_table_capacity;
    self.qpack_blocked_stream = blocked_stream;
    self
  }
}

impl<D: TcpDriver> Server<D> {
  /// Serves HTTP/1.1 over TCP and HTTP/3 over UDP on one port.
  ///
  /// The TCP side also speaks HTTP/2 when the `h2` feature is enabled; without
  /// it an `h2` ALPN connection is closed after the handshake.
  ///
  /// Both transports share one router, one shutdown latch and the same
  /// [`crate::Ctx`] model. `Alt-Svc` is advertised when
  /// [`Server::with_alt_svc`] configured a port.
  ///
  /// # Errors
  ///
  /// Returns the UDP bind failure, the QUIC endpoint creation failure, or the
  /// TCP accept failure.
  pub async fn serve_h3<S, C>(self, router: Router<S, C>, h3: H3Cfg) -> IoResult<()>
  where
    D: UdpDriver + SignalDriver,
    D::Sock: hio_trait::AsKtlsFd,
    S: 'static,
    C: Service<S> + 'static,
  {
    let cfg = self.cfg;
    let mut quic = h3.quic;
    // One drain window governs both transports: the QUIC endpoint must not
    // close connections before the HTTP/3 gate finished draining them.
    quic.cfg.drain_ms = duration_ms(cfg.drain_timeout);
    let quic_drain = Duration::from_millis(quic.cfg.drain_ms);
    let max_request = quic
      .cfg
      .max_stream_bidi
      .min(u64::from(cfg.max_stream_limit)) as usize;
    let sock = UdpSock::bind(self.listener.net_core().clone(), h3.bind)?;
    let endpoint = Rc::new(Endpoint::server(sock, quic).map_err(IoError::other)?);
    // Only a caller-configured latch arms process signals; an internal latch
    // still drives the QUIC drain, but it must not install SIGINT/SIGTERM.
    let arm_signals = self.shutdown.is_some();
    let flag = self.shutdown.clone().unwrap_or_default();
    let alt_svc = self.alt_svc;
    let router = App::new(router, cfg.max_request);
    let notify = Rc::new(Notify::new());
    let conn_gate = Rc::new(Gate::new());
    // Server-wide limits are the only source, so no H3Cfg field can be silently
    // ignored; H3Cfg only adds the QPACK tuning SrvCfg does not own.
    let conn = H3ConnCfg {
      max_head_len: cfg.max_head_len,
      max_header_cnt: cfg.max_header_cnt,
      max_body_len: cfg.max_body_len,
      read_timeout: cfg.read_timeout,
      head_timeout: cfg.head_timeout,
      qpack_max_table_capacity: h3.qpack_max_table_capacity,
      qpack_blocked_stream: h3.qpack_blocked_stream,
    };
    let plan = ServePlan {
      max_request,
      body_timeout: cfg.body_timeout,
      stream_body: cfg.stream_body,
      conn,
      alt_svc,
      drain_timeout: cfg.drain_timeout,
      #[cfg(feature = "compress")]
      compress: cfg.compress,
    };

    let quic_task = spawn_local({
      let endpoint = Rc::clone(&endpoint);
      let flag = flag.clone();
      async move {
        endpoint
          .run(&flag)
          .await
          .map_err(|err| IoError::other(err).into())
      }
    });
    let h3_task = spawn_local(serve_h3_accept(
      endpoint,
      Rc::clone(&router),
      plan,
      flag.clone(),
      Rc::clone(&notify),
      Rc::clone(&conn_gate),
    ));
    let mut tcp = pin!(self.with_shutdown_flag(flag.clone()).serve_shared(
      Rc::clone(&router),
      Rc::clone(&notify),
      arm_signals
    ));
    let mut h3 = pin!(h3_task);
    let mut quic = pin!(quic_task);
    // The end of any one loop stops all three: a TCP accept error or a QUIC
    // endpoint failure must not leave the server silently half-running. The
    // losing handles stay in place because `select` borrows them and drops no
    // task; that lets the drain await the sides that are still running.
    let first = select(&mut tcp, select(&mut h3, &mut quic)).await;
    let mut tcp_res = None;
    let mut h3_done = false;
    let mut quic_done = false;
    let mut failure = None;
    match first {
      Either::Left(res) => tcp_res = Some(res),
      Either::Right(Either::Left(res)) => {
        h3_done = true;
        failure = flat_join(res).err();
      }
      Either::Right(Either::Right(res)) => {
        quic_done = true;
        failure = flat_join(res).err();
      }
    }
    flag.set();
    notify.notify_waiter_li();
    let grace = cfg.drain_timeout.saturating_add(Duration::from_secs(1));
    if !h3_done && let Ok(res) = timeout(grace, &mut h3).await {
      failure = failure.or_else(|| flat_join(res).err());
    }
    let _ = timeout(cfg.drain_timeout, conn_gate.close()).await;
    // The endpoint first waits one drain window before closing every open
    // connection, and each close then waits another window before the
    // connection is reclaimed and the endpoint exits.
    let quic_grace = quic_drain
      .saturating_mul(2)
      .saturating_add(Duration::from_secs(1));
    if !quic_done && let Ok(res) = timeout(quic_grace, &mut quic).await {
      failure = failure.or_else(|| flat_join(res).err());
    }
    let tcp_res = match tcp_res {
      Some(res) => res,
      None => tcp.as_mut().await,
    };
    match failure {
      Some(err) => Err(err),
      None => tcp_res,
    }
  }
}

/// Flattens the executor error and the task result of a spawned HTTP/3 task.
#[inline]
fn flat_join(res: IoResultStd<IoResult<()>>) -> IoResult<()> {
  res?
}

/// Whole milliseconds of `dur`, capped at `u64::MAX`.
#[inline]
fn duration_ms(dur: Duration) -> u64 {
  dur.as_millis().min(u128::from(u64::MAX)) as u64
}

/// Per-server HTTP/3 settings handed to the connection tasks.
#[derive(Debug, Clone, Copy)]
struct ServePlan {
  max_request: usize,
  body_timeout: Duration,
  stream_body: bool,
  /// Connection tuning.
  conn: H3ConnCfg,
  /// Value advertised in `Alt-Svc`.
  alt_svc: Option<&'static str>,
  /// Grace a stop gives in-flight streams.
  drain_timeout: Duration,
  /// Response compression tuning.
  #[cfg(feature = "compress")]
  compress: CompressCfg,
}

/// Accepts HTTP/3 connections until the shutdown latch fires or QUIC drains.
async fn serve_h3_accept<D, S, C>(
  endpoint: Rc<Endpoint<D>>,
  router: Rc<App<S, C>>,
  plan: ServePlan,
  flag: ShutdownFlag,
  notify: Rc<Notify>,
  gate: Rc<Gate>,
) -> IoResult<()>
where
  D: UdpDriver,
  S: 'static,
  C: Service<S> + 'static,
{
  let mut shutdown = pin!(wait_shutdown(Some(flag.clone()), Rc::clone(&notify)));
  loop {
    match select(endpoint.accept(), shutdown.as_mut()).await {
      Either::Left(Ok(conn)) => {
        let Ok(guard) = gate.enter_owned() else {
          break;
        };
        let router = Rc::clone(&router);
        let flag = flag.clone();
        let notify = Rc::clone(&notify);
        spawn_local(async move {
          let _guard = guard;
          let Ok(h3) = H3ServerConn::accept(conn, plan.conn).await else {
            return;
          };
          serve_h3_conn(h3, router, plan, flag, notify).await;
        })
        .detach();
      }
      Either::Left(Err(QuicError::Draining)) => break,
      Either::Left(Err(err)) => return Err(IoError::other(err).into()),
      Either::Right(()) => break,
    }
  }
  Ok(())
}

/// Serves every request of one HTTP/3 connection.
async fn serve_h3_conn<S, C>(
  mut h3: H3ServerConn,
  router: Rc<App<S, C>>,
  plan: ServePlan,
  flag: ShutdownFlag,
  notify: Rc<Notify>,
) where
  S: 'static,
  C: Service<S> + 'static,
{
  let gate = Rc::new(Gate::new());
  let mut shutdown = pin!(wait_shutdown(Some(flag), Rc::clone(&notify)));
  loop {
    match select(h3.accept_request(), shutdown.as_mut()).await {
      Either::Left(Ok(Some(req))) => {
        spawn_request(&gate, &router, plan, req);
      }
      Either::Left(Ok(None)) => break,
      Either::Left(Err(err)) => {
        debug!(target: CONN_TARGET, "h3 conn failed: {err}");
        h3.fail(err);
        h3.stop();
        break;
      }
      Either::Right(()) => {
        // RFC 9114 section 5.2: tell the client which streams were accepted,
        // then stop taking new streams and let every accepted request finish.
        // A peer that stopped reading must not stall the whole drain.
        let _ = timeout(GOAWAY_TIMEOUT, h3.goaway()).await;
        h3.stop();
        while let Some(req) = h3.take_request() {
          spawn_request(&gate, &router, plan, req);
        }
        break;
      }
    }
  }
  let _ = timeout(plan.drain_timeout, gate.close()).await;
  // Stop the QPACK writers as soon as every accepted request finished. A
  // connection that never served a request has nothing the QUIC drain could
  // flush, so it ends at once. A connection that did serve requests stays open:
  // the endpoint drain deadline closes it only after the last response bytes
  // leave the send queue.
  let idle = h3.accepted_max().is_none();
  h3.finish();
  if idle {
    h3.close();
  }
}

/// Runs one request through the shared router under the connection gate.
fn spawn_request<S, C>(gate: &Rc<Gate>, router: &Rc<App<S, C>>, plan: ServePlan, req: H3Request)
where
  S: 'static,
  C: Service<S> + 'static,
{
  let Some(guard) = router.admit(gate, plan.max_request) else {
    reject(req, h3_code::H3_REQUEST_REJECTED);
    return;
  };
  let router = Rc::clone(router);
  spawn_local(async move {
    let _guard = guard;
    serve_h3_request(req, router, plan).await;
  })
  .detach();
}

/// Refuse both directions without disturbing other streams.
fn reject(req: H3Request, code: u64) {
  let _ = req.body.stop_sending(code);
  let _ = req.send.reset(code);
}

/// Runs one HTTP/3 request through the shared router and response writer.
async fn serve_h3_request<S, C>(req: H3Request, router: Rc<App<S, C>>, plan: ServePlan)
where
  S: 'static,
  C: Service<S> + 'static,
{
  let (Some(peer), Ok(req_head)) = (req.peer, head::build_request(&req.head)) else {
    reject(req, h3_code::H3_MESSAGE_ERROR);
    return;
  };
  let (_, mut body, writer) = req.into_part();
  let is_head = req_head.method().is_head();
  #[cfg(feature = "compress")]
  let compress = RespCompress::for_head(&req_head, plan.compress);
  #[cfg(not(feature = "compress"))]
  let compress = RespCompress::default();
  if plan.stream_body {
    if let Some(want) = body.content_length()
      && want > plan.conn.max_body_len as u64
    {
      let _ = body.stop_sending(h3_code::H3_EXCESSIVE_LOAD);
      let _ = writer.reset(h3_code::H3_EXCESSIVE_LOAD);
      return;
    }
    let (tx, req_body) = ReqBody::channel(REQ_STREAM_CAP, body.content_length());
    let ctx = Ctx::with_stream_body(
      PeerAddr::new(peer),
      req_head,
      req_body,
      Rc::clone(&router.state),
    );
    let mut pump = pin!(pump_h3_req_body(
      &mut body,
      tx,
      plan.conn.max_body_len,
      plan.body_timeout,
      peer,
    ));
    let mut pump_done = false;
    let outcome = {
      let mut call = pin!(select(writer.stopped(), router.call(ctx, plan.alt_svc)));
      match select(&mut pump, &mut call).await {
        Either::Left(Ok(())) => {
          pump_done = true;
          match call.await {
            Either::Right(resp) => Ok(Some(resp)),
            Either::Left(_) => Ok(None),
          }
        }
        Either::Left(Err(err)) => Err(err),
        Either::Right(Either::Left(_)) => Ok(None),
        Either::Right(Either::Right(resp)) => Ok(Some(resp)),
      }
    };
    let resp = match outcome {
      Ok(Some(resp)) => resp,
      Ok(None) => return,
      Err(err) => {
        writer.fail(err);
        return;
      }
    };
    if pump_done {
      write::write_response(writer, resp, is_head, compress).await;
    } else {
      let mut write_fut = pin!(write::write_response(writer, resp, is_head, compress));
      match select(&mut pump, &mut write_fut).await {
        Either::Left(Ok(())) | Either::Left(Err(_)) => write_fut.await,
        Either::Right(()) => {}
      }
    }
    return;
  }
  let body_buf = match timeout(plan.body_timeout, body.read_all(plan.conn.max_body_len)).await {
    Err(_) => {
      let _ = body.stop_sending(h3_code::H3_REQUEST_CANCELLED);
      let _ = writer.reset(h3_code::H3_REQUEST_CANCELLED);
      return;
    }
    Ok(Ok(data)) => data,
    Ok(Err(err)) => {
      warn!(target: CONN_TARGET, "h3 body failed peer={peer}: {err}");
      if !err.is_connection() {
        // Stop the request direction too, so a peer that keeps streaming a body
        // we already rejected stops sending it. `fail` resets the response.
        let code = err.code().unwrap_or(h3_code::H3_REQUEST_INCOMPLETE);
        let _ = body.stop_sending(code);
      }
      writer.fail(err);
      return;
    }
  };
  #[cfg(feature = "compress")]
  let body_buf = match decompress_request_body(
    &req_head,
    LocalBuf::from_vec(body_buf),
    plan.compress,
    plan.conn.max_body_len,
  ) {
    Ok(body) => body,
    Err(err) => {
      // Reject only this request: the QUIC connection keeps serving its other
      // streams.
      write::write_response(
        writer,
        Response::new(err.status()),
        is_head,
        RespCompress::default(),
      )
      .await;
      return;
    }
  };
  #[cfg(not(feature = "compress"))]
  let body_buf = LocalBuf::from_vec(body_buf);
  let ctx = Ctx::new(
    PeerAddr::new(peer),
    req_head,
    body_buf,
    Rc::clone(&router.state),
  );
  let Either::Right(resp) = select(writer.stopped(), router.call(ctx, plan.alt_svc)).await else {
    return;
  };
  write::write_response(writer, resp, is_head, compress).await;
}

/// Streams HTTP/3 request body chunks into `tx` under `max_len` and `body_timeout`.
async fn pump_h3_req_body(
  body: &mut RequestBody,
  tx: ReqBodyTx,
  max_len: usize,
  body_timeout: Duration,
  peer: SocketAddr,
) -> StdResult<(), H3Error> {
  let dl = match try_now_ns() {
    Ok(now) => now.saturating_add(dur_to_ns(body_timeout)),
    Err(err) => {
      tx.fail(SrvError::Io(err.into()));
      let _ = body.stop_sending(h3_code::H3_REQUEST_CANCELLED);
      return Ok(());
    }
  };
  let mut total: usize = 0;
  loop {
    let now = match try_now_ns() {
      Ok(now) => now,
      Err(err) => {
        tx.fail(SrvError::Io(err.into()));
        let _ = body.stop_sending(h3_code::H3_REQUEST_CANCELLED);
        return Ok(());
      }
    };
    let chunk_res = if now >= dl {
      tx.fail(SrvError::Timeout);
      let _ = body.stop_sending(h3_code::H3_REQUEST_CANCELLED);
      return Ok(());
    } else {
      match exec_timeout_at(Deadline::Ns(dl), body.next_chunk(REQ_STREAM_CHUNK_MAX)).await {
        Ok(res) => res,
        Err(_) => {
          tx.fail(SrvError::Timeout);
          let _ = body.stop_sending(h3_code::H3_REQUEST_CANCELLED);
          return Ok(());
        }
      }
    };
    let chunk = match chunk_res {
      Ok(Some(chunk)) => chunk,
      Ok(None) => return Ok(()),
      Err(err) => {
        warn!(target: CONN_TARGET, "h3 stream body failed peer={peer}: {err}");
        let srv_err = map_h3_body_err(&err);
        if err.is_connection() {
          tx.fail(srv_err);
          return Err(err);
        }
        let code = err.code().unwrap_or(h3_code::H3_REQUEST_INCOMPLETE);
        let _ = body.stop_sending(code);
        tx.fail(srv_err);
        return Ok(());
      }
    };
    if chunk.len() > max_len.saturating_sub(total) {
      let _ = body.stop_sending(h3_code::H3_EXCESSIVE_LOAD);
      tx.fail(SrvError::BodyTooLarge);
      return Ok(());
    }
    total += chunk.len();
    if chunk.is_empty() {
      continue;
    }
    if tx.send(Ok(LocalBuf::from_vec(chunk))).await.is_err() {
      let _ = body.stop_sending(h3_code::H3_REQUEST_CANCELLED);
      return Ok(());
    }
  }
}

/// Translates an `hio_h3` stream error into the `hio_srv` vocabulary.
fn map_h3_body_err(err: &H3Error) -> SrvError {
  match err.code() {
    Some(h3_code::H3_EXCESSIVE_LOAD) => SrvError::BodyTooLarge,
    Some(h3_code::H3_MESSAGE_ERROR) => SrvError::BadRequest("invalid HTTP/3 request body"),
    _ => SrvError::UnexpectedEof,
  }
}
