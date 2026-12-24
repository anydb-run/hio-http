//! Shared content-coding policy for the HTTP/1.1, HTTP/2 and HTTP/3 writers.
//!
//! One decision table answers whether a response may be compressed and one
//! thread-local pool reuses the encoders, so the three protocols differ only in
//! how they frame the produced bytes. Streaming responses drain the channel
//! after every chunk and sync-flush, so a small chunk reaches the peer instead
//! of waiting inside a codec block.
//!
//! Request bodies use the same crate in reverse: a bounded, layered decoder
//! keeps an untrusted `Content-Encoding` from expanding past `max_body_len`.

use core::{
  cell::RefCell,
  mem::{ManuallyDrop, take},
  ops::{Deref, DerefMut},
};
use std::borrow::Cow;

use hio_buf::{LocalBuf, LocalBufMut};
use hio_compress::{
  BuiltinCodec, BuiltinDecoder, BuiltinOneShot, BuiltinStream, CompressError, DecodeLimit,
  Encoding, OneShotEncoder, StreamDecoder, StreamEncoder, br::BrCfg, gzip::GzipCfg,
  negotiate::negotiate_iter, parse_content_encoding_field_li, zstd::ZstdCfg,
};
use hio_sync::{TryRecvError, mpsc::Receiver};

use crate::{
  h1::RequestHead,
  http::{HeaderLi, StatusCode},
};

/// Largest number of nested request codings this server accepts.
const MAX_REQ_LAYER_CNT: u8 = 2;

/// Largest decoder sliding window, in bytes.
const MAX_WINDOW_BYTE: usize = 8 * 1024 * 1024;

/// Response compression tuning.
///
/// The type stays `Copy` so it can be embedded in [`crate::SrvCfg`]; the
/// preference list is a static slice rather than a `Vec`.
#[derive(Clone, Copy, Debug)]
pub struct CompressCfg {
  /// Whether response compression and request decompression are active.
  pub enabled: bool,
  /// Bodies shorter than this stay uncompressed.
  pub min_len: usize,
  /// Input bytes one streaming flush accumulates before it emits.
  pub stream_batch_max: usize,
  /// Whether a request body with `Content-Encoding` is decoded.
  pub req_decompress: bool,
  /// Server preference order, best first.
  pub pref_li: &'static [Encoding],
  /// Zstandard encoder settings.
  pub zstd: ZstdCfg,
  /// Brotli encoder settings.
  pub br: BrCfg,
  /// gzip encoder settings.
  pub gzip: GzipCfg,
}

impl CompressCfg {
  /// Defaults: zstd over br over gzip, 512-byte threshold, 32 KiB batches.
  #[inline]
  pub const fn new() -> Self {
    Self {
      enabled: true,
      min_len: 512,
      stream_batch_max: 32 * 1024,
      req_decompress: true,
      pref_li: hio_compress::DEFAULT_PREF_LI,
      zstd: ZstdCfg::new(),
      br: BrCfg::new(),
      gzip: GzipCfg::new(),
    }
  }

  /// Configuration that leaves every response and request untouched.
  #[inline]
  pub const fn disabled() -> Self {
    Self::new().with_enabled(false)
  }

  /// Sets the master switch.
  #[inline]
  pub const fn with_enabled(mut self, enabled: bool) -> Self {
    self.enabled = enabled;
    self
  }

  /// Sets the minimum body length that is worth compressing.
  #[inline]
  pub const fn with_min_len(mut self, len: usize) -> Self {
    self.min_len = len;
    self
  }

  /// Sets the streaming flush threshold.
  #[inline]
  pub const fn with_stream_batch_max(mut self, len: usize) -> Self {
    self.stream_batch_max = len;
    self
  }

  /// Sets whether request bodies are decoded.
  #[inline]
  pub const fn with_req_decompress(mut self, enabled: bool) -> Self {
    self.req_decompress = enabled;
    self
  }

  /// Replaces the server preference order.
  #[inline]
  pub const fn with_pref_li(mut self, pref_li: &'static [Encoding]) -> Self {
    self.pref_li = pref_li;
    self
  }

  /// Replaces the Zstandard encoder settings.
  #[inline]
  pub const fn with_zstd(mut self, cfg: ZstdCfg) -> Self {
    self.zstd = cfg;
    self
  }

