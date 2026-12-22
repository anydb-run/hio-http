//! Brotli codecs backed by `brotli`.
//!
//! Brotli's window is bounded by RFC 7932 at 16 MiB (lgwin 24), not by the
//! RFC 9659 zstd rule. Encoders default to a 1 MiB buffer window and a 64 KiB
//! connection stream window; `lgwin` may be raised to 22.

use alloc::{boxed::Box, vec, vec::Vec};

use brotli::{
  Allocator, BrotliDecompressStream, BrotliResult, BrotliState, CustomWrite, HuffmanCode,
  SliceWrapper, SliceWrapperMut,
  enc::{
    backward_references::hash_to_binary_tree::ZopfliNode,
    cluster::HistogramPair,
    combined_alloc::CombiningAllocator,
    command::Command,
    entropy_encode::HuffmanTree,
    histogram::{ContextType, HistogramCommand, HistogramDistance, HistogramLiteral},
    interface::StaticCommand,
    pdf::PDF,
    s16,
    util::floatX,
    v8,
    writer::CompressorWriterCustomIo,
  },
};

use crate::{
  codec::{Codec, DecodeLimit, DecodeStep, OneShotEncoder, StreamDecoder, StreamEncoder},
  error::CompressError,
};

/// Default Brotli quality.
pub const HTTP_BR_DEFAULT_QUALITY: u32 = 4;
/// Largest Brotli quality.
pub const HTTP_BR_MAX_QUALITY: u32 = 11;
/// Window log for caller-buffered responses.
pub const HTTP_BR_BUF_LGWIN: u32 = 20;
/// Window log for long-lived connection streams.
pub const HTTP_BR_STREAM_LGWIN: u32 = 16;
/// Largest window log this crate configures.
pub const HTTP_BR_MAX_LGWIN: u32 = 22;
/// Smallest window log Brotli defines.
const MIN_LGWIN: u32 = 10;
/// Scratch buffer used to drive the backend's slice API.
const BUF_BYTE: usize = 16 * 1024;

/// Brotli encoder configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BrCfg {
  quality: u32,
  lgwin: u32,
}

impl BrCfg {
  /// The default quality and buffer window.
  #[must_use]
  pub const fn new() -> Self {
    Self {
      quality: HTTP_BR_DEFAULT_QUALITY,
      lgwin: HTTP_BR_BUF_LGWIN,
    }
  }

  /// Sets the quality.
  ///
  /// # Errors
  ///
  /// [`CompressError::InvalidCfg`] above [`HTTP_BR_MAX_QUALITY`].
  pub const fn with_quality(self, quality: u32) -> Result<Self, CompressError> {
    if quality > HTTP_BR_MAX_QUALITY {
      return Err(CompressError::InvalidCfg);
    }
    Ok(Self { quality, ..self })
  }

  /// Sets the window log.
  ///
  /// # Errors
  ///
  /// [`CompressError::InvalidCfg`] outside `10..=22`.
  pub const fn with_lgwin(self, lgwin: u32) -> Result<Self, CompressError> {
    if lgwin < MIN_LGWIN || lgwin > HTTP_BR_MAX_LGWIN {
      return Err(CompressError::InvalidCfg);
    }
    Ok(Self { lgwin, ..self })
  }

  /// The quality.
  #[must_use]
  pub const fn quality(self) -> u32 {
    self.quality
  }

  /// The window log used by the one-shot encoder.
  #[must_use]
  pub const fn lgwin(self) -> u32 {
    self.lgwin
  }

  /// The window log used by the streaming encoder, capped for connections.
  #[must_use]
  pub const fn stream_lgwin(self) -> u32 {
    if self.lgwin < HTTP_BR_STREAM_LGWIN {
      self.lgwin
    } else {
      HTTP_BR_STREAM_LGWIN
    }
  }
}

impl Default for BrCfg {
  fn default() -> Self {
    Self::new()
  }
}

/// Brotli codec family.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BrCodec {
  /// Encoder settings.
  pub cfg: BrCfg,
}

impl BrCodec {
  /// Builds a codec with `cfg`.
  #[must_use]
  pub const fn new(cfg: BrCfg) -> Self {
    Self { cfg }
  }
}

impl Codec for BrCodec {
  type OneShot = BrOneShot;
  type Stream = BrStream;
  type Decoder = BrDecoder;

  fn one_shot(&self) -> Result<Self::OneShot, CompressError> {
    Ok(BrOneShot { cfg: self.cfg })
  }

  fn stream(&self) -> Result<Self::Stream, CompressError> {
    Ok(BrStream {
      cfg: self.cfg,
      writer: Some(new_writer(self.cfg, self.cfg.stream_lgwin())),
    })
  }

