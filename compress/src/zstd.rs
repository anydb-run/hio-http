//! Zstandard codecs backed by `mzstd`.
//!
//! HTTP peers enforce RFC 9659: a `zstd` frame window above 8 MiB is refused
//! by Chrome 123+ and Firefox 126+. Every encoder path therefore pins
//! `window_log` at or below [`HTTP_ZSTD_MAX_WINDOW_LOG`] even when the level
//! would select a larger window, and every decoder path rejects a frame that
//! declares one above it.

use alloc::{vec, vec::Vec};

use mzstd::{
  CompressionParams, Compressor, DecodeError, DecodeLimits, DecodeOperation, DecoderConfig,
  DecoderSessionOwned, DecoderStatus, Decompressor, EncodeError, EncoderConfig,
  EncoderSessionOwned, EncoderStatus, Level, Operation, StreamConfig,
};

use crate::{
  codec::{Codec, DecodeLimit, DecodeStep, OneShotEncoder, StreamDecoder, StreamEncoder},
  error::CompressError,
};

/// RFC 9659 hard cap: the largest window an HTTP `zstd` frame may declare.
pub const HTTP_ZSTD_MAX_WINDOW_LOG: u8 = 23;
/// Default compression level.
pub const HTTP_ZSTD_DEFAULT_LEVEL: i32 = 3;
/// Window log for caller-buffered responses.
pub const HTTP_ZSTD_BUF_WINDOW_LOG: u8 = 20;
/// Window log for long-lived connection streams.
pub const HTTP_ZSTD_STREAM_WINDOW_LOG: u8 = 16;
/// Smallest window log the Zstandard format accepts.
const MIN_WINDOW_LOG: u8 = 10;
/// Scratch buffer used to drive the backend's slice API.
const BUF_BYTE: usize = 16 * 1024;

/// Zstandard encoder configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ZstdCfg {
  level: i32,
  window_log: u8,
}

impl ZstdCfg {
  /// The default level and buffer window.
  #[must_use]
  pub const fn new() -> Self {
    Self {
      level: HTTP_ZSTD_DEFAULT_LEVEL,
      window_log: HTTP_ZSTD_BUF_WINDOW_LOG,
    }
  }

  /// Sets the compression level.
  ///
  /// # Errors
  ///
  /// [`CompressError::InvalidCfg`] outside the Zstandard range.
  pub const fn with_level(self, level: i32) -> Result<Self, CompressError> {
    if level < Level::MIN.get() || level > Level::MAX.get() {
      return Err(CompressError::InvalidCfg);
    }
    Ok(Self { level, ..self })
  }

  /// Sets the explicit window log.
  ///
  /// # Errors
  ///
  /// [`CompressError::WindowTooLarge`] above [`HTTP_ZSTD_MAX_WINDOW_LOG`],
  /// [`CompressError::InvalidCfg`] below the format minimum.
  pub const fn with_window_log(self, window_log: u8) -> Result<Self, CompressError> {
    if window_log > HTTP_ZSTD_MAX_WINDOW_LOG {
      return Err(CompressError::WindowTooLarge);
    }
    if window_log < MIN_WINDOW_LOG {
      return Err(CompressError::InvalidCfg);
    }
    Ok(Self { window_log, ..self })
  }

  /// The compression level.
  #[must_use]
  pub const fn level(self) -> i32 {
    self.level
  }

  /// The window log used by the one-shot encoder.
  #[must_use]
  pub const fn window_log(self) -> u8 {
    self.window_log
  }

  /// The window log used by the streaming encoder, capped for connections.
  #[must_use]
  pub const fn stream_window_log(self) -> u8 {
    if self.window_log < HTTP_ZSTD_STREAM_WINDOW_LOG {
      self.window_log
    } else {
      HTTP_ZSTD_STREAM_WINDOW_LOG
    }
  }