  /// Replaces the Brotli encoder settings.
  #[inline]
  pub const fn with_br(mut self, cfg: BrCfg) -> Self {
    self.br = cfg;
    self
  }

  /// Replaces the gzip encoder settings.
  #[inline]
  pub const fn with_gzip(mut self, cfg: GzipCfg) -> Self {
    self.gzip = cfg;
    self
  }
}

impl Default for CompressCfg {
  #[inline]
  fn default() -> Self {
    Self::new()
  }
}

/// Per-request compression inputs: the configuration and the negotiated coding.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RespCompress {
  /// Server configuration.
  pub(crate) cfg: CompressCfg,
  /// Coding the request accepted, or `None` for identity.
  pub(crate) accept: Option<Encoding>,
  /// Whether the handler opted out of compression.
  pub(crate) no_compress: bool,
}

impl RespCompress {
  /// Negotiates the coding for `head`.
  pub(crate) fn for_head(head: &RequestHead, cfg: CompressCfg) -> Self {
    Self {
      cfg,
      accept: accept_encoding(head, cfg),
      no_compress: false,
    }
  }

  /// Applies the response-level opt-out.
  #[inline]
  pub(crate) const fn with_no_compress(mut self, no_compress: bool) -> Self {
    self.no_compress = no_compress;
    self
  }
}

impl Default for RespCompress {
  /// Compression disabled, the identity configuration.
  ///
  /// A trait default rather than an inherent constructor: the feature-off
  /// fallback, the H2/H3 error paths that answer without a handler and the unit
  /// tests all need it, and no configuration needs a dead-code exemption for it.
  fn default() -> Self {
    Self {
      cfg: CompressCfg::new().with_enabled(false),
      accept: None,
      no_compress: false,
    }
  }
}

/// Picks the request's accepted coding from the server preference list.
fn accept_encoding(head: &RequestHead, cfg: CompressCfg) -> Option<Encoding> {
  if !cfg.enabled {
    return None;
  }
  let chosen = negotiate_iter(
    head.header_all("accept-encoding").map(str::as_bytes),
    cfg.pref_li,
  )?;
  chosen.is_compress().then_some(chosen)
}

/// Decides whether the response body may use `encoding`.
///
/// The helper returns the coding to encode with, or `None` to leave the body
/// untouched. It owns `Vary: Accept-Encoding` for the negotiated path: the
/// field is added as soon as the response enters content negotiation, that is
/// when it is compressible and not known to be below the size threshold. From
/// that point the selected representation depends on the request field even
/// when the request named no supported coding or the body later stays plain
/// because the coded form is not smaller. A response that never negotiates
/// (disabled, no builtin coding, ineligible, below the threshold) carries no
/// `Vary`, so unrelated responses keep their headers untouched.
pub(crate) fn plan_response(
  status: StatusCode,
  is_head: bool,
  header_li: &mut HeaderLi,
  comp: RespCompress,
  body_len: Option<usize>,
) -> Option<Encoding> {
  let cfg = comp.cfg;
  if !cfg.enabled || cfg.pref_li.is_empty() {
    return None;
  }
  // A body known to be below the threshold is never encoded, so it must not
  // pollute a shared cache key with `Vary` either.
  if body_len.is_some_and(|len| len < cfg.min_len) {
    return None;
  }
  if !response_eligible(status, is_head, header_li, comp.no_compress) {
    return None;
  }
  vary_accept_encoding(header_li);
  comp.accept
}

/// Whether this response may carry a content coding at all.
///
/// The helper applies the skip table of RFC 9110 and mutates nothing, so a
/// route layer can ask the same question for a custom codec before encoding.
pub(crate) fn response_eligible(
  status: StatusCode,
  is_head: bool,
  header_li: &mut HeaderLi,
  no_compress: bool,
) -> bool {
  !(is_head || status.is_bodyless() || status.as_u16() == 206 || no_compress)
    && !has_field(header_li, "content-encoding")
    && !has_field(header_li, "content-range")
    && !cache_control_no_transform(header_li)
    && !content_type_skip(header_li)
}

