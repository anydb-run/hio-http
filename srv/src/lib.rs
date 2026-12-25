//! Thread-per-core HTTP/1.1 and HTTP/2 server for hio.
//!
//! The crate provides a zero-copy request parser, a generic monomorphized
//! router with middleware layers, buffered and streaming responses, optional
//! server-side TLS, an optional HTTP/2 connection reached through ALPN or
//! plaintext h2c, and graceful shutdown through [`hio_signal::ShutdownFlag`].
//! The runtime-aware convenience constructors live on the `hio` facade's
//! `Server` wrapper, so this crate only exposes the driver-explicit
//! [`Server::on`] and [`Server::with_listener`] entry points.
//!
//! ```no_run
//! use std::rc::Rc;
//!
//! use hio_exec::Executor;
//! #[cfg(target_os = "linux")]
//! use hio_linux::LinuxDriver as PlatDriver;
//! #[cfg(target_os = "macos")]
//! use hio_mac::MacDriver as PlatDriver;
//! use hio_net::NetCore;
//! use hio_srv::{Response, Router, Server};
//! use hio_trait::{DriverCfg, IoResult};
//!
//! fn main() -> IoResult<()> {
//!   let (driver, _wake) = PlatDriver::new(&DriverCfg::new())?;
//!   let core = NetCore::new(Rc::clone(&driver));
//!   Executor::new(driver).block_on(async {
//!     let app = Router::new()
//!       .get("/health", || async { Response::ok("ok") });
//!     Server::on(core, "0.0.0.0:8080")?.serve(app).await
//!   })
//! }
//! ```
//!
//! The router, handlers and middleware use static dispatch. [`Ctx::shared`]
//! borrows typed service handles installed by middleware on the current core.

mod body;
#[cfg(feature = "compress")]
mod compress;
#[cfg(feature = "compress")]
mod compress_layer;
mod ctx;
mod error;
mod h1;
#[cfg(feature = "h2")]
pub(crate) mod h2;
#[cfg(feature = "h3")]
mod h3;
mod http;
mod layer;
mod req_body;
mod response;
mod router;
mod server;
mod write;

#[cfg(test)]
#[path = "../tests/unit/alloc.rs"]
pub(crate) mod test_alloc;

/// ALPN token of HTTP/2, for `rustls::ServerConfig::alpn_protocols`.
#[cfg(feature = "h2")]
pub const ALPN_PROTOCOL_H2: &[u8] = b"h2";
/// ALPN token of HTTP/1.1, for `rustls::ServerConfig::alpn_protocols`.
#[cfg(feature = "h2")]
pub const ALPN_PROTOCOL_HTTP11: &[u8] = b"http/1.1";

#[cfg(feature = "compress")]
pub use self::compress::CompressCfg;
#[cfg(feature = "compress")]
pub use self::compress_layer::{CompressLayer, CompressLayerSvc};
#[cfg(feature = "h3")]
pub use self::h3::H3Cfg;
pub use self::{
  body::{ChunkSendErr, ChunkTx, StreamBody, StreamClosed, StreamDone, StreamOutcome},
  ctx::{AttrValue, Ctx, PeerAddr},
  error::{Result, SrvError},
  h1::{H1Conn, RequestHead},
  http::{HeaderLi, HeaderPair, Version},
  layer::{Layer, Service, ServiceFn},
  req_body::ReqBody,
  response::{ALT_SVC_MAX_AGE, Body, IntoResponse, Response},
  router::{Handler, Merge, MethodFilter, Nest, NoRoute, RouteNode, Router},
  server::{
    DEFAULT_BODY_TIMEOUT, DEFAULT_DRAIN_TIMEOUT, DEFAULT_HEAD_TIMEOUT, DEFAULT_MAX_BODY_LEN,
    DEFAULT_MAX_REQUEST, DEFAULT_MAX_STREAM_LIMIT, DEFAULT_READ_TIMEOUT, Server, SrvCfg,
  },
};
