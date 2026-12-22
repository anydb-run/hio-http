//! Generic HTTP middleware for `hio_srv`.
//!
//! This crate knows nothing about RPC framing, device cookies or captcha
//! tokens. It only reads the request head, the connected peer and the request
//! attributes.

mod cors;
mod limit;
mod real_ip;
mod trace;

pub use self::{
  cors::{Cors, CorsOrigin},
  limit::BodyLimit,
  real_ip::{Ip, RealIp, real_ip_of, real_ip_of_attr, set_real_ip},
  trace::{DurFmt, TraceLog},
};