/// Adds the `Content-Encoding` field and weakens a strong `ETag`.
///
/// A coded representation always varies on `Accept-Encoding`, so the `Vary`
/// field is ensured here too: [`plan_response`] adds it for the shared
/// pipeline, and a route layer that encodes a custom stack calls this directly.
/// [`vary_accept_encoding`] is idempotent, so a planned response never ends up
/// with a duplicate field.
pub(crate) fn mark_encoded(header_li: &mut HeaderLi, encoding: Encoding) {
  vary_accept_encoding(header_li);
  header_li.push((
    Cow::Borrowed("content-encoding"),
    Cow::Borrowed(encoding.as_token()),
  ));
  for (name, val) in header_li.iter_mut() {
    if name.eq_ignore_ascii_case("etag") && !val.starts_with("W/") {
      *val = Cow::Owned(format!("W/{val}"));
    }
  }
}

/// Compresses one complete body, or returns the original in `Err`.
///
/// A compressed form that is not smaller is discarded, so a handler that
/// already compressed its payload never grows it.
pub(crate) fn encode_buf(
  raw: LocalBuf,
  encoding: Encoding,
  cfg: CompressCfg,
) -> Result<LocalBuf, LocalBuf> {
  let Some(key) = codec(encoding, cfg) else {
    return Err(raw);
  };
  let Some(mut encoder) = take_one_shot(key) else {
    return Err(raw);
  };
  let mut out = Vec::with_capacity(raw.len());
  let res = encoder.compress_into(raw.as_slice(), &mut out);
  // A failed encoder may hold a half-written frame and has no reset, so it is
  // dropped instead of being handed to a later response.
  if res.is_ok() {
    put_one_shot(key, encoder);
  }
  if res.is_err() || out.len() >= raw.len() {
    return Err(raw);
  }
  Ok(LocalBuf::from_vec(out))
}

/// Merges buffered stream chunks into one body.
pub(crate) fn concat_li(chunk_li: &[LocalBuf]) -> LocalBuf {
  let total: usize = chunk_li.iter().map(LocalBuf::len).sum();
  let mut out = LocalBufMut::with_cap(total);
  for chunk in chunk_li {
    out.put_slice(chunk.as_slice());
  }
  out.freeze()
}

/// Compresses one complete body under the response policy.
///
/// Returns the original body when no coding applies, when the backend fails or
/// when the coded form is not smaller. [`plan_response`] has already added
/// `Vary` for any response that entered negotiation, so a body that stays plain
/// still varies on `Accept-Encoding`.
pub(crate) fn compress_body(
  status: StatusCode,
  is_head: bool,
  header_li: &mut HeaderLi,
  raw: LocalBuf,
  comp: RespCompress,
) -> LocalBuf {
  let Some(encoding) = plan_response(status, is_head, header_li, comp, Some(raw.len())) else {
    return raw;
  };
  match encode_buf(raw, encoding, comp.cfg) {
    Ok(compressed) => {
      mark_encoded(header_li, encoding);
      compressed
    }
    Err(original) => original,
  }
}

/// Builds the streaming encoder for a response, or `None` for identity.
///
/// The coding field is added here, before the head is encoded, so a caller can
/// only obtain a coder together with the field that announces it.
pub(crate) fn stream_coder(
  status: StatusCode,
  is_head: bool,
  header_li: &mut HeaderLi,
  comp: RespCompress,
) -> Option<StreamCoder> {
  let encoding = plan_response(status, is_head, header_li, comp, None)?;
  let coder = StreamCoder::new(encoding, comp.cfg)?;
  mark_encoded(header_li, encoding);
  Some(coder)
}

/// Streaming encoder that batches input and exposes explicit flush points.
pub(crate) struct StreamCoder {
  /// Encoder returned to the pool on drop.
  enc: StreamGuard,
  /// Bytes the backend produced but did not flush yet.
  out: Vec<u8>,
  /// Input bytes accumulated since the last flush.
  in_cnt: usize,
  /// Input bytes one flush accumulates.
  batch_max: usize,
}

impl StreamCoder {
  /// Builds a streaming encoder for `encoding`.
  pub(crate) fn new(encoding: Encoding, cfg: CompressCfg) -> Option<Self> {
    let key = codec(encoding, cfg)?;
    let stream = take_stream(key)?;
    Some(Self {
      enc: StreamGuard {
        stream: ManuallyDrop::new(stream),
        key,
      },
      out: Vec::new(),
      in_cnt: 0,
      batch_max: cfg.stream_batch_max.max(1),
    })
  }