  fn decoder(&self, limit: DecodeLimit) -> Result<Self::Decoder, CompressError> {
    Ok(BrDecoder::new(limit))
  }
}

/// A boxed slice used as one allocator cell.
struct HeapCell<T>(Box<[T]>);

impl<T> Default for HeapCell<T> {
  fn default() -> Self {
    Self(Vec::new().into_boxed_slice())
  }
}

impl<T> SliceWrapper<T> for HeapCell<T> {
  fn slice(&self) -> &[T] {
    &self.0
  }
}

impl<T> SliceWrapperMut<T> for HeapCell<T> {
  fn slice_mut(&mut self) -> &mut [T] {
    &mut self.0
  }
}

impl<T: Clone> HeapCell<T> {
  fn filled(value: T, len: usize) -> Self {
    Self(vec![value; len].into_boxed_slice())
  }
}

/// Allocator that fills each cell with a clone of one value.
struct HeapAlloc<T: Clone> {
  value: T,
}

impl<T: Clone> HeapAlloc<T> {
  fn new(value: T) -> Self {
    Self { value }
  }
}

impl<T: Clone + Default> Default for HeapAlloc<T> {
  fn default() -> Self {
    Self::new(T::default())
  }
}

impl<T: Clone> Allocator<T> for HeapAlloc<T> {
  type AllocatedMemory = HeapCell<T>;

  fn alloc_cell(&mut self, len: usize) -> Self::AllocatedMemory {
    HeapCell::filled(self.value.clone(), len)
  }

  fn free_cell(&mut self, _data: Self::AllocatedMemory) {}
}

/// The eighteen allocators the Brotli encoder requires.
type BrEncoderAlloc = CombiningAllocator<
  HeapAlloc<u8>,
  HeapAlloc<u16>,
  HeapAlloc<i32>,
  HeapAlloc<u32>,
  HeapAlloc<u64>,
  HeapAlloc<Command>,
  HeapAlloc<floatX>,
  HeapAlloc<v8>,
  HeapAlloc<s16>,
  HeapAlloc<PDF>,
  HeapAlloc<StaticCommand>,
  HeapAlloc<HistogramLiteral>,
  HeapAlloc<HistogramCommand>,
  HeapAlloc<HistogramDistance>,
  HeapAlloc<HistogramPair>,
  HeapAlloc<ContextType>,
  HeapAlloc<HuffmanTree>,
  HeapAlloc<ZopfliNode>,
>;

/// One sink that collects compressed bytes in a vector.
struct VecSink(Vec<u8>);

impl CustomWrite<CompressError> for VecSink {
  fn write(&mut self, data: &[u8]) -> Result<usize, CompressError> {
    self.0.extend_from_slice(data);
    Ok(data.len())
  }

  fn flush(&mut self) -> Result<(), CompressError> {
    Ok(())
  }
}

/// The writer type driving the Brotli encoder.
type BrWriter = CompressorWriterCustomIo<CompressError, VecSink, HeapCell<u8>, BrEncoderAlloc>;

/// Builds a writer with `lgwin`.
fn new_writer(cfg: BrCfg, lgwin: u32) -> BrWriter {
  CompressorWriterCustomIo::new(
    VecSink(Vec::new()),
    HeapCell::filled(0, BUF_BYTE),
    BrEncoderAlloc::default(),
    CompressError::Backend,
    CompressError::Backend,
    cfg.quality,
    lgwin,
  )
}

/// Writes all of `src` through the encoder.
fn write_all(writer: &mut BrWriter, src: &[u8]) -> Result<(), CompressError> {
  let mut rest = src;
  while !rest.is_empty() {
    let written = writer.write(rest)?;
    if written == 0 {
      return Err(CompressError::Backend);
    }
    rest = &rest[written..];
  }
  Ok(())
}

/// Moves the encoder's collected bytes into `dst`.
fn drain(writer: &mut BrWriter, dst: &mut Vec<u8>) {
  let sink = writer.get_mut();
  dst.extend_from_slice(&sink.0);
  sink.0.clear();
}

/// One-shot Brotli encoder.
#[derive(Clone, Copy, Debug)]
pub struct BrOneShot {
  cfg: BrCfg,
}

impl OneShotEncoder for BrOneShot {
  fn compress_into(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<(), CompressError> {
    let mut writer = new_writer(self.cfg, self.cfg.lgwin);
    write_all(&mut writer, src)?;
    let sink = writer.finish()?;
    dst.extend_from_slice(&sink.0);
    Ok(())
  }
}

/// Streaming Brotli encoder.
pub struct BrStream {
  cfg: BrCfg,
  writer: Option<BrWriter>,
}

impl StreamEncoder for BrStream {
  fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<(), CompressError> {
    let writer = self.writer.as_mut().ok_or(CompressError::Backend)?;
    write_all(writer, src)?;
    drain(writer, dst);
    Ok(())
  }

