//! HTTP/2 wire primitives shared by the hio client and server.
//!
//! The crate carries the pieces both sides must agree on: RFC 7541 HPACK with a
//! bounded dynamic table, RFC 9113 frame constants and a zero-copy frame reader,
//! continuation header-block assembly, connection multiplexing state, and the
//! single-core generation gate that wakes multiplexed waiters without atomics
//! or locks.
//!
//! Every buffer is a `hio_buf::LocalBuf`, so a decoded field or frame payload is
//! a view of the transport read window instead of a fresh allocation. The
//! modules are independent; a caller imports exactly the one it needs.

pub mod frame;
pub mod gate;
pub mod head;
pub mod hpack;
pub mod mux;
