//! Built-in codec dispatch without dynamic dispatch.
//!
//! [`BuiltinCodec`] selects one enabled algorithm per request; its encoder and
//! decoder enums then match once per call and stay monomorphized behind the
//! trait methods. Disabled algorithms have no variant, so a single-feature
//! build compiles the same code with the other arms removed.

use alloc::{boxed::Box, vec::Vec};
use core::str;

use str::from_utf8;

#[cfg(feature = "br")]
use crate::br::{BrCfg, BrCodec, BrDecoder, BrOneShot, BrStream};
#[cfg(feature = "gzip")]
use crate::gzip::{GzipCfg, GzipCodec, GzipDecoder, GzipOneShot, GzipStream};
#[cfg(feature = "zstd")]
use crate::zstd::{ZstdCfg, ZstdCodec, ZstdDecoder, ZstdOneShot, ZstdStream};
use crate::{
  codec::{Codec, DecodeLimit, DecodeStep, OneShotEncoder, StreamDecoder, StreamEncoder},
  encoding::Encoding,
  error::CompressError,
};

/// Server preference order of the algorithms compiled into this build.
pub const DEFAULT_PREF_LI: &[Encoding] = &[
  #[cfg(feature = "zstd")]
  Encoding::Zstd,
  #[cfg(feature = "br")]
  Encoding::Br,
  #[cfg(feature = "gzip")]
  Encoding::Gzip,
];

/// The `Accept-Encoding` value advertising every codec compiled into this
/// build, in [`DEFAULT_PREF_LI`] order, or `""` when none is compiled in.
///
/// The value is a compile-time fold of the preference list, so the advertised
/// set cannot drift from the decoders the build actually has: adding an
/// algorithm appends one table row instead of doubling a `match` over every
/// enabled subset of codecs.
#[must_use]
pub fn default_accept_encoding() -> &'static str {
  // `join_pref_li` writes only ASCII token bytes and the `", "` separator, so
  // the conversion cannot fail; the empty fallback keeps the signature total.
  from_utf8(&ACCEPT_LIST.0[..ACCEPT_LIST.1]).unwrap_or_default()
}

/// Widest token list this build can advertise, in bytes.
///
/// `"zstd, br, gzip"` is the widest supported ordering, so a stack array holds
/// every feature combination without a heap allocation.
const ACCEPT_LIST_MAX: usize = 16;

/// Folds `pref_li` into a comma-and-space separated ASCII token list.
///
/// A join over an ordered list is linear in the number of codings, while a
/// `match` over enabled features enumerates their power set; the fold keeps the
/// cost proportional to the algorithm count instead of exponential in it.
const fn join_pref_li(pref_li: &[Encoding]) -> Option<([u8; ACCEPT_LIST_MAX], usize)> {
  let mut buf = [0u8; ACCEPT_LIST_MAX];
  let mut len = 0usize;
  let mut idx = 0usize;
  while idx < pref_li.len() {
    let sep = if idx != 0 { 2 } else { 0 };
    let token = pref_li[idx].as_token().as_bytes();
    if len + sep + token.len() > ACCEPT_LIST_MAX {
      return None;
    }
    if sep != 0 {
      buf[len] = b',';
      buf[len + 1] = b' ';
      len += 2;
    }
    let mut byte = 0usize;
    while byte < token.len() {
      if !token[byte].is_ascii() {
        return None;
      }
      buf[len] = token[byte];
      len += 1;
      byte += 1;
    }
    idx += 1;
  }
  Some((buf, len))
}

/// Compile-time guarantee that `DEFAULT_PREF_LI` fits [`ACCEPT_LIST_MAX`] and
/// consists strictly of ASCII token bytes.
const _: [(); 1] = [(); join_pref_li(DEFAULT_PREF_LI).is_some() as usize];

/// Extracts the validated token list from [`join_pref_li`] in `const` context.
const fn accept_list_const() -> ([u8; ACCEPT_LIST_MAX], usize) {
  match join_pref_li(DEFAULT_PREF_LI) {
    Some(pair) => pair,
    None => ([0u8; ACCEPT_LIST_MAX], 0),
  }
}

