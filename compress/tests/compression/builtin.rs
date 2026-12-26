//! Built-in codec round trips, sync flush, RFC 9659 window limits and bombs.

// The codecs are third-party Rust implementations whose cost under Miri is
// measured in minutes per payload; the crate's own logic (token parsing,
// negotiation, the trait plumbing) still runs under the interpreter through
// the other test binaries.
#![cfg(all(any(feature = "zstd", feature = "br", feature = "gzip"), not(miri)))]

#[cfg(feature = "br")]
use hio_compress::br::BrCfg;
#[cfg(feature = "gzip")]
use hio_compress::gzip::GzipCfg;
use hio_compress::{
  BuiltinCodec, CompressError, DEFAULT_PREF_LI, DecodeLimit, DecodeStep, OneShotEncoder,
  StreamDecoder, StreamEncoder,
};

fn payload() -> Vec<u8> {
  b"the quick brown fox jumps over the lazy dog ".repeat(64)
}

fn decode_all(
  codec: BuiltinCodec,
  coded: &[u8],
  limit: DecodeLimit,
) -> Result<Vec<u8>, CompressError> {
  let mut dec = codec.decoder(limit)?;
  let mut plain = Vec::new();
  dec.push(coded, &mut plain)?;
  dec.finish(&mut plain)?;
  Ok(plain)
}

#[test]
fn one_shot_round_trip_for_every_enabled_codec() {
  let data = payload();
  for encoding in DEFAULT_PREF_LI {
    let codec = BuiltinCodec::for_encoding(*encoding).unwrap();
    let mut enc = codec.one_shot().unwrap();
    let mut coded = Vec::new();
    enc
      .compress_into(&data, &mut coded)
      .unwrap_or_else(|err| panic!("{encoding}: {err:?}"));
    assert!(!coded.is_empty());
    let plain = decode_all(codec, &coded, DecodeLimit::new()).unwrap();
    assert_eq!(plain, data, "coding {encoding}");
  }
}

#[test]
fn flush_output_decodes_before_finish() {
  for encoding in DEFAULT_PREF_LI {
    let codec = BuiltinCodec::for_encoding(*encoding).unwrap();
    let mut enc = codec.stream().unwrap();
    let mut dec = codec.decoder(DecodeLimit::new()).unwrap();

    let mut coded = Vec::new();
    enc.push(b"hello", &mut coded).unwrap();
    enc.flush(&mut coded).unwrap();
    let mut plain = Vec::new();
    dec
      .push(&coded, &mut plain)
      .unwrap_or_else(|err| panic!("{encoding}: {err:?}"));
    assert_eq!(plain, b"hello", "coding {encoding}");

    coded.clear();
    plain.clear();
    enc.push(b" world", &mut coded).unwrap();
    enc.finish(&mut coded).unwrap();
    dec.push(&coded, &mut plain).unwrap();
    dec.finish(&mut plain).unwrap();
    assert_eq!(plain, b" world", "coding {encoding}");
  }
}

#[test]
fn stream_reset_starts_an_independent_frame() {
  for encoding in DEFAULT_PREF_LI {
    let codec = BuiltinCodec::for_encoding(*encoding).unwrap();
    let mut enc = codec.stream().unwrap();

    let mut first = Vec::new();
    enc.push(b"one", &mut first).unwrap();
    enc.finish(&mut first).unwrap();
    enc.reset();

    let mut second = Vec::new();
    enc.push(b"two", &mut second).unwrap();
    enc.finish(&mut second).unwrap();

    assert_eq!(
      decode_all(codec, &first, DecodeLimit::new()).unwrap(),
      b"one"
    );
    assert_eq!(
      decode_all(codec, &second, DecodeLimit::new()).unwrap(),
      b"two"
    );
  }
}

