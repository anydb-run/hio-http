//! Server listener, connection loop and graceful drain.
//!
//! One accepted connection is served by one local task. A plaintext connection
//! is first probed for the HTTP/2 preface and handed to the HTTP/2 connection
//! when it matches, while TLS dispatches on ALPN. Both protocols share the same
//! router, middleware, `Ctx`, `Response` and streaming body, and a graceful stop
//! drains in-flight requests on either one.

use core::{net::SocketAddr, pin::pin, time::Duration};
use std::rc::Rc;

use hio_buf::{LocalBuf, LocalBufMut, WriteRentExt};
use hio_exec::{Either, select, sleep, spawn_local, timeout};
use hio_net::{NetCore, ToSockAddr};
use hio_signal::ShutdownFlag;
use hio_sync::{Gate, GateGuardOwned, Notify};
use hio_tcp::{TcpListener, TcpStream};
#[cfg(feature = "tls")]
use hio_tls::TlsAcceptor;
use hio_trait::{
  AsKtlsFd, AsyncReadRent, AsyncWriteRent, AsyncWriteRentVec, IoResult, SignalDriver, TcpDriver,
};
use itoa::Buffer;
use log::{debug, warn};

#[cfg(feature = "compress")]
use crate::compress::{CompressCfg, decompress_request_body};
#[cfg(feature = "h2")]
use crate::h2::{H2Cfg, PrefixedIo, Probe, ServeCfg, probe_preface, serve};
use crate::{
  ctx::{Ctx, PeerAddr},
  error::{Result, SrvError},
  h1::{BodyMode, DEFAULT_MAX_FIELD_CNT, DEFAULT_MAX_HEAD_LEN, H1Cfg, H1Conn, RequestHead},
  http::{RespCompress, StatusCode, Version},
  layer::Service,
  response::{Response, alt_svc_value},
  router::Router,
  write::{RespMeta, write_response},
};

/// Default ceiling of one request body.
pub const DEFAULT_MAX_BODY_LEN: usize = 16 * 1024 * 1024;
/// Default maximum gap between reads.
pub const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(30);
/// Default total budget for receiving a request body.
pub const DEFAULT_BODY_TIMEOUT: Duration = Duration::from_secs(60);
/// Maximum in-flight requests across all connections served by one router.
pub const DEFAULT_MAX_REQUEST: usize = 4096;
/// Default drain window of a graceful stop.
pub const DEFAULT_DRAIN_TIMEOUT: Duration = Duration::from_secs(10);
/// Default concurrent stream limit an HTTP/2 connection advertises.
pub const DEFAULT_MAX_STREAM_LIMIT: u32 = 128;
/// Default total budget for receiving one complete request head.
pub const DEFAULT_HEAD_TIMEOUT: Duration = Duration::from_secs(10);
/// Log target for connection-level timeouts and framing diagnostics.
pub(crate) const CONN_TARGET: &str = "hio_srv::conn";
/// Period of the manual shutdown-latch check.
const FLAG_POLL: Duration = Duration::from_millis(50);

/// Server tuning.
#[derive(Debug, Clone, Copy)]
pub struct SrvCfg {
  /// Largest accepted request head.
  pub max_head_len: usize,
  /// Largest accepted field count of one head or trailer section.
  pub max_header_cnt: usize,
  /// Largest accepted request body.
  pub max_body_len: usize,
  /// Total receive time after the head, independent of progress.
  pub body_timeout: Duration,
  /// Concurrent requests across all protocols, from head acceptance through response.
  pub max_request: usize,
  /// Whether a request that allows persistence keeps the connection open.
  pub keep_alive: bool,
  /// Per-read idle timeout, or `None` to wait indefinitely. It bounds one
  /// transport read only; [`SrvCfg::head_timeout`] bounds one complete head.
  pub read_timeout: Option<Duration>,
  /// Total budget of one head, clamped on every transport read. On HTTP/1 and
  /// HTTP/2 it starts at the first buffered head byte; the plaintext HTTP/2
  /// probe and the post-handshake preface read are each bounded by it
  /// separately, so a plaintext connection can spend up to two budgets before a
  /// head completes. A TLS handshake is bounded by it as well, so a peer that
  /// stalls before its ClientHello is closed. HTTP/3 bounds one head with the
  /// same budget. An idle keep-alive wait stays under [`SrvCfg::read_timeout`].
  pub head_timeout: Duration,
  /// Window a graceful stop gives in-flight connections to finish.
  pub drain_timeout: Duration,
  /// Concurrent requests per HTTP/2 or HTTP/3 connection.
  pub max_stream_limit: u32,
  /// Response compression and request decompression tuning.
  #[cfg(feature = "compress")]
  pub compress: CompressCfg,
}

