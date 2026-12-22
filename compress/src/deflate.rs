//! RFC 1950 zlib-wrapped deflate codecs backed by `flate2` (`zlib-rs`).

use alloc::vec::Vec;

use crate::{
  codec::{Codec, DecodeLimit, DecodeStep, OneShotEncoder, StreamDecoder, StreamEncoder},
  error::CompressError,
  flate::{FlateDecoder, FlateStream, compress_finish},
};

/// Default deflate compression level.
pub const HTTP_DEFLATE_DEFAULT_LEVEL: u32 = 4;
/// Largest deflate compression level.
pub const HTTP_DEFLATE_MAX_LEVEL: u32 = 9;

/// RFC 1950 zlib deflate encoder configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeflateCfg {
  level: u32,
}

impl DeflateCfg {
  /// The default level.
  #[must_use]
  pub const fn new() -> Self {
    Self {
      level: HTTP_DEFLATE_DEFAULT_LEVEL,
    }
  }

  /// Sets the deflate level.
  ///
  /// # Errors
  ///
  /// [`CompressError::InvalidCfg`] above [`HTTP_DEFLATE_MAX_LEVEL`].
  pub const fn with_level(self, level: u32) -> Result<Self, CompressError> {
    if level > HTTP_DEFLATE_MAX_LEVEL {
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

impl Default for DeflateCfg {
  fn default() -> Self {
    Self::new()
  }
}

/// RFC 1950 zlib deflate codec family.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DeflateCodec {
  /// Encoder settings.
  pub cfg: DeflateCfg,
}

impl DeflateCodec {
  /// Builds a codec with `cfg`.
  #[must_use]
  pub const fn new(cfg: DeflateCfg) -> Self {
    Self { cfg }
  }
}

impl Codec for DeflateCodec {
  type OneShot = DeflateOneShot;
  type Stream = DeflateStream;
  type Decoder = DeflateDecoder;

  fn one_shot(&self) -> Result<Self::OneShot, CompressError> {
    Ok(DeflateOneShot::new(self.cfg))
  }

  fn stream(&self) -> Result<Self::Stream, CompressError> {
    Ok(DeflateStream {
      inner: FlateStream::new::<false>(self.cfg.level),
    })
  }

  fn decoder(&self, limit: DecodeLimit) -> Result<Self::Decoder, CompressError> {
    Ok(DeflateDecoder::new(limit))
  }
}

/// One-shot RFC 1950 zlib deflate encoder.
#[derive(Clone, Copy, Debug)]
pub struct DeflateOneShot {
  cfg: DeflateCfg,
}

impl DeflateOneShot {
  /// Builds a one-shot encoder with `cfg`.
  #[must_use]
  pub const fn new(cfg: DeflateCfg) -> Self {
    Self { cfg }
  }
}

impl OneShotEncoder for DeflateOneShot {
  fn compress_into(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<(), CompressError> {
    compress_finish::<false>(self.cfg.level, src, dst)
  }
}

/// Streaming RFC 1950 zlib deflate encoder.
#[derive(Debug)]
pub struct DeflateStream {
  inner: FlateStream,
}

impl StreamEncoder for DeflateStream {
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

/// Streaming RFC 1950 zlib deflate decoder with a cumulative output budget.
#[derive(Debug)]
pub struct DeflateDecoder {
  inner: FlateDecoder<false>,
}

impl DeflateDecoder {
  /// Builds a decoder bounded by `limit`.
  #[must_use]
  pub fn new(limit: DecodeLimit) -> Self {
    Self {
      inner: FlateDecoder::new(limit),
    }
  }
}

impl StreamDecoder for DeflateDecoder {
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