#[test]
fn decoder_reset_accepts_a_new_limit() {
  let codec =
    BuiltinCodec::for_encoding(*DEFAULT_PREF_LI.first().expect("at least one enabled codec"))
      .unwrap();
  let mut enc = codec.one_shot().unwrap();
  let data = payload();
  let mut coded = Vec::new();
  enc.compress_into(&data, &mut coded).unwrap();

  let mut dec = codec
    .decoder(DecodeLimit::new().with_max_output_byte(4))
    .unwrap();
  let mut out = Vec::new();
  assert_eq!(
    dec.push(&coded, &mut out),
    Err(CompressError::OutputLimitExceeded)
  );

  dec.reset(DecodeLimit::new());
  out.clear();
  dec.push(&coded, &mut out).unwrap();
  dec.finish(&mut out).unwrap();
  assert_eq!(out, data);
}

#[cfg(feature = "zstd")]
#[test]
fn zstd_window_config_is_capped_at_rfc9659() {
  use hio_compress::zstd::{HTTP_ZSTD_MAX_WINDOW_LOG, ZstdCfg};

  assert_eq!(
    ZstdCfg::new().with_window_log(HTTP_ZSTD_MAX_WINDOW_LOG + 1),
    Err(CompressError::WindowTooLarge)
  );
  let cfg = ZstdCfg::new()
    .with_window_log(HTTP_ZSTD_MAX_WINDOW_LOG)
    .unwrap()
    .with_level(22)
    .unwrap();
  assert_eq!(cfg.window_log(), HTTP_ZSTD_MAX_WINDOW_LOG);
  assert!(cfg.stream_window_log() <= HTTP_ZSTD_MAX_WINDOW_LOG);
}

/// Parses the window size from a standard Zstandard frame header.
#[cfg(feature = "zstd")]
fn frame_window(frame: &[u8]) -> u64 {
  assert_eq!(&frame[..4], &[0x28, 0xB5, 0x2F, 0xFD]);
  let descriptor = frame[4];
  let fcs_flag = descriptor >> 6;
  let single = descriptor & 0x20 != 0;
  let dict_flag = descriptor & 0x03;
  let mut idx = 5;
  let window = if single {
    let size = match fcs_flag {
      0 => 1,
      1 => 2,
      2 => 4,
      _ => 8,
    };
    let mut value = 0u64;
    for (shift, byte) in frame[idx..idx + size].iter().enumerate() {
      value |= u64::from(*byte) << (shift * 8);
    }
    if fcs_flag == 1 {
      value += 256;
    }
    value
  } else {
    let wd = frame[idx];
    idx += 1;
    let exp = u64::from(wd >> 3);
    let mantissa = u64::from(wd & 0x07);
    let base = 1u64 << (10 + exp);
    base + (base / 8) * mantissa
  };
  let dict_size = match dict_flag {
    0 => 0,
    1 => 1,
    2 => 2,
    _ => 4,
  };
  idx += dict_size;
  let _ = idx;
  window
}

#[cfg(feature = "zstd")]
#[test]
fn zstd_frames_stay_within_eight_mib() {
  use hio_compress::{
    Codec,
    zstd::{HTTP_ZSTD_MAX_WINDOW_LOG, ZstdCfg, ZstdCodec},
  };

  // More input than the window forces a window descriptor instead of the
  // single-segment shortcut.
  let data = vec![0x5a; 9 * 1024 * 1024];
  let cfg = ZstdCfg::new()
    .with_window_log(HTTP_ZSTD_MAX_WINDOW_LOG)
    .unwrap()
    .with_level(1)
    .unwrap();
  let mut enc = ZstdCodec::new(cfg).one_shot().unwrap();
  let mut coded = Vec::new();
  enc.compress_into(&data, &mut coded).unwrap();
  assert!(frame_window(&coded) <= 8 * 1024 * 1024);
}