impl SrvCfg {
  /// Config with the crate defaults.
  #[inline]
  pub const fn new() -> Self {
    Self {
      max_head_len: DEFAULT_MAX_HEAD_LEN,
      max_header_cnt: DEFAULT_MAX_FIELD_CNT,
      max_body_len: DEFAULT_MAX_BODY_LEN,
      keep_alive: true,
      read_timeout: Some(DEFAULT_READ_TIMEOUT),
      body_timeout: DEFAULT_BODY_TIMEOUT,
      max_request: DEFAULT_MAX_REQUEST,
      head_timeout: DEFAULT_HEAD_TIMEOUT,
      drain_timeout: DEFAULT_DRAIN_TIMEOUT,
      max_stream_limit: DEFAULT_MAX_STREAM_LIMIT,
      #[cfg(feature = "compress")]
      compress: CompressCfg::new(),
    }
  }

  /// Replaces the head-size ceiling.
  #[inline]
  pub const fn with_max_head_len(mut self, len: usize) -> Self {
    self.max_head_len = len;
    self
  }

  /// Replaces the field-count ceiling.
  #[inline]
  pub const fn with_max_header_cnt(mut self, cnt: usize) -> Self {
    self.max_header_cnt = cnt;
    self
  }

  /// Replaces the body-size ceiling.
  #[inline]
  pub const fn with_max_body_len(mut self, len: usize) -> Self {
    self.max_body_len = len;
    self
  }

  /// Sets whether persistent connections stay open.
  #[inline]
  pub const fn with_keep_alive(mut self, keep_alive: bool) -> Self {
    self.keep_alive = keep_alive;
    self
  }

  /// Sets the per-read idle timeout.
  #[inline]
  pub const fn with_read_timeout(mut self, timeout: Option<Duration>) -> Self {
    self.read_timeout = timeout;
    self
  }

  /// Sets the total budget for receiving one complete request head.
  #[inline]
  pub const fn with_head_timeout(mut self, timeout: Duration) -> Self {
    self.head_timeout = timeout;
    self
  }

  /// Sets the total request-body receive budget.
  #[inline]
  pub const fn with_body_timeout(mut self, timeout: Duration) -> Self {
    self.body_timeout = timeout;
    self
  }

  /// Sets the request limit shared by all connections on this server.
  #[inline]
  pub const fn with_max_request(mut self, cnt: usize) -> Self {
    self.max_request = cnt;
    self
  }

  /// Sets the graceful-drain window.
  #[inline]
  pub const fn with_drain_timeout(mut self, timeout: Duration) -> Self {
    self.drain_timeout = timeout;
    self
  }

  /// Sets the per-connection HTTP/2 and HTTP/3 request limit.
  #[inline]
  pub const fn with_max_stream_limit(mut self, cnt: u32) -> Self {
    self.max_stream_limit = cnt;
    self
  }

  /// Replaces the content-coding tuning.
  #[cfg(feature = "compress")]
  #[inline]
  pub const fn with_compress(mut self, cfg: CompressCfg) -> Self {
    self.compress = cfg;
    self
  }
}

