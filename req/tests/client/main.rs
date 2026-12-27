//! End-to-end behaviour of the request client over the deterministic mock.
//!
//! Every server runs in-process on the mock driver: one accept loop per
//! listener and one task per connection. The tests cover HTTP/1.1 methods,
//! chunked streaming, keep-alive reuse, redirects, zero-copy file upload,
//! h2c prior knowledge, JSON, the middleware pipeline and the thread-local
//! default client.
//!
//! Shared routing fixtures live in `common` and `h2_common`; the remaining
//! modules group protocol, redirect, middleware, compression and TLS cases.

mod common;
#[cfg(feature = "compress")]
mod compress;
mod h1;
mod h2;
mod h2_common;
#[cfg(all(feature = "tls", not(miri)))]
#[path = "../common/mod.rs"]
mod handshake;
mod mid_and_dns;
mod redirect;
#[cfg(all(feature = "tls", not(miri)))]
mod tls;