#[cfg(feature = "zstd")]
#[test]
fn zstd_rejects_a_frame_declaring_a_larger_window() {
  use hio_compress::{
    Codec,
    zstd::{ZstdCfg, ZstdCodec},
  };

  let data = vec![0x5a; 9 * 1024 * 1024];
  let cfg = ZstdCfg::new().with_window_log(20).unwrap();
  let mut enc = ZstdCodec::new(cfg).one_shot().unwrap();
  let mut coded = Vec::new();
  enc.compress_into(&data, &mut coded).unwrap();

  // No single-segment flag: byte 4 is the descriptor and byte 5 the window.
  assert_eq!(coded[4] & 0x20, 0);
  coded[5] = 14 << 3; // exponent 14 => window log 24
  let mut dec = ZstdCodec::default().decoder(DecodeLimit::new()).unwrap();
  let mut out = Vec::new();
  assert_eq!(
    dec.push(&coded, &mut out),
    Err(CompressError::WindowTooLarge)
  );
}

#[test]
fn output_bomb_is_stopped_for_every_codec() {
  let data = vec![0u8; 1024 * 1024];
  let limit = DecodeLimit::new().with_max_output_byte(4096);
  for encoding in DEFAULT_PREF_LI {
    let codec = BuiltinCodec::for_encoding(*encoding).unwrap();
    let mut enc = codec.one_shot().unwrap();
    let mut coded = Vec::new();
    enc.compress_into(&data, &mut coded).unwrap();
    let mut dec = codec.decoder(limit).unwrap();
    let mut out = Vec::new();
    assert_eq!(
      dec.push(&coded, &mut out),
      Err(CompressError::OutputLimitExceeded),
      "coding {encoding}"
    );
  }
}

#[test]
fn truncated_input_is_corrupt() {
  for encoding in DEFAULT_PREF_LI {
    let codec = BuiltinCodec::for_encoding(*encoding).unwrap();
    let mut enc = codec.one_shot().unwrap();
    let mut coded = Vec::new();
    enc.compress_into(&payload(), &mut coded).unwrap();
    coded.truncate(coded.len() / 2);
    let mut dec = codec.decoder(DecodeLimit::new()).unwrap();
    let mut out = Vec::new();
    let pushed = dec.push(&coded, &mut out);
    // Every outcome is covered: a codec either rejects the cut bytes at once,
    // asks for more input that `finish` must then reject, or reports a
    // completion that a truncated stream can never reach.
    match &pushed {
      Err(_) => {}
      Ok(DecodeStep::NeedInput) => assert!(
        dec.finish(&mut out).is_err(),
        "coding {encoding}: a truncated stream finished cleanly"
      ),
      Ok(DecodeStep::Done) => assert_eq!(
        pushed,
        Ok(DecodeStep::NeedInput),
        "coding {encoding}: a truncated stream must not report completion"
      ),
    }
  }
}

/// The advertised field must parse back into exactly the compiled-in
/// preference list.
///
/// This is the property the old per-subset table encoded by hand: one round
/// trip through the parser covers every feature combination, so the string and
/// the decoders cannot drift apart.
#[test]
fn accept_encoding_round_trips_to_the_preference_list() {
  let value = hio_compress::default_accept_encoding();
  if DEFAULT_PREF_LI.is_empty() {
    assert!(value.is_empty(), "no codec advertises nothing: {value:?}");
    return;
  }
  let mut out = Vec::new();
  hio_compress::parse_content_encoding_li(value.as_bytes(), u8::MAX, &mut out)
    .expect("the advertised list is a valid token list");
  assert_eq!(out, DEFAULT_PREF_LI, "advertised: {value:?}");
  assert!(
    !value.starts_with(',') && !value.ends_with(',') && !value.contains(",,"),
    "no empty element: {value:?}"
  );
}

/// Compresses `data` into one standalone gzip member.
#[cfg(feature = "gzip")]
fn gzip_member(data: &[u8]) -> Vec<u8> {
  let mut enc = BuiltinCodec::Gzip(GzipCfg::new()).one_shot().unwrap();
  let mut coded = Vec::new();
  enc.compress_into(data, &mut coded).unwrap();
  coded
}