impl Default for SrvCfg {
  #[inline]
  fn default() -> Self {
    Self::new()
  }
}

/// Converts a duration into nanoseconds, saturating at `u64::MAX`.
#[inline]
pub(crate) fn dur_to_ns(dur: Duration) -> u64 {
  u64::try_from(dur.as_nanos()).unwrap_or(u64::MAX)
}

/// The TCP and QUIC listeners share one admission count.
pub(crate) struct App<S, C> {
  pub(crate) state: Rc<S>,
  route: C,
  gate: Rc<Gate>,
  limit: usize,
}

impl<S, C: Service<S>> App<S, C> {
  pub(crate) fn new(router: Router<S, C>, limit: usize) -> Rc<Self> {
    Rc::new(Self {
      state: router.state,
      route: router.route,
      gate: Rc::new(Gate::new()),
      limit,
    })
  }

  fn enter(&self) -> Option<GateGuardOwned> {
    if self.gate.active_cnt() >= self.limit {
      return None;
    }
    self.gate.enter_owned().ok()
  }

  /// Keep both charges until the last owner of the request drops.
  #[cfg(any(feature = "h2", feature = "h3"))]
  pub(crate) fn admit(
    &self,
    conn: &Rc<Gate>,
    limit: usize,
  ) -> Option<(GateGuardOwned, GateGuardOwned)> {
    if conn.active_cnt() >= limit {
      return None;
    }
    Some((self.enter()?, conn.enter_owned().ok()?))
  }

  pub(crate) async fn call(&self, ctx: Ctx<S>, alt_svc: Option<&'static str>) -> Response {
    let resp = self.route.call(ctx).await;
    match alt_svc {
      Some(value) => resp.with_alt_svc_value(value),
      None => resp,
    }
  }
}

/// State shared by every connection task on one core.
struct ConnEnv<S, C> {
  /// Router owned by the whole server.
  router: Rc<App<S, C>>,
  /// Server tuning.
  cfg: SrvCfg,
  /// Shutdown latch, or `None` for a server that runs until cancelled.
  flag: Option<ShutdownFlag>,
  /// Broadcast that wakes idle connections on shutdown.
  notify: Rc<Notify>,
  /// Value advertised in `Alt-Svc`, when the server owns an HTTP/3 listener.
  alt_svc: Option<&'static str>,
}

/// HTTP/1.1 server bound to one listener.
///
/// `D` is the platform driver. Callers name the host driver explicitly, or use
/// the `hio` facade's `Server` wrapper, which fixes it and also supplies the
/// runtime-aware `bind` and `with_ctrl_c` convenience methods, so this crate
/// stays below the facade in the dependency layering.
pub struct Server<D: TcpDriver> {
  /// Bound listener.
  pub(crate) listener: TcpListener<D>,
  /// Server tuning.
  pub(crate) cfg: SrvCfg,
  /// Shutdown latch.
  pub(crate) shutdown: Option<ShutdownFlag>,
  /// Server-side TLS acceptor.
  #[cfg(feature = "tls")]
  pub(crate) tls: Option<TlsAcceptor>,
  /// Value advertised in `Alt-Svc`.
  pub(crate) alt_svc: Option<&'static str>,
}

impl<D: TcpDriver> Server<D> {
  /// Wraps an already bound listener with the default configuration.
  #[inline]
  pub fn with_listener(listener: TcpListener<D>) -> Self {
    Self {
      listener,
      cfg: SrvCfg::new(),
      shutdown: None,
      #[cfg(feature = "tls")]
      tls: None,
      alt_svc: None,
    }
  }

  /// Binds a listener on an explicit driver core.
  ///
  /// # Errors
  ///
  /// Returns the address parse, driver open, bind or listen failure.
  #[inline]
  pub fn on(core: NetCore<D>, addr: impl ToSockAddr) -> IoResult<Self> {
    Ok(Self::with_listener(TcpListener::bind(core, addr)?))
  }

