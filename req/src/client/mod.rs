//! Thread-local HTTP client over HTTP/1.1 and HTTP/2.
//!
//! One [`Client`] owns an `Rc`-shared core: the per-core connection pool, the
//! multiplexed HTTP/2 map, the DNS resolver and the TLS configuration. Every
//! request reuses an idle HTTP/1.1 connection when one is fresh and otherwise
//! opens a transport, dispatches on ALPN, and parks the connection again once the
//! response is drained.
//!
//! The convenience [`get`], [`post`], [`put`], [`delete`] and [`request`]
//! functions use a [`LazyCell`](std::cell::LazyCell) thread-local default client
//! installed with [`install_default_client`]. That path boxes one local future
//! per call because the concrete driver type is erased; the typed [`Client`] and
//! the whole [`crate::mid`] pipeline stay monomorphic and allocation free.
//!
//! The module splits along the protocol it speaks: [`request`] owns the request
//! model and builder, [`response`] the body streaming, [`conn`] the transport
//! and connection leases, [`redirect`] the replay rules, [`default`] the
//! thread-local sender, [`builder`] the client policy, [`h2_pool`] the
//! multiplexed connection map, and this file the shared client core and its
//! exchange paths.

use std::{
  borrow::Cow,
  cell::{Cell, RefCell},
  fmt::{Debug, Formatter, Result as FmtResult},
  future::Future,
  net::SocketAddr,
  rc::Rc,
  result::Result as StdResult,
  time::Duration,
};

use hio_buf::BufPool;
use hio_dns::{
  CONNECT_DELAY, DnsError, Resolver, interleave_addr_li, race_connect, race_resolve_auto,
};
use hio_exec::{ReclaimSlot, SystemClock, timeout as exec_timeout};
use hio_fs::{send_file, send_file_fallback};
#[cfg(feature = "tls")]
use hio_h2::frame::CODE_PROTOCOL;
use hio_net::NetCore;
use hio_tcp::TcpStream;
#[cfg(feature = "tls")]
use hio_tls::TlsConnector;
use hio_trait::{AsyncWriteRent, Clock};

#[cfg(feature = "compress")]
use self::request::auto_decode;
pub use self::{
  builder::ClientBuilder,
  conn::{ReqDriver, ReqTcp},
  default::{
    DefaultRequestBuilder, DefaultResponse, clear_default_client, delete, get, head,
    install_default_client, options, patch, post, put, request,
  },
  request::{AlpnPolicy, Body, HeaderPair, MethodSpec, Request, RequestBuilder, custom_method},
  response::Response,
};
use self::{
  builder::ClientCfg,
  conn::{H1Lease, H2Rx, H2Sock, H2Tx, Opened, Trans, dial, ip_literal},
  redirect::{redirect_apply, redirect_status, stale_conn_err},
  request::{
    Builder, Method, StatusCode, auto_accept_encoding, h1_close_requested, h1_head_spec,
    h2_head_field_li, send_file_h2,
  },
  response::{HeadView, RespBody, h2_read_timed},
};
use crate::{
  auth::{Scheme, SmolAuth},
  error::{ReqError, Result},
  h1::H1Conn,
  h2::{H2Conn, pre_dispatch_unusable},
  pool::ConnPool,
};