/// A member boundary split across chunks keeps decoding the next member and
/// must not report completion before that member ends.
#[cfg(feature = "gzip")]
#[test]
fn gzip_concatenated_members_split_at_boundaries() {
  let one = b"first member ".repeat(64);
  let two = b"second member ".repeat(64);
  let mut dec = BuiltinCodec::Gzip(GzipCfg::new())
    .decoder(DecodeLimit::new())
    .unwrap();

  let mut out = Vec::new();
  assert_eq!(dec.push(&gzip_member(&one), &mut out), Ok(DecodeStep::Done));
  assert_eq!(out, one);
  // The second chunk begins exactly at the next member's header.
  assert_eq!(dec.push(&gzip_member(&two), &mut out), Ok(DecodeStep::Done));
  dec.finish(&mut out).unwrap();
  assert_eq!(out.len(), one.len() + two.len());
  assert_eq!(&out[one.len()..], &two[..]);
}

/// Concatenated members share one cumulative output budget.
#[cfg(feature = "gzip")]
#[test]
fn gzip_members_share_one_output_budget() {
  let one = b"first member ".repeat(64);
  let two = b"second member ".repeat(64);
  let limit = DecodeLimit::new().with_max_output_byte(one.len() + two.len() - 1);
  let mut dec = BuiltinCodec::Gzip(GzipCfg::new()).decoder(limit).unwrap();

  let mut out = Vec::new();
  assert_eq!(dec.push(&gzip_member(&one), &mut out), Ok(DecodeStep::Done));
  assert_eq!(
    dec.push(&gzip_member(&two), &mut out),
    Err(CompressError::OutputLimitExceeded)
  );
}

/// A later member truncated across a chunk boundary must fail `finish` instead
/// of inheriting the previous member's completion flag.
#[cfg(feature = "gzip")]
#[test]
fn gzip_truncated_later_member_fails_finish() {
  let one = b"first member ".repeat(64);
  let two = b"second member ".repeat(64);
  let mut second = gzip_member(&two);
  second.truncate(second.len() / 2);
  let mut dec = BuiltinCodec::Gzip(GzipCfg::new())
    .decoder(DecodeLimit::new())
    .unwrap();

  let mut out = Vec::new();
  assert_eq!(dec.push(&gzip_member(&one), &mut out), Ok(DecodeStep::Done));
  assert_eq!(dec.push(&second, &mut out), Ok(DecodeStep::NeedInput));
  assert_eq!(dec.finish(&mut out), Err(CompressError::CorruptData));
}

/// Compresses `data` into one standalone Brotli stream.
#[cfg(feature = "br")]
fn br_member(data: &[u8]) -> Vec<u8> {
  let mut enc = BuiltinCodec::Br(BrCfg::new()).one_shot().unwrap();
  let mut coded = Vec::new();
  enc.compress_into(data, &mut coded).unwrap();
  coded
}

/// RFC 7932 has no concatenation, so bytes after the stream are garbage even
/// when they arrive in the same chunk.
#[cfg(feature = "br")]
#[test]
fn br_rejects_trailing_bytes_in_one_chunk() {
  let data = payload();
  let mut coded = br_member(&data);
  coded.extend_from_slice(b"junk");
  let mut dec = BuiltinCodec::Br(BrCfg::new())
    .decoder(DecodeLimit::new())
    .unwrap();

  let mut out = Vec::new();
  assert_eq!(dec.push(&coded, &mut out), Err(CompressError::CorruptData));
  assert_eq!(out, data);
}

/// A non-empty chunk after the stream ended is trailing garbage; an empty one
/// still reports completion.
#[cfg(feature = "br")]
#[test]
fn br_rejects_a_chunk_after_the_stream_ended() {
  let data = payload();
  let mut dec = BuiltinCodec::Br(BrCfg::new())
    .decoder(DecodeLimit::new())
    .unwrap();

  let mut out = Vec::new();
  assert_eq!(dec.push(&br_member(&data), &mut out), Ok(DecodeStep::Done));
  assert_eq!(out, data);
  assert_eq!(dec.push(&[], &mut out), Ok(DecodeStep::Done));
  assert_eq!(dec.push(b"!", &mut out), Err(CompressError::CorruptData));
  assert_eq!(dec.finish(&mut out), Ok(()));
}
