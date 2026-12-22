//! Zero-`dyn` content-coding traits and a statically dispatched layer chain.
//!
//! An encoder appends to the caller's `Vec`, so a codec owns no output buffer.
//! A decoder reports a [`DecodeStep`] and enforces [`DecodeLimit`] itself,
//! which keeps every bound at the boundary that sees untrusted bytes.

use alloc::vec::Vec;

use crate::error::CompressError;

/// Default cap on a decoder's declared sliding window: 8 MiB.
pub const DEFAULT_MAX_WINDOW_BYTE: usize = 8 * 1024 * 1024;
/// Default cap on a decoder's total output: 64 MiB.
pub const DEFAULT_MAX_OUTPUT_BYTE: usize = 64 * 1024 * 1024;
/// Default cap on nested content codings.
pub const DEFAULT_MAX_LAYER_CNT: u8 = 2;

/// Decoder resource limits for one stream.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DecodeLimit {
  /// Largest accepted sliding window in bytes.
  ///
  /// Only codecs that accept a caller window enforce it: Zstandard checks the
  /// window a frame declares, while Brotli and gzip are bounded by their own
  /// formats (16 MiB and 32 KiB).
  pub max_window_byte: usize,
  /// Largest total output in bytes.
  pub max_output_byte: usize,
  /// Largest number of nested codings.
  pub max_layer_cnt: u8,
}

impl DecodeLimit {
  /// The documented defaults.
  #[must_use]
  pub const fn new() -> Self {
    Self {
      max_window_byte: DEFAULT_MAX_WINDOW_BYTE,
      max_output_byte: DEFAULT_MAX_OUTPUT_BYTE,
      max_layer_cnt: DEFAULT_MAX_LAYER_CNT,
    }
  }

  /// Sets the sliding-window cap.
  #[must_use]
  pub const fn with_max_window_byte(mut self, max_window_byte: usize) -> Self {
    self.max_window_byte = max_window_byte;
    self
  }

  /// Sets the output cap.
  #[must_use]
  pub const fn with_max_output_byte(mut self, max_output_byte: usize) -> Self {
    self.max_output_byte = max_output_byte;
    self
  }

  /// Sets the nesting cap.
  #[must_use]
  pub const fn with_max_layer_cnt(mut self, max_layer_cnt: u8) -> Self {
    self.max_layer_cnt = max_layer_cnt;
    self
  }
}

impl Default for DecodeLimit {
  fn default() -> Self {
    Self::new()
  }
}

/// One-shot compression into a caller-owned vector.
pub trait OneShotEncoder {
  /// Appends the compressed frame for `src` to `dst`.
  ///
  /// # Errors
  ///
  /// A backend failure or a configuration the constructor let through.
  fn compress_into(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<(), CompressError>;
}

/// Incremental compression with an explicit sync-flush point.
pub trait StreamEncoder {
  /// Compresses `src` and appends the produced bytes to `dst`.
  ///
  /// # Errors
  ///
  /// A backend failure.
  fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<(), CompressError>;

  /// Flushes everything accepted so far so a decoder can emit it before the
  /// frame ends. The sliding window stays alive.
  ///
  /// # Errors
  ///
  /// A backend failure.
  fn flush(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError>;

  /// Ends the frame and appends its trailer.
  ///
  /// # Errors
  ///
  /// A backend failure.
  fn finish(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError>;

  /// Starts a new frame, dropping any unfinished one.
  fn reset(&mut self);
}

/// Progress of one decoder `push`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecodeStep {
  /// Everything offered was accepted; more input is required.
  NeedInput,
  /// The compressed stream ended and its output is complete.
  Done,
}

/// Incremental decoding with explicit resource limits.
pub trait StreamDecoder {
  /// Decodes `src` and appends plaintext to `dst`.
  ///
  /// The decoder consumes all of `src` or returns an error, so `dst` always
  /// holds every byte the input allowed.
  ///
  /// # Errors
  ///
  /// [`CompressError::CorruptData`], [`CompressError::WindowTooLarge`] or
  /// [`CompressError::OutputLimitExceeded`].
  fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<DecodeStep, CompressError>;

