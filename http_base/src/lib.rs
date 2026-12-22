//! Shared HTTP byte grammar for every protocol layer.
//!
//! The tables and scanners in this crate are identical for HTTP/1.1, HTTP/2 and
//! HTTP/3, so they live here instead of in any one protocol crate. Only
//! `hio_buf` is pulled in, keeping the dependency on this crate allocation-only.

pub mod b64;
pub mod cookie;
pub mod field;
pub mod grammar;
pub mod huffman;
pub mod prefix_int;
pub mod vocab;

mod simd;