/// Token list folded from [`DEFAULT_PREF_LI`] at compile time.
///
/// A `static` rather than a `const` because slicing a constant array is not yet
/// const-stable; the bytes still come from the compile-time fold.
static ACCEPT_LIST: ([u8; ACCEPT_LIST_MAX], usize) = accept_list_const();

/// One enabled content coding and its settings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuiltinCodec {
  /// Zstandard.
  #[cfg(feature = "zstd")]
  Zstd(ZstdCfg),
  /// Brotli.
  #[cfg(feature = "br")]
  Br(BrCfg),
  /// gzip.
  #[cfg(feature = "gzip")]
  Gzip(GzipCfg),
}

impl BuiltinCodec {
  /// Builds the matching one-shot encoder.
  ///
  /// # Errors
  ///
  /// A backend configuration failure.
  pub fn one_shot(self) -> Result<BuiltinOneShot, CompressError> {
    match self {
      #[cfg(feature = "zstd")]
      Self::Zstd(cfg) => Ok(BuiltinOneShot::Zstd(Box::new(
        ZstdCodec::new(cfg).one_shot()?,
      ))),
      #[cfg(feature = "br")]
      Self::Br(cfg) => Ok(BuiltinOneShot::Br(Box::new(BrCodec::new(cfg).one_shot()?))),
      #[cfg(feature = "gzip")]
      Self::Gzip(cfg) => Ok(BuiltinOneShot::Gzip(Box::new(
        GzipCodec::new(cfg).one_shot()?,
      ))),
    }
  }

  /// Builds the matching streaming encoder.
  ///
  /// # Errors
  ///
  /// A backend configuration failure.
  pub fn stream(self) -> Result<BuiltinStream, CompressError> {
    match self {
      #[cfg(feature = "zstd")]
      Self::Zstd(cfg) => Ok(BuiltinStream::Zstd(Box::new(ZstdCodec::new(cfg).stream()?))),
      #[cfg(feature = "br")]
      Self::Br(cfg) => Ok(BuiltinStream::Br(Box::new(BrCodec::new(cfg).stream()?))),
      #[cfg(feature = "gzip")]
      Self::Gzip(cfg) => Ok(BuiltinStream::Gzip(Box::new(GzipCodec::new(cfg).stream()?))),
    }
  }

  /// Builds the matching decoder.
  ///
  /// # Errors
  ///
  /// [`CompressError::WindowTooLarge`] or a backend configuration failure.
  pub fn decoder(self, limit: DecodeLimit) -> Result<BuiltinDecoder, CompressError> {
    match self {
      #[cfg(feature = "zstd")]
      Self::Zstd(cfg) => Ok(BuiltinDecoder::Zstd(Box::new(
        ZstdCodec::new(cfg).decoder(limit)?,
      ))),
      #[cfg(feature = "br")]
      Self::Br(cfg) => Ok(BuiltinDecoder::Br(Box::new(
        BrCodec::new(cfg).decoder(limit)?,
      ))),
      #[cfg(feature = "gzip")]
      Self::Gzip(cfg) => Ok(BuiltinDecoder::Gzip(Box::new(
        GzipCodec::new(cfg).decoder(limit)?,
      ))),
    }
  }

  /// The default selection and settings for `encoding`.
  #[must_use]
  pub const fn for_encoding(encoding: Encoding) -> Option<Self> {
    match encoding {
      #[cfg(feature = "zstd")]
      Encoding::Zstd => Some(Self::Zstd(ZstdCfg::new())),
      #[cfg(feature = "br")]
      Encoding::Br => Some(Self::Br(BrCfg::new())),
      #[cfg(feature = "gzip")]
      Encoding::Gzip => Some(Self::Gzip(GzipCfg::new())),
      _ => None,
    }
  }
}

/// One-shot encoder over the enabled algorithms.
pub enum BuiltinOneShot {
  /// Zstandard.
  #[cfg(feature = "zstd")]
  Zstd(Box<ZstdOneShot>),
  /// Brotli.
  #[cfg(feature = "br")]
  Br(Box<BrOneShot>),
  /// gzip.
  #[cfg(feature = "gzip")]
  Gzip(Box<GzipOneShot>),
}

