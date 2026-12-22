//! Transport and connection lease types of the HTTP client.

use std::{
  net::{IpAddr, SocketAddr},
  rc::Rc,
};

use hio_exec::SystemClock;
use hio_net::NetCore;
use hio_tcp::{OwnedReadHalf, OwnedWriteHalf, TcpStream};
#[cfg(feature = "tls")]
use hio_tls::{TlsIo, TlsReadHalf, TlsReadIo, TlsStream, TlsWriteHalf};
use hio_trait::{
  AsDriverSock, AsyncReadRent, AsyncReadRentVec, AsyncWriteRent, AsyncWriteRentVec, BufResult,
  Clock, IoBuf, IoBufMut, IoResult, IoVecBuf, IoVecBufMut, SendFileDriver, TcpDriver, UdpDriver,
};

use crate::{
  auth::SmolAuth,
  h1::H1Conn,
  h2::H2Conn,
  pool::{ConnPool, PooledConn},
};

/// Capabilities one request client needs from its driver.
///
/// [`SendFileDriver`] combines the TCP and file contracts used by a zero-copy
/// upload, [`UdpDriver`] backs the resolver, and [`ReqTcp`] supplies the
/// transport the TLS layer wraps. A driver that lacks one of them cannot serve
/// a [`Client`](super::Client), but the crate still exposes the protocol layers
/// on their own.
pub trait ReqDriver: SendFileDriver + UdpDriver + ReqTcp + 'static {}

impl<T: SendFileDriver + UdpDriver + ReqTcp + 'static> ReqDriver for T {}

/// TCP transport a request client hands to the TLS layer.
///
/// The transport is an associated type rather than a plain [`TcpStream`] so a
/// backend opts into TLS only when its stream satisfies [`TlsIo`]. On Linux that
/// bound also covers kernel record offload, so with `ktls` enabled every driver,
/// plaintext-only included, must expose an offload-capable socket. A backend
/// that cannot is rejected here instead of when a connection opens.
///
/// The blanket implementation covers every TCP driver, so a backend never
/// implements this trait itself.
#[cfg(feature = "tls")]
pub trait ReqTcp: TcpDriver {
  /// Transport [`TlsConnector`](hio_tls::TlsConnector) wraps.
  type Io: TlsIo + AsDriverSock<Self> + 'static;

  /// Wraps the connected TCP transport for the TLS handshake.
  fn tls_wrap(tcp: TcpStream<Self>) -> Self::Io;

  /// Splits a value produced by [`ReqTcp::tls_wrap`] into owned halves.
  fn tls_split(io: Self::Io) -> (OwnedReadHalf<Self>, OwnedWriteHalf<Self>);

  /// Splits a negotiated [`TlsStream`] into owned HTTP/2 halves.
  #[expect(
    clippy::type_complexity,
    reason = "the two TLS halves form the direct split pair for HTTP/2"
  )]
  fn tls_split_halves(
    tls: TlsStream<Self::Io>,
  ) -> (
    TlsReadHalf<OwnedReadHalf<Self>, OwnedWriteHalf<Self>>,
    TlsWriteHalf<OwnedReadHalf<Self>, OwnedWriteHalf<Self>>,
  );
}

#[cfg(feature = "tls")]
impl<T: TcpDriver> ReqTcp for T
where
  TcpStream<T>: TlsIo,
  OwnedReadHalf<T>: TlsReadIo,
{
  type Io = TcpStream<T>;

  #[inline]
  fn tls_wrap(tcp: TcpStream<Self>) -> Self::Io {
    tcp
  }

  #[inline]
  fn tls_split(io: Self::Io) -> (OwnedReadHalf<Self>, OwnedWriteHalf<Self>) {
    io.into_split()
  }

  #[inline]
  fn tls_split_halves(
    tls: TlsStream<Self::Io>,
  ) -> (
    TlsReadHalf<OwnedReadHalf<Self>, OwnedWriteHalf<Self>>,
    TlsWriteHalf<OwnedReadHalf<Self>, OwnedWriteHalf<Self>>,
  ) {
    tls.into_split_with(Self::tls_split)
  }
}

/// TCP transport a request client hands to the TLS layer.
///
/// Without the `tls` feature every TCP driver can serve a client.
#[cfg(not(feature = "tls"))]
pub trait ReqTcp: TcpDriver {}

#[cfg(not(feature = "tls"))]
impl<T: TcpDriver> ReqTcp for T {}