  /// Replaces the server tuning.
  #[inline]
  pub fn cfg(mut self, cfg: SrvCfg) -> Self {
    self.cfg = cfg;
    self
  }

  /// Sets the shutdown latch observed by the accept loop and every connection.
  #[inline]
  pub fn with_shutdown_flag(mut self, flag: ShutdownFlag) -> Self {
    self.shutdown = Some(flag);
    self
  }

  /// Advertises HTTP/3 on `port` in every HTTP/1.1, HTTP/2 and HTTP/3 response.
  #[inline]
  pub fn with_alt_svc(mut self, port: u16) -> Self {
    if port != 0 {
      // The value never changes for one server's lifetime, so leaking it once
      // lets every response borrow the same text without allocating.
      self.alt_svc = Some(Box::leak(alt_svc_value(port).into_owned().into_boxed_str()));
    }
    self
  }

  /// Enables server-side TLS.
  #[cfg(feature = "tls")]
  #[inline]
  pub fn with_tls(mut self, acceptor: TlsAcceptor) -> Self {
    self.tls = Some(acceptor);
    self
  }

  /// Local address of the bound listener.
  ///
  /// # Errors
  ///
  /// Forwards the driver lookup failure.
  #[inline]
  pub fn local_addr(&self) -> IoResult<SocketAddr> {
    self.listener.local_addr()
  }

  /// Accepts connections and dispatches each to `router`.
  ///
  /// On shutdown the listener stops accepting at once, idle keep-alive
  /// connections wake and close, and in-flight requests get
  /// [`SrvCfg::drain_timeout`] to finish before the loop returns.
  ///
  /// The drain gate covers connections this loop already spawned. On a driver
  /// with multishot accept, the kernel may also have deposited connections in
  /// the listener's private queue; those belong to the same stop boundary and
  /// are closed with the listener when it drops, so a fallback restart hands
  /// the listener over before it trips the latch and never relies on the drain
  /// window to reach them.
  ///
  /// # Errors
  ///
  /// Returns the accept failure; a connection failure closes only its own
  /// connection.
  pub async fn serve<S, C>(self, router: Router<S, C>) -> IoResult<()>
  where
    D: SignalDriver,
    D::Sock: AsKtlsFd,
    S: 'static,
    C: Service<S> + 'static,
  {
    let notify = Rc::new(Notify::new());
    let arm_signals = self.shutdown.is_some();
    let app = App::new(router, self.cfg.max_request);
    self.serve_shared(app, notify, arm_signals).await
  }