impl OneShotEncoder for BuiltinOneShot {
  fn compress_into(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<(), CompressError> {
    match self {
      #[cfg(feature = "zstd")]
      Self::Zstd(enc) => enc.compress_into(src, dst),
      #[cfg(feature = "br")]
      Self::Br(enc) => enc.compress_into(src, dst),
      #[cfg(feature = "gzip")]
      Self::Gzip(enc) => enc.compress_into(src, dst),
    }
  }
}

/// Streaming encoder over the enabled algorithms.
pub enum BuiltinStream {
  /// Zstandard.
  #[cfg(feature = "zstd")]
  Zstd(Box<ZstdStream>),
  /// Brotli.
  #[cfg(feature = "br")]
  Br(Box<BrStream>),
  /// gzip.
  #[cfg(feature = "gzip")]
  Gzip(Box<GzipStream>),
}

impl StreamEncoder for BuiltinStream {
  fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<(), CompressError> {
    match self {
      #[cfg(feature = "zstd")]
      Self::Zstd(enc) => enc.push(src, dst),
      #[cfg(feature = "br")]
      Self::Br(enc) => enc.push(src, dst),
      #[cfg(feature = "gzip")]
      Self::Gzip(enc) => enc.push(src, dst),
    }
  }

  fn flush(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    match self {
      #[cfg(feature = "zstd")]
      Self::Zstd(enc) => enc.flush(dst),
      #[cfg(feature = "br")]
      Self::Br(enc) => enc.flush(dst),
      #[cfg(feature = "gzip")]
      Self::Gzip(enc) => enc.flush(dst),
    }
  }

  fn finish(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    match self {
      #[cfg(feature = "zstd")]
      Self::Zstd(enc) => enc.finish(dst),
      #[cfg(feature = "br")]
      Self::Br(enc) => enc.finish(dst),
      #[cfg(feature = "gzip")]
      Self::Gzip(enc) => enc.finish(dst),
    }
  }

  fn reset(&mut self) {
    match self {
      #[cfg(feature = "zstd")]
      Self::Zstd(enc) => enc.reset(),
      #[cfg(feature = "br")]
      Self::Br(enc) => enc.reset(),
      #[cfg(feature = "gzip")]
      Self::Gzip(enc) => enc.reset(),
    }
  }
}

/// Streaming decoder over the enabled algorithms.
pub enum BuiltinDecoder {
  /// Zstandard.
  #[cfg(feature = "zstd")]
  Zstd(Box<ZstdDecoder>),
  /// Brotli.
  #[cfg(feature = "br")]
  Br(Box<BrDecoder>),
  /// gzip.
  #[cfg(feature = "gzip")]
  Gzip(Box<GzipDecoder>),
}

impl StreamDecoder for BuiltinDecoder {
  fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<DecodeStep, CompressError> {
    match self {
      #[cfg(feature = "zstd")]
      Self::Zstd(dec) => dec.push(src, dst),
      #[cfg(feature = "br")]
      Self::Br(dec) => dec.push(src, dst),
      #[cfg(feature = "gzip")]
      Self::Gzip(dec) => dec.push(src, dst),
    }
  }

  fn finish(&mut self, dst: &mut Vec<u8>) -> Result<(), CompressError> {
    match self {
      #[cfg(feature = "zstd")]
      Self::Zstd(dec) => dec.finish(dst),
      #[cfg(feature = "br")]
      Self::Br(dec) => dec.finish(dst),
      #[cfg(feature = "gzip")]
      Self::Gzip(dec) => dec.finish(dst),
    }
  }

  fn reset(&mut self, limit: DecodeLimit) {
    match self {
      #[cfg(feature = "zstd")]
      Self::Zstd(dec) => dec.reset(limit),
      #[cfg(feature = "br")]
      Self::Br(dec) => dec.reset(limit),
      #[cfg(feature = "gzip")]
      Self::Gzip(dec) => dec.reset(limit),
    }
  }
}