  fn flush(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    let writer = self.writer.as_mut().ok_or(CompressError::Backend)?;
    writer.flush()?;
    drain(writer, dst);
    Ok(())
  }

  fn finish(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    let writer = self.writer.take().ok_or(CompressError::Backend)?;
    let sink = writer.finish()?;
    dst.extend_from_slice(&sink.0);
    Ok(())
  }

  fn reset(&mut self) {
    self.writer = Some(new_writer(self.cfg, self.cfg.stream_lgwin()));
  }
}

/// The decoder state type.
type BrState = BrotliState<HeapAlloc<u8>, HeapAlloc<u32>, HeapAlloc<HuffmanCode>>;

/// Builds a fresh decoder state.
fn new_state() -> BrState {
  BrotliState::new(
    HeapAlloc::new(0u8),
    HeapAlloc::new(0u32),
    HeapAlloc::new(HuffmanCode { bits: 2, value: 1 }),
  )
}

/// Streaming Brotli decoder with an output budget.
pub struct BrDecoder {
  state: BrState,
  buf: Vec<u8>,
  out_cnt: usize,
  limit: DecodeLimit,
  done: bool,
}

impl BrDecoder {
  /// Builds a decoder bounded by `limit`.
  #[must_use]
  pub fn new(limit: DecodeLimit) -> Self {
    Self {
      state: new_state(),
      buf: vec![0; BUF_BYTE],
      out_cnt: 0,
      limit,
      done: false,
    }
  }

  /// Appends one backend call's output, enforcing the cumulative budget.
  fn take(&mut self, produced: usize, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    let out_cnt = self.out_cnt.saturating_add(produced);
    if out_cnt > self.limit.max_output_byte {
      return Err(CompressError::OutputLimitExceeded);
    }
    self.out_cnt = out_cnt;
    dst.extend_from_slice(&self.buf[..produced]);
    Ok(())
  }
}

impl StreamDecoder for BrDecoder {
  fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<DecodeStep, CompressError> {
    // RFC 7932 has no concatenated-stream semantics: anything offered after the
    // stream ended is trailing garbage.
    if self.done {
      return if src.is_empty() {
        Ok(DecodeStep::Done)
      } else {
        Err(CompressError::CorruptData)
      };
    }
    let mut rest = src;
    loop {
      let mut avail_in = rest.len();
      let mut in_off = 0;
      let mut avail_out = self.buf.len();
      let mut out_off = 0;
      let mut total_out = 0;
      let result = BrotliDecompressStream(
        &mut avail_in,
        &mut in_off,
        rest,
        &mut avail_out,
        &mut out_off,
        &mut self.buf,
        &mut total_out,
        &mut self.state,
      );
      let consumed = rest.len() - avail_in;
      rest = &rest[consumed..];
      self.take(out_off, dst)?;
      match result {
        BrotliResult::ResultSuccess => {
          if !rest.is_empty() {
            return Err(CompressError::CorruptData);
          }
          self.done = true;
          return Ok(DecodeStep::Done);
        }
        BrotliResult::NeedsMoreInput => {
          if rest.is_empty() {
            return Ok(DecodeStep::NeedInput);
          }
          if consumed == 0 && out_off == 0 {
            return Err(CompressError::CorruptData);
          }
        }
        BrotliResult::NeedsMoreOutput => {}
        BrotliResult::ResultFailure => return Err(CompressError::CorruptData),
      }
    }
  }

  fn finish(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    if self.done {
      return Ok(());
    }
    loop {
      let mut avail_in = 0;
      let mut in_off = 0;
      let mut avail_out = self.buf.len();
      let mut out_off = 0;
      let mut total_out = 0;
      let result = BrotliDecompressStream(
        &mut avail_in,
        &mut in_off,
        &[],
        &mut avail_out,
        &mut out_off,
        &mut self.buf,
        &mut total_out,
        &mut self.state,
      );
      self.take(out_off, dst)?;
      match result {
        BrotliResult::ResultSuccess => {
          self.done = true;
          return Ok(());
        }
        BrotliResult::NeedsMoreOutput => {}
        BrotliResult::NeedsMoreInput | BrotliResult::ResultFailure => {
          return Err(CompressError::CorruptData);
        }
      }
    }
  }

  fn reset(&mut self, limit: DecodeLimit) {
    self.state = new_state();
    self.buf.fill(0);
    self.out_cnt = 0;
    self.limit = limit;
    self.done = false;
  }
}