  /// Serves a router already shared with another listener.
  ///
  /// The dual-stack HTTP/3 entry point uses this so the TCP loop and the QUIC
  /// loop dispatch into exactly one router value and one shutdown notifier: a
  /// signal that stops the TCP loop wakes the HTTP/3 accept loop at once.
  pub(crate) async fn serve_shared<S, C>(
    self,
    router: Rc<App<S, C>>,
    notify: Rc<Notify>,
    arm_signals: bool,
  ) -> IoResult<()>
  where
    D: SignalDriver,
    D::Sock: AsKtlsFd,
    S: 'static,
    C: Service<S> + 'static,
  {
    let listener = self.listener;
    let cfg = self.cfg;
    let gate = Rc::new(Gate::new());
    let flag = self.shutdown;
    let alt_svc = self.alt_svc;
    #[cfg(feature = "tls")]
    let tls = self.tls;
    let driver = listener.net_core().driver_rc().clone();
    let watch = arm_signals.then(|| {
      let flag = flag.clone().expect("arm_signals requires a shutdown flag");
      let notify = Rc::clone(&notify);
      hio_signal::watch_shutdown_with(driver, move |kind| {
        flag.set_kind(kind);
        notify.notify_waiter_li();
      })
    });

    // One latch future lives for the whole accept loop: recreating it per
    // accept would restart the 50 ms poll timer and cancel a pending signal
    // wake every time a connection arrives.
    let mut shutdown = pin!(wait_shutdown(flag.clone(), Rc::clone(&notify)));
    // `ShutdownFlag` exposes no wake handle, so exactly one server-wide task
    // polls it and broadcasts the stop to every idle connection. Per-connection
    // waiters only subscribe to that broadcast.
    let poller = arm_signals.then(|| {
      let flag = flag.clone().expect("arm_signals requires a shutdown flag");
      let notify = Rc::clone(&notify);
      spawn_local(async move {
        loop {
          match select(notify.notified(), sleep(FLAG_POLL)).await {
            Either::Left(()) => break,
            Either::Right(()) => {
              if flag.hit() {
                notify.notify_waiter_li();
                break;
              }
            }
          }
        }
      })
    });
    let accept = loop {
      if flag.as_ref().is_some_and(|flag| flag.hit()) {
        break Ok(());
      }
      match select(listener.accept(), shutdown.as_mut()).await {
        Either::Left(Ok((stream, peer))) => {
          // A connection returned by `accept` belongs to this instance even
          // when the stop boundary lands right here. Its first request is
          // always served, so a listener handover cannot reset a peer the
          // kernel already dequeued. Connections still held by a multishot
          // accept queue are not covered here; they close with the listener
          // once the loop exits, which is why the handover completes before
          // the old instance trips the latch.
          let stopping = flag.as_ref().is_some_and(|flag| flag.hit());
          let Ok(guard) = gate.enter_owned() else {
            drop(stream);
            break Ok(());
          };
          let env = ConnEnv {
            router: Rc::clone(&router),
            cfg,
            flag: flag.clone(),
            notify: Rc::clone(&notify),
            alt_svc,
          };
          #[cfg(feature = "tls")]
          let tls = tls.clone();
          spawn_local(async move {
            let _guard = guard;
            #[cfg(feature = "tls")]
            let _ = serve_one(stream, peer, env, tls).await;
            #[cfg(not(feature = "tls"))]
            let _ = serve_one(stream, peer, env).await;
          })
          .detach();
          if stopping {
            break Ok(());
          }
        }
        Either::Left(Err(err)) => {
          // A connection lost during accept and descriptor or buffer pressure
          // leave the listener valid. Wait out the backoff beside the stop
          // signal so a shutdown is never delayed by it.
          match select(hio_net::retry_accept(err), shutdown.as_mut()).await {
            Either::Left(Ok(())) => continue,
            Either::Left(Err(err)) => break Err(err),
            Either::Right(()) => break Ok(()),
          }
        }
        Either::Right(()) => break Ok(()),
      }
    };

    // Wake every idle keep-alive connection before waiting for in-flight work.
    notify.notify_waiter_li();
    if let Some(Ok(watch)) = watch {
      watch.abort();
    }
    if let Some(poller) = poller {
      poller.abort();
    }
    let _ = timeout(cfg.drain_timeout, gate.close()).await;
    accept
  }
}

/// Resolves when the latch is hit or the server broadcasts a stop.
///
/// The single server-wide poller in [`Server::serve_shared`] owns the 50 ms
/// latch check and turns a manual [`ShutdownFlag::set`] into one broadcast, so
/// every waiter here just subscribes to that broadcast after re-checking the
/// latch itself.
pub(crate) async fn wait_shutdown(flag: Option<ShutdownFlag>, notify: Rc<Notify>) {
  if flag.as_ref().is_some_and(ShutdownFlag::hit) {
    return;
  }
  notify.notified().await;
}

