#![cfg(feature = "h3")]
//! Dual-stack HTTP/1.1, HTTP/2 and HTTP/3 server behaviour, RPC over HTTP/3,
//! `Alt-Svc` injection and the hot-restart generation switch.
//!
//! The suite is split by topic: shared fixtures live in `common`, cross-protocol
//! and restart behaviour in `dual_stack` and `restart`, body and stream limits
//! in `body_and_limits`, timeouts and drain in `timeout_and_idle`, signal arming
//! in `signals` and response compression in `compress`.

mod body_and_limits;
mod common;
#[cfg(feature = "compress")]
mod compress;
mod dual_stack;
mod restart;
#[cfg(target_os = "linux")]
mod signals;
mod timeout_and_idle;
