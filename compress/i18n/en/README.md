[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Simplified Chinese](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

The HTTP content coding contract shared by hio clients and servers.

This package handles only three things that every HTTP endpoint needs but that a pure wire-protocol package should not carry: RFC 9110 coding tokens, an `Accept-Encoding` negotiator, and `dyn`-free codec traits with Zstandard, Brotli, and gzip implementations. It sits above the pure grammar package and below `hio_srv` and `hio_req`, so code that only parses field slices is not forced to pull in frame codecs or a runtime.

## Core Features

- `Encoding` represents `identity`, `zstd`, `br`, `gzip`, and arbitrary `Custom(&'static str)` tokens. Equality for custom tokens follows case-insensitive HTTP token comparison, but they never compare equal to built-in variants.
- `parse_content_encoding_buf` parses a `Content-Encoding` list into a caller-owned buffer in a single pass (the buffer can live on the stack, with zero allocation), rejecting non-token input, unknown codings, and layer counts that exceed the remaining capacity; `parse_content_encoding_li` is the equivalent entry point that appends to a `Vec`.
- `negotiate_accept_encoding` implements RFC 9110 §12.5.3, with all state on the stack. Exact coding entries override `*`, `q=0` explicitly rejects a coding, invalid `q` values cause that entry to be skipped, and ties are broken by the server's `pref_li` order; `*` only assigns a weight, and the result is always an element of the preference list.
- `Codec`, `OneShotEncoder`, `StreamEncoder`, and `StreamDecoder` all use static dispatch. `CodecChain` composes arbitrary layers with `NoCodec` as the terminator, with no `Box<dyn ...>` required.
- `DecodeLimit` bounds the sliding window, cumulative output, and nesting depth before untrusted bytes enter a codec.
- Zstandard uses `mzstd`, explicitly sets `window_log <= 23` (the 8 MiB limit in RFC 9659, enforced by Chrome 123+ and Firefox 126+), and drives synchronous flushes with `ZSTD_e_flush`.
- Brotli uses `brotli`, with a quality range of `0..=11` and `lgwin <= 22`; gzip and RFC 1950 zlib (`deflate`) share the pure Rust `zlib-rs` backend of `flate2`, encoding and decoding write directly into the target capacity to avoid extra copies, where gzip supports multiple members and all members share the same output budget.
- `default-features = false` does not link any compression backend. `zstd` and `br` can be built without `std`; `gzip` and `deflate` imply `std`, because `flate2` has no `no_std` mode.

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

## API

- Coding tokens: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (which merges each repeated field value into the same buffer in order).
- Negotiation: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`. If a field iterator is already available, pass the byte slices for each line directly to `hio_compress::negotiate::negotiate_iter` in the order they are received, without collecting them into an array first.
- Codec traits: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Static composition: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Limits: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Built-in algorithms (by feature flag): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (requires enabling the `deflate` feature; not included in the default negotiation list).
- Errors: `CompressError`.
