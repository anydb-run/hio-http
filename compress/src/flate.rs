//! Shared `flate2` mechanics for RFC 1952 gzip and RFC 1950 zlib deflate.

use alloc::{vec, vec::Vec};

use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};

use crate::{
  codec::{DecodeLimit, DecodeStep},
  error::CompressError,
};

/// Minimum spare capacity reserved on `dst` before each direct `compress_vec` call.
const FLATE_RESERVE_BYTE: usize = 4 * 1024;
/// Scratch buffer used by the decoder's slice API.
const FLATE_DEC_BUF_BYTE: usize = 16 * 1024;
/// Deflate's maximum window: 32 KiB.
const WINDOW_BITS: u8 = 15;

/// Constructs a compressor for gzip (`GZIP = true`) or zlib (`GZIP = false`).
pub(crate) fn make_compressor<const GZIP: bool>(level: u32) -> Compress {
  let compression = Compression::new(level);
  if GZIP {
    Compress::new_gzip(compression, WINDOW_BITS)
  } else {
    Compress::new(compression, true)
  }
}

/// Constructs a decompressor for gzip (`GZIP = true`) or zlib (`GZIP = false`).
pub(crate) fn make_decompressor<const GZIP: bool>() -> Decompress {
  if GZIP {
    Decompress::new_gzip(WINDOW_BITS)
  } else {
    Decompress::new(true)
  }
}

/// Runs a one-shot compression directly into `dst`'s spare capacity.
pub(crate) fn compress_finish<const GZIP: bool>(
  level: u32,
  src: &[u8],
  dst: &mut Vec<u8>,
) -> Result<(), CompressError> {
  let mut enc = make_compressor::<GZIP>(level);
  let mut rest = src;
  let initial_reserve = (src.len() / 2).clamp(256, 16 * 1024);
  if dst.capacity() - dst.len() < initial_reserve {
    dst.reserve(initial_reserve);
  }
  loop {
    let before_in = enc.total_in();
    let before_out = enc.total_out();
    let status = enc
      .compress_vec(rest, dst, FlushCompress::Finish)
      .map_err(|_| CompressError::Backend)?;
    let consumed = (enc.total_in() - before_in) as usize;
    let produced = (enc.total_out() - before_out) as usize;
    rest = &rest[consumed..];
    if status == Status::StreamEnd {
      return Ok(());
    }
    if consumed == 0 && produced == 0 {
      if dst.capacity() - dst.len() < FLATE_RESERVE_BYTE {
        dst.reserve(FLATE_RESERVE_BYTE);
        continue;
      }
      return Err(CompressError::Backend);
    }
    dst.reserve(FLATE_RESERVE_BYTE);
  }
}

/// Zero-scratch streaming encoder over `flate2::Compress`.
#[derive(Debug)]
pub(crate) struct FlateStream {
  enc: Compress,
}

impl FlateStream {
  /// Wraps a configured `Compress` instance.
  pub(crate) fn new<const GZIP: bool>(level: u32) -> Self {
    Self {
      enc: make_compressor::<GZIP>(level),
    }
  }

  /// Pushes `src` directly into `dst`'s spare capacity.
  pub(crate) fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<(), CompressError> {
    let mut rest = src;
    while !rest.is_empty() {
      if dst.capacity() - dst.len() < 256 {
        dst.reserve(FLATE_RESERVE_BYTE);
      }
      let before_in = self.enc.total_in();
      let before_out = self.enc.total_out();
      self
        .enc
        .compress_vec(rest, dst, FlushCompress::None)
        .map_err(|_| CompressError::Backend)?;
      let consumed = (self.enc.total_in() - before_in) as usize;
      let produced = (self.enc.total_out() - before_out) as usize;
      rest = &rest[consumed..];
      if consumed == 0 && produced == 0 {
        return Err(CompressError::Backend);
      }
    }
    Ok(())
  }

  /// Flushes buffered input with sync flush.
  pub(crate) fn flush(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    loop {
      if dst.capacity() - dst.len() < 256 {
        dst.reserve(FLATE_RESERVE_BYTE);
      }
      let before = self.enc.total_out();
      self
        .enc
        .compress_vec(&[], dst, FlushCompress::Sync)
        .map_err(|_| CompressError::Backend)?;
      if self.enc.total_out() == before {
        return Ok(());
      }
    }
  }