  /// Confirms the input ended and appends any pending plaintext.
  ///
  /// # Errors
  ///
  /// [`CompressError::CorruptData`] for a truncated stream.
  fn finish(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError>;

  /// Starts a new stream with `limit`.
  fn reset(&mut self, limit: DecodeLimit);
}

/// A statically dispatched codec family.
///
/// Implementors name their concrete encoder and decoder types, so a server or
/// client selects a codec once and keeps monomorphized calls on the hot path.
pub trait Codec: Clone + 'static {
  /// The one-shot encoder type.
  type OneShot: OneShotEncoder;
  /// The streaming encoder type.
  type Stream: StreamEncoder;
  /// The streaming decoder type.
  type Decoder: StreamDecoder;

  /// Builds a one-shot encoder.
  ///
  /// # Errors
  ///
  /// A configuration the backend rejects.
  fn one_shot(&self) -> Result<Self::OneShot, CompressError>;

  /// Builds a streaming encoder.
  ///
  /// # Errors
  ///
  /// A configuration the backend rejects.
  fn stream(&self) -> Result<Self::Stream, CompressError>;

  /// Builds a decoder bounded by `limit`.
  ///
  /// # Errors
  ///
  /// [`CompressError::WindowTooLarge`] when the limit is unusable.
  fn decoder(&self, limit: DecodeLimit) -> Result<Self::Decoder, CompressError>;
}

/// A stack of codings applied in order, encoded left to right.
///
/// The terminal unit is [`NoCodec`], so the same trait covers zero, one or any
/// number of layers without a boxed list.
pub trait CodecStack: Clone + 'static {
  /// Number of real codings in this stack.
  const LAYER_CNT: u8;
  /// The stacked encoder type.
  type Encoder: StreamEncoder;
  /// The stacked decoder type.
  type Decoder: StreamDecoder;

  /// Builds the encoder that applies this stack's codings in order.
  ///
  /// # Errors
  ///
  /// A codec configuration failure.
  fn encoder(&self) -> Result<Self::Encoder, CompressError>;

  /// Builds the decoder that reverses this stack's codings.
  ///
  /// # Errors
  ///
  /// [`CompressError::TooManyLayer`] or a codec configuration failure.
  fn decoder(&self, limit: DecodeLimit) -> Result<Self::Decoder, CompressError>;
}

/// The empty codec stack.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoCodec;

impl CodecStack for NoCodec {
  const LAYER_CNT: u8 = 0;
  type Encoder = PassEncoder;
  type Decoder = PassDecoder;

  fn encoder(&self) -> Result<Self::Encoder, CompressError> {
    Ok(PassEncoder)
  }

  fn decoder(&self, limit: DecodeLimit) -> Result<Self::Decoder, CompressError> {
    Ok(PassDecoder::new(limit))
  }
}

/// A stack of `codec` followed by `next`.
#[derive(Clone)]
pub struct CodecChain<C: Codec, Next: CodecStack> {
  /// The first coding applied on encode.
  pub codec: C,
  /// The remaining codings.
  pub next: Next,
}

impl<C: Codec, Next: CodecStack> CodecChain<C, Next> {
  /// Builds a chain from one codec and the rest of the stack.
  #[must_use]
  pub const fn new(codec: C, next: Next) -> Self {
    Self { codec, next }
  }
}

impl<C: Codec, Next: CodecStack> CodecStack for CodecChain<C, Next> {
  const LAYER_CNT: u8 = 1u8.saturating_add(Next::LAYER_CNT);
  type Encoder = ChainEncoder<C::Stream, Next::Encoder>;
  type Decoder = ChainDecoder<C::Decoder, Next::Decoder>;

  fn encoder(&self) -> Result<Self::Encoder, CompressError> {
    Ok(ChainEncoder::new(
      self.codec.stream()?,
      self.next.encoder()?,
    ))
  }

