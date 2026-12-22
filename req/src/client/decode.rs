//! Response content-decoding chain.
//!
//! The chain is selected once from `Content-Encoding` and then driven by the
//! body path. A response carries at most two codings, so the state is a plain
//! enum of one or two concrete decoders: no `dyn`, no per-chunk dispatch table.

use std::vec::Vec;

use hio_compress::{
  BuiltinCodec, BuiltinDecoder, CompressError, DecodeLimit, Encoding, StreamDecoder,
  parse_content_encoding_field_li,
};

use super::response::HeadView;
use crate::error::{ReqError, Result};

/// Incremental decoder for one response body.
pub(super) struct RespDecoder {
  /// Decoder shape.
  kind: Kind,
  /// Intermediate plaintext between two layers.
  mid: Vec<u8>,
}

/// Concrete decoder shape for zero, one or two codings.
enum Kind {
  /// No coding, or only `identity`.
  Identity,
  /// One coding.
  One(BuiltinDecoder),
  /// Two codings: `inner` is decoded first, then `outer`.
  Two {
    /// Coding applied first by the peer and decoded last.
    outer: BuiltinDecoder,
    /// Coding applied last by the peer and decoded first.
    inner: BuiltinDecoder,
  },
}

impl RespDecoder {
  /// Builds the chain declared by `head` under `limit`.
  ///
  /// # Errors
  ///
  /// [`ReqError::Decompress`] with [`CompressError::UnsupportedEncoding`] for a
  /// coding this build cannot decode, or the decoder's own configuration error.
  pub(super) fn new(head: &HeadView, limit: DecodeLimit) -> Result<Self> {
    // The wire limit is two codings, so the whole chain fits on the stack. The
    // remaining slice length is the layer cap, so a field past it fails with
    // `TooManyLayer` instead of needing a separate count check.
    let mut coding_li = [Encoding::Identity; 2];
    let cap = usize::from(limit.max_layer_cnt).min(coding_li.len());
    let cnt = parse_content_encoding_field_li(
      head.header_all("content-encoding").map(str::as_bytes),
      &mut coding_li[..cap],
    )
    .map_err(ReqError::Decompress)?;
    if cnt == 0 {
      return Ok(Self::identity());
    }
    // One pass builds the chain, so the state can never hold a gap: `Kind::One`
    // already carries the coding the peer applied first.
    let mut kind = Kind::Identity;
    for coding in coding_li[..cnt].iter().copied() {
      if coding == Encoding::Identity {
        continue;
      }
      let codec = BuiltinCodec::for_encoding(coding)
        .ok_or(ReqError::Decompress(CompressError::UnsupportedEncoding))?;
      let dec = codec.decoder(limit).map_err(ReqError::Decompress)?;
      kind = match kind {
        Kind::Identity => Kind::One(dec),
        // The earlier coding was applied by the peer first, so it is decoded
        // last and stays the outer layer.
        Kind::One(outer) => Kind::Two { outer, inner: dec },
        // `cap` bounds the chain to two codings, so this arm is unreachable;
        // it keeps the state machine total rather than panicking.
        Kind::Two { .. } => return Err(ReqError::Decompress(CompressError::TooManyLayer)),
      };
    }
    Ok(Self {
      kind,
      mid: Vec::new(),
    })
  }

  /// The pass-through decoder.
  const fn identity() -> Self {
    Self {
      kind: Kind::Identity,
      mid: Vec::new(),
    }
  }

  /// Whether the body passes through unchanged.
  pub(super) const fn is_identity(&self) -> bool {
    matches!(self.kind, Kind::Identity)
  }

  /// Decodes `src` and appends plaintext to `dst`.
  ///
  /// # Errors
  ///
  /// [`ReqError::Decompress`] for corrupt input or an exceeded limit.
  pub(super) fn push(&mut self, src: &[u8], dst: &mut Vec<u8>) -> Result<()> {
    let Self { kind, mid } = self;
    match kind {
      Kind::Identity => dst.extend_from_slice(src),
      Kind::One(dec) => {
        dec.push(src, dst).map_err(ReqError::Decompress)?;
      }
      Kind::Two { outer, inner } => {
        mid.clear();
        inner.push(src, mid).map_err(ReqError::Decompress)?;
        if !mid.is_empty() {
          outer.push(mid, dst).map_err(ReqError::Decompress)?;
        }
      }
    }
    Ok(())
  }

  /// Confirms the compressed input ended and appends any pending plaintext.
  ///
  /// # Errors
  ///
  /// [`ReqError::Decompress`] for a truncated stream or a limit breach in the
  /// final block.
  pub(super) fn finish(&mut self, dst: &mut Vec<u8>) -> Result<()> {
    let Self { kind, mid } = self;
    match kind {
      Kind::Identity => {}
      Kind::One(dec) => dec.finish(dst).map_err(ReqError::Decompress)?,
      Kind::Two { outer, inner } => {
        mid.clear();
        inner.finish(mid).map_err(ReqError::Decompress)?;
        if !mid.is_empty() {
          outer.push(mid, dst).map_err(ReqError::Decompress)?;
        }
        outer.finish(dst).map_err(ReqError::Decompress)?;
      }
    }
    Ok(())
  }
}

/// Decoder plus the scratch buffer and end state of one response.
pub(super) struct DecodeState {
  /// Selected chain.
  pub(super) decoder: RespDecoder,
  /// Plaintext produced by the last call.
  pub(super) buf: Vec<u8>,
  /// Whether `finish` already succeeded.
  pub(super) finished: bool,
}

impl DecodeState {
  /// Builds the state declared by `head`.
  ///
  /// # Errors
  ///
  /// As [`RespDecoder::new`].
  pub(super) fn new(head: &HeadView, limit: DecodeLimit) -> Result<Self> {
    Ok(Self {
      decoder: RespDecoder::new(head, limit)?,
      buf: Vec::new(),
      finished: false,
    })
  }

  /// The pass-through state.
  pub(super) const fn identity() -> Self {
    Self {
      decoder: RespDecoder::identity(),
      buf: Vec::new(),
      finished: false,
    }
  }

  /// Whether the body passes through unchanged.
  pub(super) const fn is_identity(&self) -> bool {
    self.decoder.is_identity()
  }
}