  /// Feeds one chunk to the backend.
  pub(crate) fn push(&mut self, data: &[u8]) -> Result<(), CompressError> {
    self.enc.push(data, &mut self.out)?;
    self.in_cnt += data.len();
    Ok(())
  }

  /// Feeds every chunk the channel already holds until the batch is full.
  ///
  /// Returns whether the threshold was reached, so the caller can flush now
  /// instead of waiting for the next `recv`.
  pub(crate) fn drain_ready(&mut self, rx: &mut Receiver<LocalBuf>) -> Result<bool, CompressError> {
    loop {
      // A chunk that already filled the batch must not pull another one, so a
      // flush never lags a chunk behind.
      if self.batch_full() {
        return Ok(true);
      }
      match rx.try_recv() {
        Ok(next) => {
          if !next.is_empty() {
            self.push(next.as_slice())?;
          }
        }
        Err(TryRecvError::Empty | TryRecvError::Closed) => return Ok(false),
      }
    }
  }

  /// Whether the batch threshold was reached.
  #[inline]
  pub(crate) fn batch_full(&self) -> bool {
    self.in_cnt >= self.batch_max
  }

  /// Sync-flushes and returns the bytes ready for the wire.
  pub(crate) fn flush(&mut self) -> Result<Option<LocalBuf>, CompressError> {
    self.enc.flush(&mut self.out)?;
    self.in_cnt = 0;
    Ok(take_out(&mut self.out))
  }

  /// Ends the frame and returns the trailer bytes.
  pub(crate) fn finish(&mut self) -> Result<LocalBuf, CompressError> {
    self.enc.finish(&mut self.out)?;
    Ok(take_out(&mut self.out).unwrap_or_default())
  }
}

/// Takes the produced bytes out of `out`.
fn take_out(out: &mut Vec<u8>) -> Option<LocalBuf> {
  if out.is_empty() {
    None
  } else {
    Some(LocalBuf::from_vec(take(out)))
  }
}

/// Owns a pooled streaming encoder and returns it on drop.
struct StreamGuard {
  /// Encoder returned to the pool on drop.
  stream: ManuallyDrop<BuiltinStream>,
  /// Codec the encoder implements, the pool key.
  key: BuiltinCodec,
}

impl Deref for StreamGuard {
  type Target = BuiltinStream;

  #[inline]
  fn deref(&self) -> &Self::Target {
    &self.stream
  }
}

impl DerefMut for StreamGuard {
  #[inline]
  fn deref_mut(&mut self) -> &mut Self::Target {
    &mut self.stream
  }
}

impl Drop for StreamGuard {
  fn drop(&mut self) {
    // SAFETY: `Drop` runs at most once and `self.stream` is never read again.
    let mut stream = unsafe { ManuallyDrop::take(&mut self.stream) };
    StreamEncoder::reset(&mut stream);
    put_stream(self.key, stream);
  }
}

/// Builds the codec selection for `encoding`.
fn codec(encoding: Encoding, cfg: CompressCfg) -> Option<BuiltinCodec> {
  Some(match encoding {
    Encoding::Zstd => BuiltinCodec::Zstd(cfg.zstd),
    Encoding::Br => BuiltinCodec::Br(cfg.br),
    Encoding::Gzip => BuiltinCodec::Gzip(cfg.gzip),
    Encoding::Identity | Encoding::Custom(_) => return None,
  })
}

/// Largest number of encoders cached in one thread-local list.
///
/// A burst can exceed this, but keeping more than a handful per core only pins
/// backend buffers on an idle thread.
const POOL_CAP: usize = 16;

/// Thread-local encoder pool.
///
/// Instances are keyed by [`BuiltinCodec`], which embeds the per-route settings,
/// so two routes that differ only in level or window never share an encoder.
struct Pool {
  /// Reusable one-shot encoders.
  one_shot: Vec<(BuiltinCodec, BuiltinOneShot)>,
  /// Reusable streaming encoders.
  stream: Vec<(BuiltinCodec, BuiltinStream)>,
}

impl Pool {
  /// Empty pool.
  const fn new() -> Self {
    Self {
      one_shot: Vec::new(),
      stream: Vec::new(),
    }
  }
}

