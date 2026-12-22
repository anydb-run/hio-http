//! gzip codecs backed by `flate2` with its pure-Rust `zlib-rs` engine.
//!
//! The gzip wrapper (header, CRC-32 and ISIZE) is handled by the backend, so
//! this module owns only configuration and output-limit policy. Concatenated
//! members are accepted and share one cumulative output limit.

use alloc::vec::Vec;

use crate::{
  codec::{Codec, DecodeLimit, DecodeStep, OneShotEncoder, StreamDecoder, StreamEncoder},
  error::CompressError,
  flate::{FlateDecoder, FlateStream, compress_finish},
};

/// Default gzip compression level.
pub const HTTP_GZIP_DEFAULT_LEVEL: u32 = 4;
/// Largest gzip compression level.
pub const HTTP_GZIP_MAX_LEVEL: u32 = 9;

/// gzip encoder configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GzipCfg {
  level: u32,
}

impl GzipCfg {
  /// The default level.
  #[must_use]
  pub const fn new() -> Self {
    Self {
      level: HTTP_GZIP_DEFAULT_LEVEL,
    }
  }

  /// Sets the deflate level.
  ///
  /// # Errors
  ///
  /// [`CompressError::InvalidCfg`] above [`HTTP_GZIP_MAX_LEVEL`].
  pub const fn with_level(self, level: u32) -> Result<Self, CompressError> {
    if level > HTTP_GZIP_MAX_LEVEL {
      return Err(CompressError::InvalidCfg);
    }
    Ok(Self { level })
  }

  /// The deflate level.
  #[must_use]
  pub const fn level(self) -> u32 {
    self.level
  }
}

impl Default for GzipCfg {
  fn default() -> Self {
    Self::new()
  }
}

/// gzip codec family.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GzipCodec {
  /// Encoder settings.
  pub cfg: GzipCfg,
}

impl GzipCodec {
  /// Builds a codec with `cfg`.
  #[must_use]
  pub const fn new(cfg: GzipCfg) -> Self {
    Self { cfg }
  }
}

impl Codec for GzipCodec {
  type OneShot = GzipOneShot;
  type Stream = GzipStream;
  type Decoder = GzipDecoder;

  fn one_shot(&self) -> Result<Self::OneShot, CompressError> {
    Ok(GzipOneShot::new(self.cfg))
  }

  fn stream(&self) -> Result<Self::Stream, CompressError> {
    Ok(GzipStream {
      inner: FlateStream::new::<true>(self.cfg.level),
    })
  }

  fn decoder(&self, limit: DecodeLimit) -> Result<Self::Decoder, CompressError> {
    Ok(GzipDecoder::new(limit))
  }
}

/// One-shot gzip encoder.
#[derive(Clone, Copy, Debug)]
pub struct GzipOneShot {
  cfg: GzipCfg,
}

impl GzipOneShot {
  /// Builds a one-shot encoder with `cfg`.
  #[must_use]
  pub const fn new(cfg: GzipCfg) -> Self {
    Self { cfg }
  }
}

impl OneShotEncoder for GzipOneShot {
  fn compress_into(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<(), CompressError> {
    compress_finish::<true>(self.cfg.level, src, dst)
  }
}

/// Streaming gzip encoder.
#[derive(Debug)]
pub struct GzipStream {
  inner: FlateStream,
}

impl StreamEncoder for GzipStream {
  fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<(), CompressError> {
    self.inner.push(src, dst)
  }

  fn flush(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    self.inner.flush(dst)
  }

  fn finish(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    self.inner.finish(dst)
  }

  fn reset(&mut self) {
    self.inner.reset();
  }
}

/// Streaming gzip decoder with a cumulative output budget.
#[derive(Debug)]
pub struct GzipDecoder {
  inner: FlateDecoder<true>,
}

impl GzipDecoder {
  /// Builds a decoder bounded by `limit`.
  #[must_use]
  pub fn new(limit: DecodeLimit) -> Self {
    Self {
      inner: FlateDecoder::new(limit),
    }
  }
}

impl StreamDecoder for GzipDecoder {
  fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<DecodeStep, CompressError> {
    self.inner.push(src, dst)
  }

  fn finish(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    self.inner.finish(dst)
  }

  fn reset(&mut self, limit: DecodeLimit) {
    self.inner.reset(limit);
  }
}
