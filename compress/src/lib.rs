//! HTTP content-coding contract for hio.
//!
//! The crate separates three concerns that the HTTP stack shares between the
//! client and the server:
//!
//! - [`Encoding`] names an RFC 9110 content coding independently of the
//!   algorithms compiled into a build.
//! - [`negotiate_accept_encoding`] picks a coding from `Accept-Encoding` with
//!   one pass and no heap use.
//! - [`Codec`] and [`CodecStack`] describe one-shot and streaming encoders and
//!   decoders without `dyn`, so every call stays monomorphized and the same
//!   contracts serve `hio_srv`, `hio_req` and downstream crates.
//!
//! `default-features = false` keeps only `core` plus `alloc`: no compression
//! backend is linked, while the traits, token parser and negotiator remain
//! available. The `zstd` and `br` features are `no_std`; `gzip` and `deflate`
//! require `std` because `flate2` has no `no_std` mode.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

extern crate alloc;

pub mod codec;
pub mod encoding;
pub mod error;
pub mod negotiate;

#[cfg(feature = "br")]
pub mod br;
#[cfg(feature = "deflate")]
pub mod deflate;
#[cfg(any(feature = "gzip", feature = "deflate"))]
mod flate;
#[cfg(feature = "gzip")]
pub mod gzip;
#[cfg(feature = "zstd")]
pub mod zstd;

#[cfg(any(feature = "zstd", feature = "br", feature = "gzip"))]
pub mod builtin;

#[cfg(any(feature = "zstd", feature = "br", feature = "gzip"))]
pub use builtin::{
  BuiltinCodec, BuiltinDecoder, BuiltinOneShot, BuiltinStream, DEFAULT_PREF_LI,
  default_accept_encoding,
};
pub use codec::{
  ChainDecoder, ChainEncoder, Codec, CodecChain, CodecStack, DEFAULT_MAX_LAYER_CNT,
  DEFAULT_MAX_OUTPUT_BYTE, DEFAULT_MAX_WINDOW_BYTE, DecodeLimit, DecodeStep, NoCodec,
  OneShotEncoder, PassDecoder, PassEncoder, StreamDecoder, StreamEncoder,
};
pub use encoding::{
  Encoding, is_tchar, is_token, parse_content_encoding_buf, parse_content_encoding_field_li,
  parse_content_encoding_li, trim_ows,
};
pub use error::CompressError;
pub use negotiate::{
  NEGOTIATE_MAX_PREF, negotiate_accept_encoding, negotiate_accept_encoding_owned,
};
