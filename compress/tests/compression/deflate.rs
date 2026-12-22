//! RFC 1950 zlib deflate codec round trips, bomb protection and error cases.

#![cfg(all(feature = "deflate", not(miri)))]

use hio_compress::{
  Codec, CompressError, DecodeLimit, DecodeStep, OneShotEncoder, StreamDecoder, StreamEncoder,
  deflate::{
    DeflateCfg, DeflateCodec, DeflateDecoder, DeflateOneShot, HTTP_DEFLATE_DEFAULT_LEVEL,
    HTTP_DEFLATE_MAX_LEVEL,
  },
};

fn decode_all(coded: &[u8], limit: DecodeLimit) -> Result<Vec<u8>, CompressError> {
  let mut dec = DeflateDecoder::new(limit);
  let mut plain = Vec::new();
  dec.push(coded, &mut plain)?;
  dec.finish(&mut plain)?;
  Ok(plain)
}

#[test]
fn one_shot_and_streaming_round_trip() {
  let data = b"the quick brown fox jumps over the lazy dog ".repeat(64);
  assert_eq!(DeflateCfg::new().level(), HTTP_DEFLATE_DEFAULT_LEVEL);
  let cfg = DeflateCfg::new()
    .with_level(HTTP_DEFLATE_MAX_LEVEL)
    .unwrap();
  assert_eq!(cfg.level(), HTTP_DEFLATE_MAX_LEVEL);
  assert!(cfg.with_level(HTTP_DEFLATE_MAX_LEVEL + 1).is_err());

  let mut one_shot = DeflateOneShot::new(cfg);
  let mut coded = Vec::new();
  one_shot.compress_into(&data, &mut coded).unwrap();
  assert_eq!(decode_all(&coded, DecodeLimit::new()).unwrap(), data);

  let codec = DeflateCodec::new(DeflateCfg::new());
  let mut codec_one_shot = codec.one_shot().unwrap();
  let mut codec_coded = Vec::new();
  codec_one_shot
    .compress_into(&data, &mut codec_coded)
    .unwrap();
  assert_eq!(decode_all(&codec_coded, DecodeLimit::new()).unwrap(), data);

  let mut enc = codec.stream().unwrap();
  let mut dec = codec.decoder(DecodeLimit::new()).unwrap();
  let mut chunk = Vec::new();
  enc.push(b"hello ", &mut chunk).unwrap();
  enc.flush(&mut chunk).unwrap();
  let mut plain = Vec::new();
  // Chunked input across small slices advances cleanly before completion.
  for slice in chunk.chunks(3) {
    assert_eq!(dec.push(slice, &mut plain), Ok(DecodeStep::NeedInput));
  }
  assert_eq!(plain, b"hello ");

  chunk.clear();
  enc.push(b"zlib", &mut chunk).unwrap();
  enc.finish(&mut chunk).unwrap();
  let (last, tail) = chunk.split_at(chunk.len() / 2);
  assert_eq!(dec.push(last, &mut plain), Ok(DecodeStep::NeedInput));
  assert_eq!(dec.push(tail, &mut plain), Ok(DecodeStep::Done));
  assert_eq!(dec.push(&[], &mut plain), Ok(DecodeStep::Done));
  assert_eq!(
    dec.push(b"extra", &mut plain),
    Err(CompressError::CorruptData)
  );
  dec.finish(&mut plain).unwrap();
  assert_eq!(plain, b"hello zlib");

  enc.reset();
  dec.reset(DecodeLimit::new());
  chunk.clear();
  plain.clear();
  enc.push(b"fresh", &mut chunk).unwrap();
  enc.finish(&mut chunk).unwrap();
  assert_eq!(dec.push(&chunk, &mut plain), Ok(DecodeStep::Done));
  dec.finish(&mut plain).unwrap();
  assert_eq!(plain, b"fresh");
}

#[test]
fn output_limit_corrupt_and_trailing_bytes_fail() {
  let payload = vec![b'a'; 8192];
  let mut coded = Vec::new();
  DeflateOneShot::new(DeflateCfg::new())
    .compress_into(&payload, &mut coded)
    .unwrap();

  let limit = DecodeLimit::new().with_max_output_byte(payload.len() - 1);
  assert_eq!(
    decode_all(&coded, limit),
    Err(CompressError::OutputLimitExceeded)
  );

  let mut truncated = coded.clone();
  truncated.truncate(truncated.len() / 2);
  assert_eq!(
    decode_all(&truncated, DecodeLimit::new()),
    Err(CompressError::CorruptData)
  );

  let mut trailing = coded.clone();
  trailing.extend_from_slice(b"junk");
  assert_eq!(
    decode_all(&trailing, DecodeLimit::new()),
    Err(CompressError::CorruptData)
  );
}
