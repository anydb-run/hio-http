[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ಇಂಗ್ಲಿಷ್](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![ಸರಳೀಕೃತ ಚೀನಿ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio ಕ್ಲೈಂಟ್ ಮತ್ತು ಸರ್ವರ್‌ಗಳು ಹಂಚಿಕೊಳ್ಳುವ HTTP ವಿಷಯ-ಎನ್‌ಕೋಡಿಂಗ್ ಒಪ್ಪಂದ.

ಈ ಪ್ಯಾಕೇಜ್ ಪ್ರತಿಯೊಂದು HTTP ಎಂಡ್‌ಪಾಯಿಂಟ್‌ಗೂ ಅಗತ್ಯವಾದ, ಆದರೆ ಶುದ್ಧ ಲೈನ್-ಪ್ರೋಟೋಕಾಲ್ ಪ್ಯಾಕೇಜ್‌ಗಳು ಹೊತ್ತುಕೊಳ್ಳಬಾರದ ಮೂರು ಕೆಲಸಗಳನ್ನು ಮಾತ್ರ ನಿರ್ವಹಿಸುತ್ತದೆ: RFC 9110 ಎನ್‌ಕೋಡಿಂಗ್ ಟೋಕನ್‌ಗಳು, `Accept-Encoding` ಸಮನ್ವಯಕಾರ ಮತ್ತು ಶೂನ್ಯ `dyn` ಎನ್‌ಕೋಡಿಂಗ್/ಡಿಕೋಡಿಂಗ್ Trait‌ಗಳ ಜೊತೆಗೆ Zstandard, Brotli ಹಾಗೂ gzip ಅನ್ವಯಗಳು. ಇದು ಶುದ್ಧ ವ್ಯಾಕರಣ ಪ್ಯಾಕೇಜ್‌ಗಿಂತ ಮೇಲೆ, `hio_srv` ಮತ್ತು `hio_req`‌ಗಳಿಗಿಂತ ಕೆಳಗೆ ಇರುವುದರಿಂದ, ಕ್ಷೇತ್ರಗಳ ಸ್ಲೈಸ್‌ಗಳನ್ನು ಮಾತ್ರ ವಿಶ್ಲೇಷಿಸುವಾಗ ಫ್ರೇಮ್ ಎನ್‌ಕೋಡಿಂಗ್/ಡಿಕೋಡಿಂಗ್ ಅಥವಾ ರನ್‌ಟೈಮ್ ಅನ್ನು ಬಲವಂತವಾಗಿ ಪರಿಚಯಿಸಬೇಕಾಗುವುದಿಲ್ಲ.

## ಮುಖ್ಯ ವೈಶಿಷ್ಟ್ಯಗಳು

- `Encoding` ಎಂಬುದು `identity`, `zstd`, `br`, `gzip` ಮತ್ತು ಯಾವುದೇ `Custom(&'static str)` ಟೋಕನ್‌ಗಳನ್ನು ಸೂಚಿಸುತ್ತದೆ. ಕಸ್ಟಮ್ ಟೋಕನ್‌ಗಳ ಸಮಾನತೆಯನ್ನು HTTP ಟೋಕನ್‌ಗಳಂತೆ ಅಕ್ಷರ-ದೊಡ್ಡ/ಚಿಕ್ಕ ಅಕ್ಷರಗಳಿಗೆ ಅಸಂಬದ್ಧವಾಗಿ ಹೋಲಿಸಲಾಗುತ್ತದೆ; ಆದರೆ ಅವು ಅಂತರ್ನಿರ್ಮಿತ ರೂಪಗಳೊಂದಿಗೆ ಸಮಾನವಾಗಿರುವುದಿಲ್ಲ.
- `parse_content_encoding_buf` ಒಂದೇ ಸುತ್ತಿನಲ್ಲಿ `Content-Encoding` ಪಟ್ಟಿಯನ್ನು ಕರೆಗಾರರ ಸ್ವಂತ ಬಫರ್‌ಗೆ (ಸ್ಟ್ಯಾಕ್‌ನಲ್ಲೇ ಸಾಕು, ಶೂನ್ಯ ವಿಭಜನೆ) ವಿಶ್ಲೇಷಿಸುತ್ತದೆ; ಟೋಕನ್ ಅಲ್ಲದವುಗಳನ್ನು, ಅಜ್ಞಾತ ಎನ್‌ಕೋಡಿಂಗ್‌ಗಳನ್ನು ಮತ್ತು ಉಳಿದ ಸಾಮರ್ಥ್ಯವನ್ನು ಮೀರುವ ಪದರಗಳ ಸಂಖ್ಯೆಯನ್ನು ತಿರಸ್ಕರಿಸುತ್ತದೆ. `parse_content_encoding_li` ಎಂಬುದು `Vec`‌ಗೆ ಸೇರಿಸುವ ಅದೇ ರೀತಿಯ ಪ್ರವೇಶಬಿಂದು.
- `negotiate_accept_encoding` RFC 9110 §12.5.3 ಅನ್ನು ಅನುಷ್ಠಾನಗೊಳಿಸುತ್ತದೆ; ಎಲ್ಲ ಸ್ಥಿತಿಗಳೂ ಸ್ಟ್ಯಾಕ್‌ನಲ್ಲೇ ಇರುತ್ತವೆ. ನಿಖರವಾದ ಎನ್‌ಕೋಡಿಂಗ್‌ಗಳು `*` ಅನ್ನು ಒಳಗೊಳ್ಳುತ್ತವೆ, `q=0` ಅನ್ನು ಸ್ಪಷ್ಟವಾಗಿ ತಿರಸ್ಕರಿಸುತ್ತವೆ, ಅಮಾನ್ಯ `q` ಮೌಲ್ಯಗಳಿದ್ದರೆ ಆ ಆಯ್ಕೆಯನ್ನು ಹಾಕಿಸಿಬಿಡುತ್ತವೆ, ಸಮ ತೂಕಗಳಲ್ಲಿ ಸರ್ವರ್‌ನ `pref_li` ಕ್ರಮದ ಆಧಾರದ ಮೇಲೆ ಗೆಲ್ಲುತ್ತದೆ; `*`‌ಗೆ ಅಧಿಕಾರ ಮಾತ್ರ ನೀಡಲಾಗುತ್ತದೆ ಮತ್ತು ಫಲಿತಾಂಶವು ಯಾವಾಗಲೂ ಆದ್ಯತಾ ಪಟ್ಟಿಯಲ್ಲಿರುವ ಅಂಶವಾಗಿರುತ್ತದೆ.
- `Codec`, `OneShotEncoder`, `StreamEncoder` ಮತ್ತು `StreamDecoder` ಎಲ್ಲವೂ ಸ್ಥಿರವಾಗಿ ವಿತರಿಸಲ್ಪಡುತ್ತವೆ. `CodecChain` ಯಾವುದೇ ಪದರಗಳನ್ನು `NoCodec` ಅನ್ನು ಅಂತಿಮ ಘಟಕವಾಗಿ ಬಳಸಿ ಸಂಯೋಜಿಸುತ್ತದೆ; `Box<dyn ...>` ಅಗತ್ಯವಿಲ್ಲ.
- `DecodeLimit` ವಿಶ್ವಾಸಾರ್ಹವಲ್ಲದ ಬೈಟ್‌ಗಳು ಎನ್‌ಕೋಡರ್/ಡಿಕೋಡರ್‌ಗೆ ಪ್ರವೇಶಿಸುವ ಮೊದಲು ಸ್ಲೈಡಿಂಗ್ ವಿಂಡೋ, ಸಂಚಿತ ಔಟ್‌ಪುಟ್ ಮತ್ತು ನೆಸ್ಟ್‌ಡ್ ಪದರಗಳ ಸಂಖ್ಯೆಯನ್ನು ಮಿತಿಗೊಳಿಸುತ್ತದೆ.
- Zstandardಗಾಗಿ `mzstd` ಅನ್ನು ಬಳಸಲಾಗುತ್ತದೆ; `window_log <= 23` ಅನ್ನು ಸ್ಪಷ್ಟವಾಗಿ ಬರೆಯಲಾಗುತ್ತದೆ (RFC 9659ರ 8 MiB ಮಿತಿ, Chrome 123+ ಮತ್ತು Firefox 126+ಗಳಲ್ಲಿ ಕಡ್ಡಾಯ), ಹಾಗೂ `ZSTD_e_flush` ಮೂಲಕ ಸಮಕಾಲಿಕ ಫ್ಲಶ್‌ಗಳನ್ನು ಪ್ರೇರೇಪಿಸಲಾಗುತ್ತದೆ.
- Brotliಗಾಗಿ `brotli` ಅನ್ನು ಬಳಸಲಾಗುತ್ತದೆ; ಗುಣಮಟ್ಟದ ವ್ಯಾಪ್ತಿ `0..=11`, `lgwin <= 22`. gzip ಮತ್ತು RFC 1950 zlib (`deflate`) ಎರಡೂ `flate2`ನ ಶುದ್ಧ Rust `zlib-rs` ಬ್ಯಾಕೆಂಡ್ ಅನ್ನು ಹಂಚಿಕೊಳ್ಳುತ್ತವೆ. ಎನ್‌ಕೋಡಿಂಗ್/ಡಿಕೋಡಿಂಗ್ ನೇರವಾಗಿ ಗುರಿ ಸಾಮರ್ಥ್ಯಕ್ಕೆ ಬರೆಯಲಾಗುವುದರಿಂದ ಅನಗತ್ಯ ನಕಲುಗಳು ತಪ್ಪುತ್ತವೆ; gzip ಹಲವು ಸದಸ್ಯರನ್ನು ಬೆಂಬಲಿಸುತ್ತದೆ ಮತ್ತು ಎಲ್ಲ ಸದಸ್ಯರೂ ಒಂದೇ ಔಟ್‌ಪುಟ್ ಬಜೆಟ್ ಅನ್ನು ಹಂಚಿಕೊಳ್ಳುತ್ತಾರೆ.
- `default-features = false` ಆಗಿದ್ದರೆ ಯಾವುದೇ ಕಂಪ್ರೆಷನ್ ಬ್ಯಾಕೆಂಡ್ ಅನ್ನು ಲಿಂಕ್ ಮಾಡುವುದಿಲ್ಲ. `zstd` ಮತ್ತು `br` ಅನ್ನು `std` ಇಲ್ಲದೆಯೂ ನಿರ್ಮಿಸಬಹುದು; `gzip` ಮತ್ತು `deflate`ಗಳು `std` ಅನ್ನು ಅವಲಂಬಿಸುತ್ತವೆ, ಏಕೆಂದರೆ `flate2`‌ಗೆ `no_std` ಮೋಡ್ ಇಲ್ಲ.

## ಬಳಕೆ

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

## ಇಂಟರ್‌ಫೇಸ್‌ಗಳು

- ಎನ್‌ಕೋಡಿಂಗ್ ಟೋಕನ್‌ಗಳು: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (ಮರುಬಾರಿ ಕಾಣಿಸಿಕೊಳ್ಳುವ ಪ್ರತಿಯೊಂದು ಫೀಲ್ಡ್ ಮೌಲ್ಯವನ್ನೂ ಒಂದೇ ಬಫರ್‌ಗೆ ಕ್ರಮವಾಗಿ ವಿಲೀನಗೊಳಿಸುತ್ತದೆ).
- ಸಮನ್ವಯ: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- ಎನ್‌ಕೋಡಿಂಗ್/ಡಿಕೋಡಿಂಗ್ Trait‌ಗಳು: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- ಸ್ಥಿರ ಸಂಯೋಜನೆಗಳು: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- ಮಿತಿಗಳು: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- ಅಂತರ್ನಿರ್ಮಿತ ಅಲ್ಗಾರಿದಮ್‌ಗಳು (ಫೀಚರ್ ಸ್ವಿಚ್‌ಗಳ ಆಧಾರದ ಮೇಲೆ): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` ಫೀಚರ್ ಸಕ್ರಿಯಗೊಳಿಸಬೇಕು; ಡೀಫಾಲ್ಟ್ ಸಮನ್ವಯ ಪಟ್ಟಿಗೆ ಸೇರಿಸಲಾಗುವುದಿಲ್ಲ).
- ದೋಷಗಳು: `CompressError`.