  /// Finishes the compressed stream and appends the trailer.
  pub(crate) fn finish(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    loop {
      if dst.capacity() - dst.len() < 256 {
        dst.reserve(FLATE_RESERVE_BYTE);
      }
      let before = self.enc.total_out();
      let status = self
        .enc
        .compress_vec(&[], dst, FlushCompress::Finish)
        .map_err(|_| CompressError::Backend)?;
      let produced = (self.enc.total_out() - before) as usize;
      if status == Status::StreamEnd {
        return Ok(());
      }
      if produced == 0 {
        return Err(CompressError::Backend);
      }
    }
  }

  /// Resets the compressor for a new frame.
  pub(crate) fn reset(&mut self) {
    self.enc.reset();
  }
}

/// Shared streaming decoder state over `flate2::Decompress`.
#[derive(Debug)]
pub(crate) struct FlateDecoder<const GZIP: bool> {
  dec: Decompress,
  buf: Vec<u8>,
  out_cnt: usize,
  limit: DecodeLimit,
  done: bool,
}

impl<const GZIP: bool> FlateDecoder<GZIP> {
  /// Builds a decoder bounded by `limit`.
  pub(crate) fn new(limit: DecodeLimit) -> Self {
    Self {
      dec: make_decompressor::<GZIP>(),
      buf: vec![0; FLATE_DEC_BUF_BYTE],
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

  /// Feeds compressed bytes into the decoder.
  pub(crate) fn push(
    &mut self,
    src: &[u8],
    dst: &mut Vec<u8>,
  ) -> Result<DecodeStep, CompressError> {
    if self.done {
      if src.is_empty() {
        return Ok(DecodeStep::Done);
      }
      if !GZIP {
        return Err(CompressError::CorruptData);
      }
      // Prepare the gzip decoder directly for the concatenated member.
      self.done = false;
      self.dec.reset(true);
    }
    let mut rest = src;
    loop {
      // For gzip, a member boundary may split across chunks: the backend reports
      // `StreamEnd` with nothing consumed, and the rest starts the next member.
      let before_in = self.dec.total_in();
      let before_out = self.dec.total_out();
      let status = self
        .dec
        .decompress(rest, &mut self.buf, FlushDecompress::None)
        .map_err(|_| CompressError::CorruptData)?;
      let consumed = (self.dec.total_in() - before_in) as usize;
      let produced = (self.dec.total_out() - before_out) as usize;
      rest = &rest[consumed..];
      self.take(produced, dst)?;
      match status {
        Status::StreamEnd => {
          if rest.is_empty() {
            self.done = true;
            return Ok(DecodeStep::Done);
          }
          if !GZIP {
            return Err(CompressError::CorruptData);
          }
          // Another member follows: clear the completion flag so a truncated
          // member still fails in `finish`.
          self.done = false;
          self.dec.reset(true);
        }
        Status::Ok => {
          if consumed == 0 && produced == 0 {
            return Ok(DecodeStep::NeedInput);
          }
        }
        Status::BufError => {
          if rest.is_empty() {
            return Ok(DecodeStep::NeedInput);
          }
          if consumed == 0 && produced == 0 {
            return Err(CompressError::CorruptData);
          }
        }
      }
    }
  }

  /// Flushes remaining decoded output and validates stream termination.
  pub(crate) fn finish(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    if self.done {
      return Ok(());
    }
    loop {
      let before_out = self.dec.total_out();
      let status = self
        .dec
        .decompress(&[], &mut self.buf, FlushDecompress::Finish)
        .map_err(|_| CompressError::CorruptData)?;
      let produced = (self.dec.total_out() - before_out) as usize;
      self.take(produced, dst)?;
      match status {
        Status::StreamEnd => {
          self.done = true;
          return Ok(());
        }
        Status::Ok if produced != 0 => {}
        Status::Ok | Status::BufError => return Err(CompressError::CorruptData),
      }
    }
  }

  /// Resets the decoder in place with a new output budget.
  pub(crate) fn reset(&mut self, limit: DecodeLimit) {
    self.dec.reset(true);
    self.out_cnt = 0;
    self.limit = limit;
    self.done = false;
  }
}