/// Declares the HTTP method convenience constructors once for both the typed
/// client and the thread-local default client.
///
/// The macro is textual scoped, so `mod default` must stay declared after it.
macro_rules! method_fn {
  ($(
    $(#[$doc:meta])*
    client $name:ident = $variant:ident;
  )*) => {$(
    $(#[$doc])*
    pub fn $name<'a>(&'a self, url: impl Into<Cow<'a, str>>) -> RequestBuilder<'a, D, C> {
      self.request(Method::$variant, url)
    }
  )*};
  ($(
    $(#[$doc:meta])*
    default $name:ident = $variant:ident;
  )*) => {$(
    $(#[$doc])*
    pub fn $name(url: impl Into<Box<str>>) -> DefaultRequestBuilder {
      request(Method::$variant, url)
    }
  )*};
}

mod builder;
mod conn;
#[cfg(feature = "compress")]
mod decode;
mod default;
mod h2_pool;
mod redirect;
mod request;
mod response;

#[cfg(feature = "tls")]
use conn::server_name;

/// `h2` ALPN token promised by [`AlpnPolicy::H2PriorKnowledge`] over TLS.
#[cfg(feature = "tls")]
const TXT_H2_ALPN_MISSING: &str = "TLS peer did not negotiate h2";

/// Default decoded-response cap: 64 MiB.
pub const DEFAULT_MAX_DECOMPRESS_LEN: usize = 64 * 1024 * 1024;

/// State shared by every [`Client`] handle.
struct ClientCore<D: ReqDriver, C: Clock + 'static = SystemClock> {
  /// Network core that owns the driver handle and the buffer pools.
  core: NetCore<D>,
  /// Resolver, always present and already configured with an IP-literal fast path.
  resolver: Resolver<D>,
  /// Idle HTTP/1.1 connections (boxed once at open so pooled leases stay small).
  h1_pool: ConnPool<Box<H1Conn<Trans<D>>>>,
  /// Live HTTP/2 connections in a dense site table with an intrusive LRU.
  h2_site: RefCell<h2_pool::H2Site<D>>,
  /// Request policy.
  cfg: ClientCfg,
  /// Clock that stamps idle connections.
  clock: Rc<C>,
  #[cfg(feature = "tls")]
  /// Connector that runs the unbuffered handshake.
  tls: TlsConnector,
  /// Registration owning the 1 Hz hook that retires idle multiplexed
  /// connections.
  sweep: ReclaimSlot,
  /// Whether this core already registered its idle/pool reclaim hooks on the runtime.
  hook_ready: Cell<bool>,
}

/// Awaits `fut` with an optional timeout, mapping expiry to [`ReqError::Timeout`].
async fn timeout_opt<T, E, F>(dur: Option<Duration>, fut: F) -> Result<T>
where
  F: Future<Output = StdResult<T, E>>,
  ReqError: From<E>,
{
  match dur {
    None => Ok(fut.await?),
    Some(dur) => exec_timeout(dur, fut)
      .await
      .map_err(|_| ReqError::Timeout)?
      .map_err(ReqError::from),
  }
}

/// A thread-local HTTP client.
///
/// Cloning a client is one reference-count bump; every clone shares the same
/// pool, resolver and TLS configuration.
pub struct Client<D: ReqDriver, C: Clock + 'static = SystemClock> {
  /// Shared state.
  core: Rc<ClientCore<D, C>>,
}

impl<D: ReqDriver, C: Clock + 'static> Clone for Client<D, C> {
  #[inline]
  fn clone(&self) -> Self {
    Self {
      core: Rc::clone(&self.core),
    }
  }
}

impl<D: ReqDriver, C: Clock + 'static> Debug for Client<D, C> {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.debug_struct("Client")
      .field("idle_conn_cnt", &self.idle_conn_cnt())
      .field("h2_conn_cnt", &self.h2_conn_cnt())
      .field("cfg", &self.core.cfg)
      .finish()
  }
}

impl<D: ReqDriver> Client<D, SystemClock> {
  /// Starts a builder over `driver`.
  #[inline]
  pub fn builder(driver: Rc<D>) -> ClientBuilder<D, SystemClock> {
    ClientBuilder::new(driver)
  }

  /// Builds a client with the default policy.
  ///
  /// # Errors
  ///
  /// Returns a TLS configuration failure.
  #[inline]
  pub fn new(driver: Rc<D>) -> Result<Self> {
    Self::builder(driver).build()
  }
}