  fn decoder(&self, limit: DecodeLimit) -> Result<Self::Decoder, CompressError> {
    if Self::LAYER_CNT > limit.max_layer_cnt {
      return Err(CompressError::TooManyLayer);
    }
    Ok(ChainDecoder::new(
      self.codec.decoder(limit)?,
      self.next.decoder(limit)?,
    ))
  }
}

/// Identity encoder used as a stack terminator.
#[derive(Clone, Copy, Debug, Default)]
pub struct PassEncoder;

impl StreamEncoder for PassEncoder {
  fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<(), CompressError> {
    dst.extend_from_slice(src);
    Ok(())
  }

  fn flush(&mut self, _dst: &mut Vec<u8>) -> Result<(), CompressError> {
    Ok(())
  }

  fn finish(&mut self, _dst: &mut Vec<u8>) -> Result<(), CompressError> {
    Ok(())
  }

  fn reset(&mut self) {}
}

/// Identity decoder used as a stack terminator.
#[derive(Clone, Copy, Debug)]
pub struct PassDecoder {
  out_cnt: usize,
  limit: DecodeLimit,
}

impl PassDecoder {
  /// Builds the decoder with `limit`.
  #[must_use]
  pub const fn new(limit: DecodeLimit) -> Self {
    Self { out_cnt: 0, limit }
  }
}

impl StreamDecoder for PassDecoder {
  fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<DecodeStep, CompressError> {
    let out_cnt = self.out_cnt.saturating_add(src.len());
    if out_cnt > self.limit.max_output_byte {
      return Err(CompressError::OutputLimitExceeded);
    }
    self.out_cnt = out_cnt;
    dst.extend_from_slice(src);
    Ok(DecodeStep::NeedInput)
  }

  fn finish(&mut self, _dst: &mut Vec<u8>) -> Result<(), CompressError> {
    Ok(())
  }

  fn reset(&mut self, limit: DecodeLimit) {
    self.out_cnt = 0;
    self.limit = limit;
  }
}

/// Encoder for a chain: `cur` first, then `next`.
pub struct ChainEncoder<A: StreamEncoder, B: StreamEncoder> {
  cur: A,
  next: B,
  buf: Vec<u8>,
}

impl<A: StreamEncoder, B: StreamEncoder> ChainEncoder<A, B> {
  fn new(cur: A, next: B) -> Self {
    Self {
      cur,
      next,
      buf: Vec::new(),
    }
  }
}

impl<A: StreamEncoder, B: StreamEncoder> StreamEncoder for ChainEncoder<A, B> {
  fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<(), CompressError> {
    self.buf.clear();
    self.cur.push(src, &mut self.buf)?;
    self.next.push(&self.buf, dst)
  }

  fn flush(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    self.buf.clear();
    self.cur.flush(&mut self.buf)?;
    self.next.push(&self.buf, dst)?;
    self.next.flush(dst)
  }

  fn finish(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    self.buf.clear();
    self.cur.finish(&mut self.buf)?;
    self.next.push(&self.buf, dst)?;
    self.next.finish(dst)
  }

  fn reset(&mut self) {
    self.cur.reset();
    self.next.reset();
    self.buf.clear();
  }
}

/// Decoder for a chain: `inner` first, then `outer`.
pub struct ChainDecoder<A: StreamDecoder, B: StreamDecoder> {
  outer: A,
  inner: B,
  buf: Vec<u8>,
}

impl<A: StreamDecoder, B: StreamDecoder> ChainDecoder<A, B> {
  fn new(outer: A, inner: B) -> Self {
    Self {
      outer,
      inner,
      buf: Vec::new(),
    }
  }
}

impl<A: StreamDecoder, B: StreamDecoder> StreamDecoder for ChainDecoder<A, B> {
  fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<DecodeStep, CompressError> {
    self.buf.clear();
    self.inner.push(src, &mut self.buf)?;
    self.outer.push(&self.buf, dst)
  }

  fn finish(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    self.buf.clear();
    self.inner.finish(&mut self.buf)?;
    self.outer.push(&self.buf, dst)?;
    self.outer.finish(dst)
  }

  fn reset(&mut self, limit: DecodeLimit) {
    self.inner.reset(limit);
    self.outer.reset(limit);
    self.buf.clear();
  }
}