  /// Builds the backend configuration with an explicit window.
  fn backend_cfg(self, window_log: u8) -> Result<EncoderConfig, CompressError> {
    let level = Level::try_from(self.level).map_err(|_| CompressError::InvalidCfg)?;
    Ok(
      EncoderConfig::default()
        .with_level(level)
        .with_params(CompressionParams::default().with_window_log(u32::from(window_log))),
    )
  }
}

impl Default for ZstdCfg {
  fn default() -> Self {
    Self::new()
  }
}

/// Zstandard codec family.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ZstdCodec {
  /// Encoder settings.
  pub cfg: ZstdCfg,
}

impl ZstdCodec {
  /// Builds a codec with `cfg`.
  #[must_use]
  pub const fn new(cfg: ZstdCfg) -> Self {
    Self { cfg }
  }
}

impl Codec for ZstdCodec {
  type OneShot = ZstdOneShot;
  type Stream = ZstdStream;
  type Decoder = ZstdDecoder;

  fn one_shot(&self) -> Result<Self::OneShot, CompressError> {
    Ok(ZstdOneShot {
      compressor: Compressor::new(self.cfg.backend_cfg(self.cfg.window_log)?)
        .map_err(|_| CompressError::InvalidCfg)?,
    })
  }

  fn stream(&self) -> Result<Self::Stream, CompressError> {
    let compressor = Compressor::new(self.cfg.backend_cfg(self.cfg.stream_window_log())?)
      .map_err(|_| CompressError::InvalidCfg)?;
    Ok(ZstdStream {
      session: compressor.into_session(StreamConfig::default()),
      buf: vec![0; BUF_BYTE],
    })
  }

  fn decoder(&self, limit: DecodeLimit) -> Result<Self::Decoder, CompressError> {
    ZstdDecoder::new(limit)
  }
}

/// One-shot Zstandard encoder.
pub struct ZstdOneShot {
  compressor: Compressor,
}

impl OneShotEncoder for ZstdOneShot {
  fn compress_into(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<(), CompressError> {
    // `compress_into` declares `src.len()` as the pledged source size, so the
    // window shrinks to the content and the frame records its exact size.
    self
      .compressor
      .compress_into(src, dst)
      .map(|_| ())
      .map_err(map_encode)
  }
}

/// Streaming Zstandard encoder.
pub struct ZstdStream {
  session: EncoderSessionOwned,
  buf: Vec<u8>,
}

impl StreamEncoder for ZstdStream {
  fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<(), CompressError> {
    let mut rest = src;
    while !rest.is_empty() {
      let progress = self
        .session
        .process(rest, &mut self.buf, Operation::Continue)
        .map_err(map_encode)?;
      rest = &rest[progress.consumed..];
      dst.extend_from_slice(&self.buf[..progress.produced]);
      if progress.consumed == 0 && progress.produced == 0 {
        return Err(CompressError::Backend);
      }
    }
    Ok(())
  }

  fn flush(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    loop {
      let progress = self.session.flush(&mut self.buf).map_err(map_encode)?;
      dst.extend_from_slice(&self.buf[..progress.produced]);
      if progress.status != EncoderStatus::NeedsOutput {
        return Ok(());
      }
    }
  }

  fn finish(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    loop {
      let progress = self.session.finish(&mut self.buf).map_err(map_encode)?;
      dst.extend_from_slice(&self.buf[..progress.produced]);
      match progress.status {
        EncoderStatus::Finished => return Ok(()),
        EncoderStatus::NeedsOutput => {}
        EncoderStatus::NeedsInput => return Err(CompressError::Backend),
      }
    }
  }