impl<D: ReqDriver, C: Clock + 'static> Client<D, C> {
  method_fn! {
    /// Starts a `GET` request.
    client get = Get;
    /// Starts a `POST` request.
    client post = Post;
    /// Starts a `PUT` request.
    client put = Put;
    /// Starts a `DELETE` request.
    client delete = Delete;
    /// Starts a `HEAD` request.
    client head = Head;
    /// Starts a `PATCH` request.
    client patch = Patch;
    /// Starts an `OPTIONS` request.
    client options = Options;
  }

  /// Starts a request with an explicit method.
  pub fn request<'a>(
    &'a self,
    method: Method,
    url: impl Into<Cow<'a, str>>,
  ) -> RequestBuilder<'a, D, C> {
    Builder::start(self, method, url)
  }

  /// Sends one request, following redirects and applying the default pipeline.
  ///
  /// A redirect chain longer than `max_redirect` reports
  /// [`ReqError::TooManyRedirect`]; a policy of zero returns the `3xx` response
  /// itself, so a caller can inspect the hop manually.
  ///
  /// # Errors
  ///
  /// Returns URL, DNS, transport, protocol, TLS and timeout failures, and
  /// [`ReqError::TooManyRedirect`] once the hop limit is exceeded.
  pub async fn execute(&self, req: Request<'_, D>) -> Result<Response<D, C>> {
    let mut req = req;
    let max = self.core.cfg.max_redirect;
    // One absolute deadline bounds every hop, including the drain of each
    // discarded `3xx` body, so `max_redirect` hops cannot multiply the total
    // wait and a streaming error body cannot run past the deadline.
    let deadline = req.timeout.total.or(self.core.cfg.timeout).map(|dur| {
      self
        .core
        .clock
        .now_ns()
        .saturating_add(crate::ns_saturating(dur))
    });
    let mut left = max;
    loop {
      let mut resp = self.send_timed(&req, deadline).await?;
      let Some((status, location)) = redirect_status(&resp) else {
        return Ok(resp);
      };
      if left == 0 {
        if max == 0 {
          return Ok(resp);
        }
        return Err(ReqError::TooManyRedirect);
      }
      // Rewrite the current request in place so the hop neither clones the
      // request nor its field storage. An unreplayable hop leaves the response
      // body intact for the caller.
      if !redirect_apply(&mut req, status, location) {
        return Ok(resp);
      }
      timeout_opt(self.remain(deadline)?, resp.drain()).await?;
      left -= 1;
    }
  }

  /// Time left before `deadline`, or [`ReqError::Timeout`] once it passed.
  fn remain(&self, deadline: Option<u64>) -> Result<Option<Duration>> {
    let Some(deadline) = deadline else {
      return Ok(None);
    };
    let now = self.core.clock.now_ns();
    if now >= deadline {
      return Err(ReqError::Timeout);
    }
    Ok(Some(Duration::from_nanos(deadline - now)))
  }

  /// Sends one request under its deadline.
  async fn send_timed(
    &self,
    req: &Request<'_, D>,
    deadline: Option<u64>,
  ) -> Result<Response<D, C>> {
    timeout_opt(self.remain(deadline)?, self.send_once(req)).await
  }

  /// Sends one request without redirect handling.
  async fn send_once(&self, req: &Request<'_, D>) -> Result<Response<D, C>> {
    if !self.core.hook_ready.get() {
      self.core.h1_pool.register_current();
      // The shared arena pool may have been created before the loop started, so its
      // 1 Hz reclaim hook is installed on the first request inside a context.
      self.core.core.pool().register_reclaim();
      self.core.register_sweep();
      self.core.hook_ready.set(true);
    }
    let read_timeout = req.timeout.read.or(self.core.cfg.read_timeout);
    let now = self.core.clock.now_ns();
    if let Some(lease) = self.core.h1_pool.try_acquire(&req.auth, now) {
      let lease = H1Lease::pooled(lease, Rc::clone(&self.core.clock));
      // A pooled connection may have been closed by the peer while it sat idle.
      // An idempotent request whose stale lease failed before any response byte is
      // replayed once on a freshly opened connection, instead of surfacing the
      // close of a connection the caller never chose.
      match self.exchange_h1(req, lease, read_timeout).await {
        Ok(resp) => return Ok(resp),
        Err(err) if req.method.is_idempotent() && stale_conn_err(&err) => {}
        Err(err) => return Err(err),
      }
    }
    if self.h2_allowed(&req.auth)
      && let Some(conn) = self.h2_lookup(&req.auth)
    {
      // The same rule as the pooled HTTP/1.1 lease above: an idempotent request
      // whose pooled connection ended before any response byte replays once on
      // a freshly opened connection, and the failed connection is already
      // unusable so the lookup below skips it.
      match self.exchange_h2(req, conn, read_timeout).await {
        Ok(resp) => return Ok(resp),
        Err(err)
          if req.method.is_idempotent()
            && (stale_conn_err(&err) || pre_dispatch_unusable(&err)) => {}
        Err(err) => return Err(err),
      }
    }
    match self.establish(&req.auth, read_timeout).await? {
      Opened::H1(conn) => {
        let lease = H1Lease::fresh(
          conn,
          self.core.h1_pool.clone(),
          req.auth.clone(),
          Rc::clone(&self.core.clock),
        );
        self.exchange_h1(req, lease, read_timeout).await
      }
      Opened::H2(conn) => self.exchange_h2(req, conn, read_timeout).await,
    }
  }

  /// Opens a transport and dispatches on the negotiated protocol.
  async fn establish(&self, auth: &SmolAuth, read_timeout: Option<Duration>) -> Result<Opened<D>> {
    match auth.scheme() {
      Scheme::Http => {
        if self.core.cfg.alpn == AlpnPolicy::H2PriorKnowledge {
          let conn = self.open_h2_plain(auth).await?;
          Ok(Opened::H2(conn))
        } else {
          let tcp = self.connect_tcp(auth).await?;
          Ok(Opened::H1(Box::new(H1Conn::new(Trans::Plain(tcp)))))
        }
      }
      Scheme::Https => self.establish_tls(auth, read_timeout).await,
    }
  }

  /// Opens a TLS connection and dispatches on ALPN.
  #[cfg(feature = "tls")]
  async fn establish_tls(
    &self,
    auth: &SmolAuth,
    read_timeout: Option<Duration>,
  ) -> Result<Opened<D>> {
    let tcp = self.connect_tcp(auth).await?;
    let name = server_name(auth.host());
    let tls = timeout_opt(read_timeout, self.core.tls.connect(name, D::tls_wrap(tcp))).await?;
    if tls.alpn_protocol() == Some(b"h2".as_slice()) {
      let (rx, tx) = D::tls_split_halves(tls);
      let conn = Rc::new(H2Conn::new((H2Rx::Tls(rx), H2Tx::Tls(tx)))?);
      self.h2_store(auth, Rc::clone(&conn));
      Ok(Opened::H2(conn))
    } else if self.core.cfg.alpn == AlpnPolicy::H2PriorKnowledge {
      // The policy promises HTTP/2 over TLS, so a peer that never negotiated
      // `h2` must fail instead of silently receiving an HTTP/1.1 request.
      Err(ReqError::H2 {
        code: CODE_PROTOCOL,
        detail: TXT_H2_ALPN_MISSING,
      })
    } else {
      Ok(Opened::H1(Box::new(H1Conn::new(Trans::Tls(tls)))))
    }
  }

  /// Reports that HTTPS is unavailable in this build.
  #[cfg(not(feature = "tls"))]
  async fn establish_tls(
    &self,
    _auth: &SmolAuth,
    _read_timeout: Option<Duration>,
  ) -> Result<Opened<D>> {
    Err(ReqError::TlsDisabled)
  }

  /// Opens a plaintext HTTP/2 connection with prior knowledge.
  async fn open_h2_plain(&self, auth: &SmolAuth) -> Result<Rc<H2Conn<H2Sock<D>>>> {
    let tcp = self.connect_tcp(auth).await?;
    let (rx, tx) = tcp.into_split();
    let conn = Rc::new(H2Conn::new((H2Rx::Plain(rx), H2Tx::Plain(tx)))?);
    self.h2_store(auth, Rc::clone(&conn));
    Ok(conn)
  }

  /// Opens one TCP transport to `auth`.
  ///
  /// An IP literal dials directly. A name follows RFC 8305: `AAAA` and `A` run
  /// in parallel, the answers are interleaved, and every address is raced with
  /// one stagger timer, so a broken family or a dead address costs a fraction of
  /// a round trip instead of a full timeout.
  async fn connect_tcp(&self, auth: &SmolAuth) -> Result<TcpStream<D>> {
    let port = auth.port();
    if let Some(ip) = ip_literal(auth.host()) {
      return Ok(dial(self.core.core.clone(), SocketAddr::new(ip, port)).await?);
    }
    let (v6_li, v4_li) = race_resolve_auto(&self.core.resolver, auth.host()).await?;
    let addr_li = interleave_addr_li(&v6_li, &v4_li, port);
    let core = self.core.core.clone();
    match race_connect(addr_li, CONNECT_DELAY, move |addr| {
      let core = core.clone();
      async move { dial(core, addr).await }
    })
    .await
    {
      Ok(tcp) => Ok(tcp),
      Err(DnsError::Io(err)) => Err(ReqError::Io(err.into())),
      Err(err) => Err(ReqError::Dns(err)),
    }
  }

  /// Sends one request over HTTP/1.1.
  async fn exchange_h1(
    &self,
    req: &Request<'_, D>,
    mut lease: H1Lease<D, C>,
    read_timeout: Option<Duration>,
  ) -> Result<Response<D, C>> {
    let is_head = req.method == Method::Head;
    let auto = self
      .core
      .cfg
      .auto_decompress
      .then(|| auto_accept_encoding(req))
      .flatten();
    let spec = h1_head_spec(req, auto);
    {
      let conn = lease
        .conn_mut()
        .expect("a lease released by its body is never reused");
      match &req.body {
        Body::Empty => {
          conn.send_head_with(spec).await?;
        }
        Body::Buf(buf) => {
          conn.send_request_with(spec, buf.slice(..)).await?;
        }
        Body::File { file, offset, len } => {
          conn.send_head_with(spec).await?;
          let sent = if conn.io().can_send_file() {
            send_file(file, &*conn.io(), *offset, *len).await?
          } else {
            let pool = self.core.core.shared_pool();
            send_file_fallback(file, conn.io(), *offset, *len, &pool).await?
          };
          conn.io().flush().await?;
          if sent != *len {
            return Err(ReqError::UnexpectedEof);
          }
        }
      }
    }
    let conn = lease
      .conn_mut()
      .expect("a lease released by its body is never reused");
    conn.set_read_timeout(read_timeout);
    let head = conn.read_final_head(is_head).await?;
    // A protocol switch leaves HTTP/1.1 framing, and a request that asked for
    // `Connection: close` leaves the peer no reason to keep the socket, so
    // neither may go back to the idle pool even when the head claims
    // persistence.
    let keep_alive = head.keep_alive() && head.status() != 101 && !h1_close_requested(req);
    let status = StatusCode::from_u16(head.status());
    let head_view = HeadView::H1(head);
    #[cfg(feature = "compress")]
    let decode = {
      let decode = self.core.cfg.auto_decompress && auto_decode(req) && !status.is_bodyless();
      if decode {
        let limit =
          hio_compress::DecodeLimit::new().with_max_output_byte(self.core.cfg.max_decompress_len);
        match decode::DecodeState::new(&head_view, limit) {
          Ok(state) => state,
          Err(err) => {
            lease.release(false);
            return Err(err);
          }
        }
      } else {
        decode::DecodeState::identity()
      }
    };
    Ok(Response {
      status,
      head: head_view,
      body: RespBody::H1 {
        lease,
        keep_alive,
        done: false,
      },
      read_timeout,
      #[cfg(feature = "compress")]
      decode,
    })
  }

  /// Sends one request over one HTTP/2 stream.
  async fn exchange_h2(
    &self,
    req: &Request<'_, D>,
    conn: Rc<H2Conn<H2Sock<D>>>,
    read_timeout: Option<Duration>,
  ) -> Result<Response<D, C>> {
    let authority = req.auth.authority();
    let auto = self
      .core
      .cfg
      .auto_decompress
      .then(|| auto_accept_encoding(req))
      .flatten();
    let header_li = h2_head_field_li(req, authority.as_ref(), auto)?;
    let has_body = !req.body.is_empty();
    let mut stream = conn.start_request(&header_li, !has_body).await?;
    match &req.body {
      Body::Empty => {}
      Body::Buf(buf) => stream.send_data(buf.slice(..), true).await?,
      Body::File { file, offset, len } => {
        send_file_h2(file, &mut stream, *offset, *len).await?;
      }
    }
    let head = h2_read_timed(&conn, read_timeout, stream.recv_head()).await?;
    let status = StatusCode::from_u16(head.status());
    let head_view = HeadView::H2(head);
    #[cfg(feature = "compress")]
    let decode = {
      let decode = self.core.cfg.auto_decompress && auto_decode(req) && !status.is_bodyless();
      if decode {
        let limit =
          hio_compress::DecodeLimit::new().with_max_output_byte(self.core.cfg.max_decompress_len);
        match decode::DecodeState::new(&head_view, limit) {
          Ok(state) => state,
          Err(err) => return Err(err),
        }
      } else {
        decode::DecodeState::identity()
      }
    };
    Ok(Response {
      status,
      head: head_view,
      body: RespBody::H2 {
        conn,
        stream,
        done: false,
      },
      read_timeout,
      #[cfg(feature = "compress")]
      decode,
    })
  }

  /// Number of idle HTTP/1.1 connections.
  #[inline]
  pub fn idle_conn_cnt(&self) -> usize {
    self.core.h1_pool.idle_cnt()
  }

  /// Number of sites with at least one idle connection.
  #[inline]
  pub fn idle_site_cnt(&self) -> usize {
    self.core.h1_pool.site_cnt()
  }

  /// Number of pooled blocks still owned by the client.
  pub fn buf_live_block_cnt(&self) -> usize {
    self.core.core.shared_pool().total_live_block_cnt()
  }

  /// Number of idle connections whose record protection is in the kernel.
  pub fn ktls_conn_cnt(&self) -> usize {
    let mut cnt = 0;
    self
      .core
      .h1_pool
      .for_each_idle(|conn| cnt += usize::from(conn.io_ref().is_ktls()));
    cnt
  }

  /// Userspace TLS bytes retained by every idle connection.
  pub fn user_tls_size(&self) -> usize {
    let mut byte_cnt = 0;
    self
      .core
      .h1_pool
      .for_each_idle(|conn| byte_cnt += conn.io_ref().user_tls_size());
    byte_cnt
  }

  /// Buffer pool shared by file copies and the TLS layer.
  #[inline]
  pub fn buf_pool(&self) -> Rc<BufPool> {
    self.core.core.shared_pool()
  }

  /// Driver that owns the sockets and files of this client.
  #[inline]
  pub fn driver(&self) -> &Rc<D> {
    self.core.core.driver_rc()
  }
}