/// One HTTP/1.1 connection lease.
///
/// A pooled lease returns to the [`ConnPool`] when the body is drained. A fresh
/// lease was opened for this request and is parked the same way, so a first
/// request also seeds the pool.
pub(super) struct H1Lease<D: ReqDriver, C: Clock + 'static = SystemClock> {
  /// Pooled or fresh connection.
  inner: H1LeaseInner<D>,
  /// Clock used to stamp the idle moment.
  clock: Rc<C>,
}

/// Storage of one lease.
enum H1LeaseInner<D: ReqDriver> {
  /// Lease taken from the pool; the pool handle inside it already names the site.
  Pooled(PooledConn<Box<H1Conn<Trans<D>>>>),
  /// Connection opened for this request, with the pool it returns to.
  Fresh {
    /// Boxed fresh connection so `H1Lease` fits inline inside `Response` without a per-request box.
    conn: Option<Box<H1Conn<Trans<D>>>>,
    /// Pool that receives the connection back.
    pool: ConnPool<Box<H1Conn<Trans<D>>>>,
    /// Site of the connection.
    auth: SmolAuth,
  },
}

impl<D: ReqDriver, C: Clock + 'static> H1Lease<D, C> {
  /// Wraps a pooled lease.
  pub(super) fn pooled(lease: PooledConn<Box<H1Conn<Trans<D>>>>, clock: Rc<C>) -> Self {
    Self {
      inner: H1LeaseInner::Pooled(lease),
      clock,
    }
  }

  /// Wraps a freshly opened connection.
  pub(super) fn fresh(
    conn: Box<H1Conn<Trans<D>>>,
    pool: ConnPool<Box<H1Conn<Trans<D>>>>,
    auth: SmolAuth,
    clock: Rc<C>,
  ) -> Self {
    Self {
      inner: H1LeaseInner::Fresh {
        conn: Some(conn),
        pool,
        auth,
      },
      clock,
    }
  }

  /// Mutably borrows the connection.
  pub(super) fn conn_mut(&mut self) -> Option<&mut H1Conn<Trans<D>>> {
    match &mut self.inner {
      H1LeaseInner::Pooled(lease) => Some(&mut **lease.conn_mut()),
      H1LeaseInner::Fresh { conn, .. } => conn.as_deref_mut(),
    }
  }

  /// Returns the connection to the pool when `reusable` is set.
  pub(super) fn release(&mut self, reusable: bool) {
    let now = self.clock.now_ns();
    match &mut self.inner {
      H1LeaseInner::Pooled(lease) => {
        if reusable {
          lease.conn_mut().set_read_timeout(None);
          lease.mark_reusable(now);
        } else {
          lease.mark_dirty();
        }
      }
      H1LeaseInner::Fresh { conn, pool, auth } => {
        if reusable {
          if let Some(mut conn) = conn.take() {
            conn.set_read_timeout(None);
            pool.put_idle(auth.clone(), conn, now);
          }
        } else {
          // A fresh connection has no pooled entry to mark dirty, so dropping
          // the handle is what closes the socket immediately.
          conn.take();
        }
      }
    }
  }
}

/// Forwards one transport call to the active `Plain` or `Tls` variant.
///
/// The three wrapper enums of this module differ only in the transport they
/// hold, so every trait method is the same two-arm dispatch over the same
/// method name.
macro_rules! forward_trans {
  ($this:expr, |$io:ident| $call:expr) => {
    match $this {
      Self::Plain($io) => $call,
      #[cfg(feature = "tls")]
      Self::Tls($io) => $call,
    }
  };
}

/// Transport of one HTTP/1.1 connection.
pub(super) enum Trans<D: ReqTcp> {
  /// Plain TCP.
  Plain(TcpStream<D>),
  /// TLS over TCP.
  #[cfg(feature = "tls")]
  Tls(TlsStream<D::Io>),
}

impl<D: ReqTcp> Trans<D> {
  /// Whether a file can be sent through the kernel without copying.
  pub(super) fn can_send_file(&self) -> bool {
    matches!(self, Self::Plain(_)) || self.is_ktls()
  }

  /// Whether record protection lives in the kernel.
  pub(super) fn is_ktls(&self) -> bool {
    match self {
      Self::Plain(_) => false,
      #[cfg(feature = "tls")]
      Self::Tls(stream) => stream.is_ktls_offloaded(),
    }
  }

  /// Bytes the userspace TLS machine still occupies.
  pub(super) fn user_tls_size(&self) -> usize {
    match self {
      Self::Plain(_) => 0,
      #[cfg(feature = "tls")]
      Self::Tls(stream) => stream.user_tls_size(),
    }
  }
}

impl<D: ReqTcp> AsDriverSock<D> for Trans<D> {
  #[inline]
  fn driver(&self) -> &Rc<D> {
    forward_trans!(self, |io| io.driver())
  }