  fn reset(&mut self) {
    self.session.reinit(StreamConfig::default());
  }
}

/// Streaming Zstandard decoder with RFC 9659 and output limits.
pub struct ZstdDecoder {
  session: DecoderSessionOwned,
  buf: Vec<u8>,
  done: bool,
  reset_err: Option<CompressError>,
}

impl ZstdDecoder {
  /// Builds a decoder bounded by `limit`.
  ///
  /// # Errors
  ///
  /// [`CompressError::WindowTooLarge`] when the limit cannot be represented.
  pub fn new(limit: DecodeLimit) -> Result<Self, CompressError> {
    let limits = zstd_limits(limit)?;
    let cfg = DecoderConfig::default().with_limits(limits);
    Ok(Self {
      session: Decompressor::new(cfg).into_session(),
      buf: vec![0; BUF_BYTE],
      done: false,
      reset_err: None,
    })
  }
}

impl StreamDecoder for ZstdDecoder {
  fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<DecodeStep, CompressError> {
    if let Some(err) = self.reset_err {
      return Err(err);
    }
    let mut rest = src;
    loop {
      let progress = self
        .session
        .process(rest, &mut self.buf, DecodeOperation::Process)
        .map_err(|error| map_decode(error.error))?;
      rest = &rest[progress.consumed..];
      dst.extend_from_slice(&self.buf[..progress.produced]);
      match progress.status {
        DecoderStatus::NeedsOutput => {}
        DecoderStatus::Finished => {
          self.done = true;
          return Ok(DecodeStep::Done);
        }
        DecoderStatus::NeedsInput => {
          if rest.is_empty() {
            return Ok(DecodeStep::NeedInput);
          }
          if progress.consumed == 0 && progress.produced == 0 {
            return Err(CompressError::CorruptData);
          }
        }
      }
    }
  }

  fn finish(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    if let Some(err) = self.reset_err {
      return Err(err);
    }
    if self.done {
      return Ok(());
    }
    loop {
      let progress = self
        .session
        .finish(&mut self.buf)
        .map_err(|error| map_decode(error.error))?;
      dst.extend_from_slice(&self.buf[..progress.produced]);
      match progress.status {
        DecoderStatus::NeedsOutput => {}
        DecoderStatus::Finished => {
          self.done = true;
          return Ok(());
        }
        DecoderStatus::NeedsInput => return Err(CompressError::CorruptData),
      }
    }
  }

  fn reset(&mut self, limit: DecodeLimit) {
    match zstd_limits(limit) {
      Ok(limits) => {
        self.session =
          Decompressor::new(DecoderConfig::default().with_limits(limits)).into_session();
        self.reset_err = None;
      }
      Err(err) => {
        // Discard the previous decoder session and retain no stale limit; any
        // subsequent operation surfaces `err` explicitly.
        let safe = DecodeLimits::default().with_max_output_bytes(Some(0));
        self.session = Decompressor::new(DecoderConfig::default().with_limits(safe)).into_session();
        self.reset_err = Some(err);
      }
    }
    self.buf.fill(0);
    self.done = false;
  }
}

/// Maps a caller limit to the backend's window and output budgets.
fn zstd_limits(limit: DecodeLimit) -> Result<DecodeLimits, CompressError> {
  let log = window_log_for(limit.max_window_byte);
  let limits = DecodeLimits::default()
    .with_max_window_log(log)
    .map_err(|_| CompressError::WindowTooLarge)?;
  Ok(limits.with_max_output_bytes(Some(limit.max_output_byte as u64)))
}

/// Converts a byte cap into the largest window log it allows.
fn window_log_for(max_window_byte: usize) -> u8 {
  let log = if max_window_byte == 0 {
    MIN_WINDOW_LOG
  } else {
    max_window_byte.ilog2() as u8
  };
  log.clamp(MIN_WINDOW_LOG, HTTP_ZSTD_MAX_WINDOW_LOG)
}

/// Maps an encoder failure to the crate error.
fn map_encode(error: EncodeError) -> CompressError {
  match error {
    EncodeError::InputSizeMismatch { .. } | EncodeError::InvalidState => CompressError::InvalidCfg,
    _ => CompressError::Backend,
  }
}

/// Maps a decoder failure to the crate error.
fn map_decode(error: DecodeError) -> CompressError {
  match error {
    DecodeError::WindowLimitExceeded { .. } => CompressError::WindowTooLarge,
    DecodeError::OutputLimitExceeded { .. } => CompressError::OutputLimitExceeded,
    DecodeError::UnexpectedEndOfInput | DecodeError::InvalidState => CompressError::CorruptData,
    _ => CompressError::CorruptData,
  }
}
