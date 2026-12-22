[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ਅੰਗਰੇਜ਼ੀ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![ਸਰਲ ਚੀਨੀ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio ਕਲਾਇੰਟ ਅਤੇ ਸਰਵਰ ਦੋਵਾਂ ਵੱਲੋਂ ਸਾਂਝਾ ਕੀਤਾ ਜਾਣ ਵਾਲਾ HTTP ਸਮੱਗਰੀ-ਐਨਕੋਡਿੰਗ ਸਮਝੌਤਾ।

ਇਹ ਪੈਕੇਜ ਸਿਰਫ਼ ਉਨ੍ਹਾਂ ਤਿੰਨ ਕੰਮਾਂ ਲਈ ਜ਼ਿੰਮੇਵਾਰ ਹੈ ਜਿਨ੍ਹਾਂ ਦੀ ਹਰੇਕ HTTP ਐਂਡਪੁਆਇੰਟ ਨੂੰ ਲੋੜ ਹੁੰਦੀ ਹੈ ਪਰ ਜਿਨ੍ਹਾਂ ਨੂੰ ਸ਼ੁੱਧ ਲਾਈਨ-ਪ੍ਰੋਟੋਕੋਲ ਪੈਕੇਜ ਨੂੰ ਨਹੀਂ ਸੰਭਾਲਣਾ ਚਾਹੀਦਾ: RFC 9110 ਐਨਕੋਡਿੰਗ ਟੋਕਨ, `Accept-Encoding` ਨੇਗੋਸ਼ੀਏਟਰ, ਅਤੇ ਜ਼ੀਰੋ `dyn` ਵਾਲੇ ਐਨਕੋਡਿੰਗ/ਡੀਕੋਡਿੰਗ Trait ਤੇ Zstandard, Brotli ਅਤੇ gzip ਦੇ ਕਾਰਜਾਨਵਯਨ। ਇਹ ਸ਼ੁੱਧ ਵਿਆਕਰਣ ਪੈਕੇਜ ਦੇ ਉੱਪਰ ਅਤੇ `hio_srv` ਤੇ `hio_req` ਦੇ ਹੇਠਾਂ ਸਥਿਤ ਹੈ, ਇਸ ਲਈ ਸਿਰਫ਼ ਫੀਲਡਾਂ ਪਾਰਸ ਕਰਨ ਵਾਲੇ ਸਲਾਈਸ ਨੂੰ ਫ੍ਰੇਮ ਐਨਕੋਡਿੰਗ/ਡੀਕੋਡਿੰਗ ਜਾਂ ਰਨਟਾਈਮ ਲਾਜ਼ਮੀ ਤੌਰ ’ਤੇ ਸ਼ਾਮਲ ਨਹੀਂ ਕਰਨਾ ਪੈਂਦਾ।

## ਮੁੱਖ ਵਿਸ਼ੇਸ਼ਤਾਵਾਂ

- `Encoding` ਦਾ ਅਰਥ ਹੈ `identity`、`zstd`、`br`、`gzip` ਅਤੇ ਕੋਈ ਵੀ `Custom(&'static str)` ਟੋਕਨ। ਕਸਟਮ ਟੋਕਨਾਂ ਦੀ ਸਮਾਨਤਾ HTTP ਟੋਕਨਾਂ ਵਾਂਗ ਕੇਸ-ਅਸੰਵੇਦਨਸ਼ੀਲ ਤੁਲਨਾ ਨਾਲ ਕੀਤੀ ਜਾਂਦੀ ਹੈ, ਪਰ ਉਹ ਅੰਦਰੂਨੀ ਵੇਰੀਐਂਟਾਂ ਦੇ ਬਰਾਬਰ ਨਹੀਂ ਹੁੰਦੇ।
- `parse_content_encoding_buf` ਇੱਕੋ ਪਾਰਸ ਕਰਕੇ `Content-Encoding` ਸੂਚੀ ਨੂੰ ਕਾਲ ਕਰਨ ਵਾਲੇ ਦੇ ਆਪਣੇ ਬਫ਼ਰ (ਸਟੈਕ ’ਤੇ ਹੀ ਕਾਫ਼ੀ, ਜ਼ੀਰੋ ਐਲੋਕੇਸ਼ਨ) ਵਿੱਚ ਰੱਖਦਾ ਹੈ; ਇਹ ਗੈਰ-ਟੋਕਨ, ਅਣਜਾਣ ਐਨਕੋਡਿੰਗਾਂ ਅਤੇ ਬਾਕੀ ਸਮਰੱਥਾ ਤੋਂ ਵੱਧ ਪਰਤਾਂ ਨੂੰ ਅਸਵੀਕਾਰ ਕਰਦਾ ਹੈ; `parse_content_encoding_li` ਇਸੇ ਤਰ੍ਹਾਂ ਦਾ ਇੰਟਰਫੇਸ ਹੈ ਜੋ ਨਤੀਜੇ ਨੂੰ `Vec` ਵਿੱਚ ਜੋੜਦਾ ਹੈ।
- `negotiate_accept_encoding` RFC 9110 §12.5.3 ਨੂੰ ਲਾਗੂ ਕਰਦਾ ਹੈ, ਸਾਰੀ ਸਥਿਤੀ ਸਟੈਕ ’ਤੇ ਰੱਖੀ ਜਾਂਦੀ ਹੈ। ਸਟੀਕ ਐਨਕੋਡਿੰਗਾਂ `*` ਨੂੰ ਕਵਰ ਕਰਦੀਆਂ ਹਨ, `q=0` ਸਪਸ਼ਟ ਤੌਰ ’ਤੇ ਅਸਵੀਕਾਰ ਕੀਤਾ ਜਾਂਦਾ ਹੈ, ਅਮਾਨ `q` ਵਾਲਾ ਆਈਟਮ ਛੱਡ ਦਿੱਤਾ ਜਾਂਦਾ ਹੈ, ਇੱਕੋ ਭਾਰ ਵਾਲੇ ਆਈਟਮਾਂ ਵਿੱਚੋਂ ਸਰਵਰ ਦੀ `pref_li` ਕ੍ਰਮ ਅਨੁਸਾਰ ਚੁਣਿਆ ਜਾਂਦਾ ਹੈ; `*` ਨੂੰ ਸਿਰਫ਼ ਅਧਿਕਾਰ ਦਿੱਤਾ ਜਾਂਦਾ ਹੈ ਅਤੇ ਨਤੀਜਾ ਹਮੇਸ਼ਾ ਪਸੰਦੀਦਾ ਸੂਚੀ ਦਾ ਕੋਈ ਆਈਟਮ ਹੁੰਦਾ ਹੈ।
- `Codec`、`OneShotEncoder`、`StreamEncoder` ਅਤੇ `StreamDecoder` ਸਾਰੇ ਸਟੈਟਿਕ ਡਿਸਪੈਚ ਵਾਲੇ ਹਨ। `CodecChain` `NoCodec` ਨੂੰ ਅੰਤਿਕ ਯੂਨਿਟ ਵਜੋਂ ਵਰਤ ਕੇ ਕਿਸੇ ਵੀ ਸੰਖਿਆ ਵਿੱਚ ਪਰਤਾਂ ਨੂੰ ਜੋੜਦਾ ਹੈ, ਜਿਸ ਲਈ `Box<dyn ...>` ਦੀ ਲੋੜ ਨਹੀਂ ਹੁੰਦੀ।
- `DecodeLimit` ਅਭਰੋਧਕ ਬਾਈਟਾਂ ਦੇ ਐਨਕੋਡਰ/ਡੀਕੋਡਰ ਵਿੱਚ ਦਾਖ਼ਲ ਹੋਣ ਤੋਂ ਪਹਿਲਾਂ ਸਲਾਈਡਿੰਗ ਵਿੰਡੋ, ਸੰਚਿਤ ਆਉਟਪੁੱਟ ਅਤੇ ਨੈਸਟ ਕੀਤੀਆਂ ਪਰਤਾਂ ਦੀ ਗਿਣਤੀ ਨੂੰ ਸੀਮਿਤ ਕਰਦਾ ਹੈ।
- Zstandard ਲਈ `mzstd` ਵਰਤਿਆ ਜਾਂਦਾ ਹੈ, ਜਿੱਥੇ `window_log <= 23` ਸਪਸ਼ਟ ਤੌਰ ’ਤੇ ਲਿਖਿਆ ਜਾਂਦਾ ਹੈ (RFC 9659 ਦੀ 8 MiB ਸੀਮਾ, ਜੋ Chrome 123+ ਅਤੇ Firefox 126+ ਲਾਗੂ ਕਰਦੇ ਹਨ), ਅਤੇ `ZSTD_e_flush` ਰਾਹੀਂ ਸਿੰਕ੍ਰੋਨਸ ਰਿਫ੍ਰੈਸ਼ ਚਲਾਇਆ ਜਾਂਦਾ ਹੈ।
- Brotli ਲਈ `brotli` ਵਰਤਿਆ ਜਾਂਦਾ ਹੈ, ਜਿਸਦੀ quality ਰੇਂਜ `0..=11` ਅਤੇ `lgwin <= 22` ਹੈ; gzip ਅਤੇ RFC 1950 zlib (`deflate`) ਸਾਂਝੇ ਤੌਰ ’ਤੇ `flate2` ਦੇ ਸ਼ੁੱਧ-Rust `zlib-rs` ਬੈਕਐਂਡ ਦੀ ਵਰਤੋਂ ਕਰਦੇ ਹਨ, ਐਨਕੋਡਿੰਗ/ਡੀਕੋਡਿੰਗ ਸਿੱਧਾ ਟੀਚਾ ਸਮਰੱਥਾ ਵਿੱਚ ਲਿਖੀ ਜਾਂਦੀ ਹੈ ਜਿਸ ਨਾਲ ਬੇਲੋੜੀਆਂ ਕਾਪੀਆਂ ਤੋਂ ਬਚਿਆ ਜਾਂਦਾ ਹੈ, ਜਿੱਥੇ gzip ਕਈ ਮੈਂਬਰਾਂ ਦਾ ਸਮਰਥਨ ਕਰਦਾ ਹੈ ਅਤੇ ਸਾਰੇ ਮੈਂਬਰਾਂ ਨੂੰ ਇੱਕੋ ਆਉਟਪੁੱਟ ਬਜਟ ਸਾਂਝਾ ਕਰਨ ਦਿੰਦਾ ਹੈ।
- `default-features = false` ਕਿਸੇ ਵੀ ਕੰਪ੍ਰੈਸ਼ਨ ਬੈਕਐਂਡ ਨੂੰ ਲਿੰਕ ਨਹੀਂ ਕਰਦਾ। `zstd` ਅਤੇ `br` ਨੂੰ `std` ਤੋਂ ਬਿਨਾਂ ਬਿਲਡ ਕੀਤਾ ਜਾ ਸਕਦਾ ਹੈ; `gzip` ਅਤੇ `deflate` ਵਿੱਚ `std` ਸ਼ਾਮਲ ਹੁੰਦਾ ਹੈ, ਕਿਉਂਕਿ `flate2` ਦਾ `no_std` ਮੋਡ ਨਹੀਂ ਹੈ।

## ਵਰਤੋਂ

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

## ਇੰਟਰਫੇਸ

- ਐਨਕੋਡਿੰਗ ਟੋਕਨ: `Encoding` (`as_token`、`from_token`、`is_compress`、`priority`)、`is_token`、`is_tchar`、`trim_ows`、`parse_content_encoding_buf`、`parse_content_encoding_field_li` (ਦੁਹਰਾਏ ਹਰੇਕ ਫੀਲਡ ਮੁੱਲ ਨੂੰ ਕ੍ਰਮਵਾਰ ਇੱਕੋ ਬਫ਼ਰ ਵਿੱਚ ਮਿਲਾਉਂਦਾ ਹੈ)।
- ਨੇਗੋਸ਼ੀਏਸ਼ਨ: `negotiate_accept_encoding`、`negotiate_accept_encoding_owned`、`NEGOTIATE_MAX_PREF`।
- ਐਨਕੋਡਿੰਗ/ਡੀਕੋਡਿੰਗ Trait: `Codec`、`OneShotEncoder`、`StreamEncoder`、`StreamDecoder`、`DecodeStep`।
- ਸਟੈਟਿਕ ਸੰਯੋਜਨ: `CodecStack`、`CodecChain`、`NoCodec`、`ChainEncoder`、`ChainDecoder`、`PassEncoder`、`PassDecoder`।
- ਸੀਮਾਵਾਂ: `DecodeLimit`、`DEFAULT_MAX_WINDOW_BYTE`、`DEFAULT_MAX_OUTPUT_BYTE`、`DEFAULT_MAX_LAYER_CNT`।
- ਅੰਦਰੂਨੀ ਐਲਗੋਰਿਦਮ (ਫੀਚਰ ਸਵਿੱਚਾਂ ਅਨੁਸਾਰ): `BuiltinCodec`、`BuiltinOneShot`、`BuiltinStream`、`BuiltinDecoder`、`DEFAULT_PREF_LI`、`zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`、`br::{BrCfg, BrCodec}`、`gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`、`deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` ਫੀਚਰ ਚਾਲੂ ਕਰਨਾ ਲਾਜ਼ਮੀ ਹੈ, ਇਹ ਡੀਫਾਲਟ ਨੇਗੋਸ਼ੀਏਸ਼ਨ ਸੂਚੀ ਵਿੱਚ ਸ਼ਾਮਲ ਨਹੀਂ ਹੈ)।
- ਤਰੁੱਟੀ: `CompressError`।
