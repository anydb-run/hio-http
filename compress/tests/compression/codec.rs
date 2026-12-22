//! Static codec-stack composition.

use hio_compress::{CodecStack, DecodeLimit, NoCodec, PassDecoder, StreamDecoder, StreamEncoder};

#[test]
fn empty_stack_is_identity_and_bounded() {
  let mut enc = NoCodec.encoder().unwrap();
  let mut coded = Vec::new();
  enc.push(b"abc", &mut coded).unwrap();
  enc.flush(&mut coded).unwrap();
  enc.finish(&mut coded).unwrap();
  assert_eq!(coded, b"abc");

  let mut dec = NoCodec.decoder(DecodeLimit::new()).unwrap();
  let mut plain = Vec::new();
  dec.push(&coded, &mut plain).unwrap();
  dec.finish(&mut plain).unwrap();
  assert_eq!(plain, b"abc");
}

#[test]
fn pass_decoder_enforces_output_limit() {
  let limit = DecodeLimit::new().with_max_output_byte(2);
  let mut dec = PassDecoder::new(limit);
  let mut out = Vec::new();
  assert!(dec.push(b"abc", &mut out).is_err());
}

#[cfg(all(feature = "zstd", feature = "gzip"))]
#[test]
fn chain_applies_layers_in_order_and_reverses_on_decode() {
  use hio_compress::{CodecChain, gzip::GzipCodec, zstd::ZstdCodec};

  let stack = CodecChain::new(
    ZstdCodec::default(),
    CodecChain::new(GzipCodec::default(), NoCodec),
  );
  let mut enc = stack.encoder().unwrap();
  let payload = b"stacked layers travel together".repeat(20);
  let mut coded = Vec::new();
  enc.push(&payload, &mut coded).unwrap();
  enc.finish(&mut coded).unwrap();

  let mut dec = stack.decoder(DecodeLimit::new()).unwrap();
  let mut plain = Vec::new();
  dec.push(&coded, &mut plain).unwrap();
  dec.finish(&mut plain).unwrap();
  assert_eq!(plain, payload);
}

#[cfg(all(feature = "zstd", feature = "gzip"))]
#[test]
fn layer_limit_rejects_a_deeper_stack() {
  use hio_compress::{CodecChain, CompressError, gzip::GzipCodec, zstd::ZstdCodec};

  let stack = CodecChain::new(
    ZstdCodec::default(),
    CodecChain::new(GzipCodec::default(), NoCodec),
  );
  let limit = DecodeLimit::new().with_max_layer_cnt(1);
  assert!(matches!(
    stack.decoder(limit),
    Err(CompressError::TooManyLayer)
  ));
}