thread_local! {
  /// Per-thread encoders; no lock and no cross-core sharing.
  static POOL: RefCell<Pool> = const { RefCell::new(Pool::new()) };
}

/// Takes the encoder cached under `key` out of `slot`.
fn pool_take<T>(slot: &mut Vec<(BuiltinCodec, T)>, key: BuiltinCodec) -> Option<T> {
  let idx = slot.iter().position(|(cached, _)| *cached == key)?;
  Some(slot.swap_remove(idx).1)
}

/// Caches `encoder` under `key` unless `slot` already holds [`POOL_CAP`].
fn pool_put<T>(slot: &mut Vec<(BuiltinCodec, T)>, key: BuiltinCodec, encoder: T) {
  if slot.len() < POOL_CAP {
    slot.push((key, encoder));
  }
}

/// Takes a one-shot encoder for `key` from the pool or builds one.
fn take_one_shot(key: BuiltinCodec) -> Option<BuiltinOneShot> {
  POOL
    .with(|pool| {
      let mut pool = pool.borrow_mut();
      pool_take(&mut pool.one_shot, key)
    })
    .or_else(|| key.one_shot().ok())
}

/// Returns a one-shot encoder to the pool unless it is full.
fn put_one_shot(key: BuiltinCodec, encoder: BuiltinOneShot) {
  POOL.with(|pool| {
    let mut pool = pool.borrow_mut();
    pool_put(&mut pool.one_shot, key, encoder);
  });
}

/// Takes a streaming encoder for `key` from the pool or builds one.
fn take_stream(key: BuiltinCodec) -> Option<BuiltinStream> {
  POOL
    .with(|pool| {
      let mut pool = pool.borrow_mut();
      pool_take(&mut pool.stream, key)
    })
    .or_else(|| key.stream().ok())
}

/// Returns a streaming encoder to the pool unless it is full.
fn put_stream(key: BuiltinCodec, encoder: BuiltinStream) {
  POOL.with(|pool| {
    let mut pool = pool.borrow_mut();
    pool_put(&mut pool.stream, key, encoder);
  });
}

/// Whether the head already carries `name`.
fn has_field(header_li: &HeaderLi, name: &str) -> bool {
  header_li
    .iter()
    .any(|(field, _)| field.eq_ignore_ascii_case(name))
}

/// Whether `Cache-Control` contains the `no-transform` directive.
fn cache_control_no_transform(header_li: &HeaderLi) -> bool {
  header_li.iter().any(|(name, val)| {
    name.eq_ignore_ascii_case("cache-control")
      && val
        .split(',')
        .any(|elem| elem.trim().eq_ignore_ascii_case("no-transform"))
  })
}

/// Media-type prefixes whose payload is already compressed or opaque.
const SKIP_PREFIX_LI: [&str; 4] = ["image/", "audio/", "video/", "font/"];

/// Exact media types whose payload is already compressed or opaque.
const SKIP_MIME_LI: [&str; 5] = [
  "application/zip",
  "application/gzip",
  "application/x-gzip",
  "application/zstd",
  "application/pdf",
];

/// Whether `hay` starts with `prefix`, ignoring ASCII case.
///
/// Compares bytes rather than `str` prefixes so a non-ASCII media type cannot
/// split a character boundary.
#[inline]
fn starts_with_ignore_ascii_case(hay: &str, prefix: &str) -> bool {
  hay
    .as_bytes()
    .get(..prefix.len())
    .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
}

/// Whether the declared media type is already compressed or otherwise opaque.
fn content_type_skip(header_li: &HeaderLi) -> bool {
  let Some((_, val)) = header_li
    .iter()
    .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
  else {
    // An absent type is compressible, matching RFC 9110 treatment of an
    // unknown representation.
    return false;
  };
  let mime = val.split(';').next().unwrap_or("").trim();
  // SVG is text and compresses well even though it is an image type.
  if mime.eq_ignore_ascii_case("image/svg+xml") {
    return false;
  }
  SKIP_PREFIX_LI
    .iter()
    .any(|prefix| starts_with_ignore_ascii_case(mime, prefix))
    || SKIP_MIME_LI
      .iter()
      .any(|skip| mime.eq_ignore_ascii_case(skip))
}

