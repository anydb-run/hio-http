[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![简体中文](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

HTTP content coding contract shared by the hio client and server.

The crate owns three pieces that every HTTP endpoint needs and no wire-protocol package should carry: the RFC 9110 coding token, an `Accept-Encoding` negotiator, and zero-`dyn` codec traits with Zstandard, Brotli and gzip implementations. It sits above pure grammar crates and below `hio_srv` and `hio_req`, so neither a frame codec nor the runtime is pulled into a slice that only parses headers.

- [Features](#features)
- [Usage](#usage)
- [Interface](#interface)

## Features

- `Encoding` names `identity`, `zstd`, `br`, `gzip` and any `Custom(&'static str)` token. Equality compares custom tokens case-insensitively and never equates a custom token with a built-in variant.
- `parse_content_encoding_li` reads a `Content-Encoding` list in one pass, rejects non-tokens, unknown codings and a layer count above the caller's cap.
- `negotiate_accept_encoding` implements RFC 9110 §12.5.3 with stack-only state. An explicit coding overrides `*`, `q=0` rejects, malformed `q` values are skipped, and equal weights fall back to the server's preference order. `*` only assigns a weight and always resolves to an element of the preference list.
- `Codec`, `OneShotEncoder`, `StreamEncoder` and `StreamDecoder` dispatch statically. `CodecChain` composes any number of layers over a `NoCodec` terminator without `Box<dyn ...>`.
- `DecodeLimit` bounds the sliding window, total output and nesting depth before untrusted bytes reach a codec.
- Zstandard uses `mzstd`, writes an explicit `window_log <= 23` (RFC 9659's 8 MiB cap enforced by Chrome 123+ and Firefox 126+), and drives sync flush with `ZSTD_e_flush`.
- Brotli uses `brotli` with quality `0..=11` and `lgwin <= 22`; gzip uses `flate2` with the pure-Rust `zlib-rs` engine, accepts concatenated members and accumulates their output against one budget.
- `default-features = false` links no compression backend. `zstd` and `br` build without `std`; `gzip` implies `std` because `flate2` has no `no_std` mode.

## Usage

```rust
use hio_compress::{
  BuiltinCodec, Codec, DecodeLimit, DEFAULT_PREF_LI, Encoding, OneShotEncoder,
  StreamDecoder, negotiate_accept_encoding,
};

let chosen = negotiate_accept_encoding(&[b"gzip, br, zstd"], DEFAULT_PREF_LI)
  .unwrap_or(Encoding::Identity);
assert_eq!(chosen, Encoding::Zstd);

let codec = BuiltinCodec::for_encoding(chosen).unwrap();
let mut enc = codec.one_shot().unwrap();
let mut coded = Vec::new();
enc.compress_into(b"hello", &mut coded).unwrap();

let mut dec = codec.decoder(DecodeLimit::new()).unwrap();
let mut plain = Vec::new();
dec.push(&coded, &mut plain).unwrap();
dec.finish(&mut plain).unwrap();
assert_eq!(plain, b"hello");
```

## Interface

- Coding tokens: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf` (caller-owned buffer, no heap) and `parse_content_encoding_li` (appends to a `Vec`) and `parse_content_encoding_field_li` (merges every repeated field into one buffer).
- Negotiation: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Codec traits: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Static composition: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Limits: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Built-ins (feature gated): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec}`.
- Errors: `CompressError`.