  #[inline]
  fn driver_sock(&self) -> &D::Sock {
    forward_trans!(self, |io| io.driver_sock())
  }
}

impl<D: ReqTcp> AsyncReadRent for Trans<D> {
  async fn read<B: IoBufMut>(&mut self, buf: B) -> BufResult<usize, B> {
    forward_trans!(self, |io| io.read(buf).await)
  }
}

impl<D: ReqTcp> AsyncReadRentVec for Trans<D> {
  async fn read_vec<B: IoVecBufMut>(&mut self, buf: B) -> BufResult<usize, B> {
    forward_trans!(self, |io| io.read_vec(buf).await)
  }
}

impl<D: ReqTcp> AsyncWriteRent for Trans<D> {
  async fn write<B: IoBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    forward_trans!(self, |io| io.write(buf).await)
  }

  async fn flush(&mut self) -> IoResult<()> {
    forward_trans!(self, |io| io.flush().await)
  }

  async fn shutdown(&mut self) -> IoResult<()> {
    forward_trans!(self, |io| io.shutdown().await)
  }
}

impl<D: ReqTcp> AsyncWriteRentVec for Trans<D> {
  async fn write_vec<B: IoVecBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    forward_trans!(self, |io| io.write_vec(buf).await)
  }
}

/// Read half of one HTTP/2 transport.
pub(super) enum H2Rx<D: TcpDriver> {
  /// Plain owned read half.
  Plain(OwnedReadHalf<D>),
  /// TLS read half over an owned TCP read half.
  #[cfg(feature = "tls")]
  Tls(TlsReadHalf<OwnedReadHalf<D>, OwnedWriteHalf<D>>),
}

impl<D: TcpDriver> AsyncReadRent for H2Rx<D> {
  async fn read<B: IoBufMut>(&mut self, buf: B) -> BufResult<usize, B> {
    forward_trans!(self, |io| io.read(buf).await)
  }
}

impl<D: TcpDriver> AsyncReadRentVec for H2Rx<D> {
  async fn read_vec<B: IoVecBufMut>(&mut self, buf: B) -> BufResult<usize, B> {
    forward_trans!(self, |io| io.read_vec(buf).await)
  }
}

/// Write half of one HTTP/2 transport.
pub(super) enum H2Tx<D: TcpDriver> {
  /// Plain owned write half.
  Plain(OwnedWriteHalf<D>),
  /// TLS write half over an owned TCP write half.
  #[cfg(feature = "tls")]
  Tls(TlsWriteHalf<OwnedReadHalf<D>, OwnedWriteHalf<D>>),
}

impl<D: TcpDriver> AsyncWriteRent for H2Tx<D> {
  async fn write<B: IoBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    forward_trans!(self, |io| io.write(buf).await)
  }

  async fn flush(&mut self) -> IoResult<()> {
    forward_trans!(self, |io| io.flush().await)
  }

  async fn shutdown(&mut self) -> IoResult<()> {
    forward_trans!(self, |io| io.shutdown().await)
  }
}

impl<D: TcpDriver> AsyncWriteRentVec for H2Tx<D> {
  async fn write_vec<B: IoVecBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    forward_trans!(self, |io| io.write_vec(buf).await)
  }
}

/// Owned halves of one HTTP/2 transport.
pub(super) type H2Sock<D> = (H2Rx<D>, H2Tx<D>);

/// Connection opened by one request.
pub(super) enum Opened<D: ReqDriver> {
  /// HTTP/1.1 connection boxed so the fresh lease can move it without reboxing.
  H1(Box<H1Conn<Trans<D>>>),
  /// Multiplexed HTTP/2 connection.
  H2(Rc<H2Conn<H2Sock<D>>>),
}

/// Connects one socket and disables Nagle's algorithm.
pub(super) async fn dial<D: TcpDriver>(
  core: NetCore<D>,
  addr: SocketAddr,
) -> IoResult<TcpStream<D>> {
  let tcp = TcpStream::connect(core, addr).await?;
  tcp.set_nodelay(true)?;
  Ok(tcp)
}

/// Strips the brackets of an IPv6 literal, keeping every other host unchanged.
#[inline]
fn unbracket(host: &str) -> &str {
  host
    .strip_prefix('[')
    .and_then(|raw| raw.strip_suffix(']'))
    .unwrap_or(host)
}

/// Parses an IP address, accepting the bracketed IPv6 literal form.
pub(super) fn ip_literal(host: &str) -> Option<IpAddr> {
  unbracket(host).parse().ok()
}

/// Server name presented during the TLS handshake.
#[cfg(feature = "tls")]
pub(super) fn server_name(host: &str) -> &str {
  unbracket(host)
}