/// Ensures the head varies on `Accept-Encoding`, merging an existing field.
pub(crate) fn vary_accept_encoding(header_li: &mut HeaderLi) {
  for (name, val) in header_li.iter_mut() {
    if !name.eq_ignore_ascii_case("vary") {
      continue;
    }
    if val.split(',').any(|elem| {
      let elem = elem.trim();
      elem == "*" || elem.eq_ignore_ascii_case("accept-encoding")
    }) {
      return;
    }
    *val = Cow::Owned(format!("{}, accept-encoding", val.as_ref()));
    return;
  }
  header_li.push((Cow::Borrowed("vary"), Cow::Borrowed("accept-encoding")));
}

/// Why a request body could not be decoded.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DecompressErr {
  /// A coding is unknown, malformed or nested too deeply.
  Unsupported,
  /// The decoded body would pass `max_body_len`.
  TooLarge,
  /// The compressed frame is truncated or corrupt.
  Corrupt,
}

impl DecompressErr {
  /// Status code the server answers this failure with.
  pub(crate) fn status(self) -> StatusCode {
    match self {
      Self::Unsupported => StatusCode::UNSUPPORTED_MEDIA_TYPE,
      Self::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
      Self::Corrupt => StatusCode::BAD_REQUEST,
    }
  }
}

/// Decodes a request body according to its `Content-Encoding` field list.
///
/// Layers are applied in reverse order, `identity` costs nothing, and a body
/// that expands past `max_body_len` stops at the limit instead of being fully
/// materialised. `raw` is returned untouched when decoding is disabled or the
/// field list is empty/identity.
pub(crate) fn decompress_request_body(
  head: &RequestHead,
  raw: LocalBuf,
  cfg: CompressCfg,
  max_body_len: usize,
) -> Result<LocalBuf, DecompressErr> {
  if !cfg.enabled || !cfg.req_decompress {
    return Ok(raw);
  }
  // The wire limit is `MAX_REQ_LAYER_CNT` codings, so the list fits on the
  // stack; the parser itself rejects a list past the remaining capacity.
  let mut coding_li = [Encoding::Identity; MAX_REQ_LAYER_CNT as usize];
  let cnt = parse_content_encoding_field_li(
    head.header_all("content-encoding").map(str::as_bytes),
    &mut coding_li,
  )
  .map_err(|_| DecompressErr::Unsupported)?;
  if cnt == 0 {
    return Ok(raw);
  }
  let limit = DecodeLimit::new()
    .with_max_window_byte(MAX_WINDOW_BYTE)
    .with_max_output_byte(max_body_len)
    .with_max_layer_cnt(MAX_REQ_LAYER_CNT);
  let mut body = raw;
  for encoding in coding_li[..cnt].iter().rev() {
    if *encoding == Encoding::Identity {
      continue;
    }
    body = decode_one(body, *encoding, cfg, limit)?;
  }
  Ok(body)
}

/// Decodes one coding layer with `limit`.
fn decode_one(
  raw: LocalBuf,
  encoding: Encoding,
  cfg: CompressCfg,
  limit: DecodeLimit,
) -> Result<LocalBuf, DecompressErr> {
  let codec = codec(encoding, cfg).ok_or(DecompressErr::Unsupported)?;
  let mut decoder: BuiltinDecoder = codec.decoder(limit).map_err(map_decode_err)?;
  let mut out = Vec::with_capacity(raw.len().min(limit.max_output_byte));
  decoder
    .push(raw.as_slice(), &mut out)
    .map_err(map_decode_err)?;
  decoder.finish(&mut out).map_err(map_decode_err)?;
  Ok(LocalBuf::from_vec(out))
}

/// Maps a decoder failure onto the HTTP status class.
fn map_decode_err(err: CompressError) -> DecompressErr {
  match err {
    CompressError::OutputLimitExceeded => DecompressErr::TooLarge,
    CompressError::UnsupportedEncoding
    | CompressError::InvalidCoding
    | CompressError::TooManyLayer
    | CompressError::InvalidCfg => DecompressErr::Unsupported,
    _ => DecompressErr::Corrupt,
  }
}

#[cfg(test)]
#[path = "../tests/unit/compress.rs"]
mod tests;