/// Runs one accepted connection, optionally through a TLS handshake.
#[cfg(feature = "tls")]
async fn serve_one<D, S, C>(
  stream: TcpStream<D>,
  peer: SocketAddr,
  env: ConnEnv<S, C>,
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
async fn serve_one<D, S, C>(
  stream: TcpStream<D>,
  peer: SocketAddr,
  env: ConnEnv<S, C>,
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
async fn serve_one<D, S, C>(
  stream: TcpStream<D>,
  peer: SocketAddr,
  env: ConnEnv<S, C>,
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
  env: ConnEnv<S, C>,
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
    Probe::H1(prefix) => handle_conn(PrefixedIo::new(stream, prefix), peer, env).await,
    Probe::Eof => Ok(()),
  }
}

/// Serves a plain connection without HTTP/2.
#[cfg(not(feature = "h2"))]
async fn serve_plain<D, S, C>(
  stream: TcpStream<D>,
  peer: SocketAddr,
  env: ConnEnv<S, C>,
) -> Result<()>
where
  D: TcpDriver,
  C: Service<S>,
{
  handle_conn(stream, peer, env).await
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
    #[cfg(feature = "compress")]
    compress: cfg.compress,
  }
}

/// Serves every request of one connection.
async fn handle_conn<I, S, C>(io: I, peer: SocketAddr, env: ConnEnv<S, C>) -> Result<()>
where
  I: AsyncReadRent + AsyncWriteRentVec,
  C: Service<S>,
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
    if !apply_expect(conn.io_mut(), &head, version, env.cfg.max_body_len).await? {
      return Ok(());
    }
    let is_head = head.method().is_head();
    let req_keep = head.keep_alive();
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
    let body = match decompress_request_body(&head, body, env.cfg.compress, env.cfg.max_body_len) {
      Ok(body) => body,
      Err(err) => {
        warn!(target: CONN_TARGET, "h1 body decode peer={peer}: {err:?}");
        respond_error(conn.io_mut(), err.status(), version).await;
        return Ok(());
      }
    };
    #[cfg(feature = "compress")]
    let compress = RespCompress::for_head(&head, env.cfg.compress);
    #[cfg(not(feature = "compress"))]
    let compress = RespCompress::default();
    let ctx = Ctx::new(
      PeerAddr::new(peer),
      head,
      body,
      Rc::clone(&env.router.state),
    );
    let resp = env.router.call(ctx, env.alt_svc).await;
    let meta = RespMeta {
      version,
      is_head,
      req_keep_alive: req_keep,
      keep_alive: env.cfg.keep_alive,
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
async fn next_head<I, S, C>(
  conn: &mut H1Conn<I>,
  env: &ConnEnv<S, C>,
  honor_shutdown: bool,
  peer: SocketAddr,
) -> Result<Option<RequestHead>>
where
  I: AsyncReadRent + AsyncWriteRentVec,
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

/// Applies every `Expect` field and sends `100 Continue` when the client waits
/// for it.
///
/// Returns `false` after an error response was written.
async fn apply_expect<I: AsyncWriteRent>(
  io: &mut I,
  head: &RequestHead,
  version: Version,
  max_body_len: usize,
) -> Result<bool> {
  let mut expect_continue = false;
  for val in head.header_all("expect") {
    for token in val.split(',') {
      let token = token.trim();
      if token.eq_ignore_ascii_case("100-continue") {
        expect_continue = true;
      } else {
        respond_error(io, StatusCode::EXPECTATION_FAILED, version).await;
        return Ok(false);
      }
    }
  }
  if !expect_continue || version != Version::Http11 {
    return Ok(true);
  }
  if let BodyMode::Length(len) = head.body_mode()
    && len > max_body_len as u64
  {
    respond_error(io, StatusCode::PAYLOAD_TOO_LARGE, version).await;
    return Ok(false);
  }
  if head.body_mode() != BodyMode::Empty {
    let (res, _) = io
      .write_all(LocalBuf::from_static(b"HTTP/1.1 100 Continue\r\n\r\n"))
      .await;
    if res.is_err() {
      return Ok(false);
    }
    io.flush().await.map_err(SrvError::Io)?;
  }
  Ok(true)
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
