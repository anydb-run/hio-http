//! Thread-local HTTP client layer for hio.
//!
//! `hio_req` keeps every structure on the core that uses it: the connection
//! pool is an `Rc<RefCell<..>>`, HTTP/2 multiplexing is one reader and one
//! writer task per connection, and the middleware stack monomorphizes from
//! Rust 2024 [`AsyncFn`](https://doc.rust-lang.org/std/ops/trait.AsyncFn.html)
//! bounds. The higher layer adds URL parsing, HTTP/1.1 and HTTP/2 framing, HPACK,
//! DNS, TLS with ALPN dispatch, zero-copy file upload and optional `sonic-rs`
//! JSON.

mod auth;
mod client;
mod error;
mod h1;
mod h2;
pub mod mid;
mod pool;

use core::time::Duration;

/// `dur` in nanoseconds for clock comparisons, saturating at `u64::MAX`.
///
/// A budget longer than a clock span never expires instead of wrapping to zero.
#[inline]
pub(crate) const fn ns_saturating(dur: Duration) -> u64 {
  let ns = dur.as_nanos();
  if ns > u64::MAX as u128 {
    u64::MAX
  } else {
    ns as u64
  }
}

pub use auth::{HOST_INLINE_MAX, Scheme, SmolAuth, parse_url};
pub use client::{
  AlpnPolicy, Body, Client, ClientBuilder, DEFAULT_MAX_DECOMPRESS_LEN, DefaultRequestBuilder,
  DefaultResponse, HeaderPair, MethodSpec, ReqDriver, ReqTcp, Request, RequestBuilder, Response,
  clear_default_client, custom_method, delete, get, head, install_default_client, options, patch,
  post, put, request,
};
pub use error::{ReqError, Result};
pub use h1::{H1Conn, Head, HeaderRef, Version};
pub use h2::{H2Conn, H2Head, H2Io, H2Stream};
// `H2Head::field_li` hands out decoded HPACK fields, so the field type is
// part of this crate's public signature and is re-exported unconditionally.
// The encoder and decoder themselves live in `hio::http::h2::hpack`.
pub use hio_h2::hpack::HpackField;
pub use pool::{ConnPool, PoolCfg, PoolReclaim, PooledConn};

/// Largest number of informational `1xx` heads one request or stream may carry.
///
/// The application never sees them, so the cap is the only bound on the work a
/// peer can force for one request: without it a peer could spend the connection
/// on header blocks that are decoded and dropped.
pub(crate) const MAX_INFO_CNT: usize = 8;
/// Detail reported when a peer exceeds [`MAX_INFO_CNT`].
pub(crate) const TXT_INFO_FLOOD: &str = "too many informational responses";
