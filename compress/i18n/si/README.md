[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![පහසුකම් ඡීනය](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio පාරිභෝගික සහ සේවාදායක අතර පොදු HTTP අන්තර්ගත කේදීකරණ ගිවිසුම.

මෙම පැකේජය, HTTP ඉවුල් ප්‍රාන්තයකට සෑම විටම අවශ්‍ය, නමුත් ශුද්ධ රේඛා ප්‍රෝටෝකෝල පැකේජයක් භාර ගත නොමැති, කාර්යය තුනක් පමණක් අගනා කරයි: RFC 9110 කේදීකරණ token, `Accept-Encoding` සාන්ද්‍රණය, සහ ශුන්‍ය `dyn` සහිත කේදීකරණ/විකේදීකරණ Trait හා Zstandard, Brotli, gzip ක්‍රියාත්මකකරණ. එය ශුද්ධ ව්‍යංග්‍ය පැකේජය ඉහළින්, `hio_srv` සහ `hio_req` පහළින් පිහිටා ඇති බැවින්, ක්ෂේත්‍ර විශ්ලේෂණය පමණක් සිදු කරන ඡිඩ් එකක් ෆ්‍රේම් කේදීකරණ හෝ රන්ටයිම් එකක් බලෙන් ඇතුළත් කිරීමට විනඩි නොවේ.

## මූලික විශේෂාංග

- `Encoding` `identity`, `zstd`, `br`, `gzip` සහ ඕනෑම `Custom(&'static str)` token නිරූපණය කරයි. පුද්ගලික token සමානතාව HTTP token අකුරු අසවේදී සංසන්දනය කරන නමුත්, භූගත විචල්‍යවලට සමාන නොවේ.
- `parse_content_encoding_buf` එක් ගමනකින් `Content-Encoding` ලේඛනය පාරිභෝගිකයාගේ ස්වයං-බෆරයට (ස්ටැක් එකේම, ශුන්‍ය බෙදීදීම) විශ්ලේෂණය කරයි; token නොවන දේ, අනාවේදි කේදීකරණ සහ ඉතිරි ධාරිතාව ඉක්මවා යන ස්ථර ප්‍රමාණය ප්‍රතික්ෂේප කරයි; `parse_content_encoding_li` මෙම ඉදිරිගත ව්‍යාපාරය `Vec` ට එකතු කරන සමාන ප්‍රවේශයකි.
- `negotiate_accept_encoding` RFC 9110 §12.5.3 ක්‍රියාත්මක කරයි, ස්ථිතිය සියල්ල ස්ටැක් එකේ. නිශ්චිත කේදීකරණ `*` ආවරණය කරයි, `q=0` විද්‍යුත් ප්‍රතික්ෂේපය, අවලංගු `q` එම අයිතමය ඉවත් කරයි, සමාන බර සේවාදායක `pref_li` පෙළයෙන් ජයග්‍රහණය; `*` බර පමණක් ගන්වයි, ප්‍රතිඵලය සැම විටම විශ්වසනීය ලේඛනයේ අගයකි.
- `Codec`, `OneShotEncoder`, `StreamEncoder` සහ `StreamDecoder` සියල්ල ස්ථිතික බෙදාහැරීම. `CodecChain` `NoCodec` එක සම්පූර්ණකාරක ඒකකයක් ලෙස ඕනෑම ස්ථරයක් සංයෝජනය කරයි, `Box<dyn ...>` අවශ්‍ය නොවේ.
- `DecodeLimit` විශ්වාස කළ නොහැකි බයිට කේදීකරණයකට ඇතුළත් වීමට පෙර ගලන කවුළුව, එකතු වන ප්‍රතිදානය සහ ස්ථරගත ස්ථර ප්‍රමාණය සීමා කරයි.
- Zstandard `mzstd` භාවිතා කරයි, `window_log <= 23` එක විද්‍යුත් ලෙස ලියනු ලැබේ (RFC 9659 හි 8 MiB උපරිමය, Chrome 123+ සහ Firefox 126+ දැඩි), සහ `ZSTD_e_flush` මගින් සමන්වය ස්ථිතික පිරවුම දෙයි.
- Brotli විසින් `brotli` භාවිතා කරයි; quality පරාසය `0..=11`, `lgwin <= 22`; gzip සහ RFC 1950 zlib (`deflate`) `flate2` හි පිරිස් Rust `zlib-rs` පසුපස භාවිතා කරයි. කේතනය/විකේතනය කෙළින්ම ඉලක්ක ධාරිතාවට ලියන බැවින් අනවශ්‍ය පිටපත් අවම කරයි; gzip බහු සාමාජික සහාය කරන අතර, සියලු සාමාජික එකම ප්‍රතිදාන බියුජට් බෙදාගනී.
- `default-features = false` විසින් කිසිදු සම්පීඩන පසුපසක් සම්බන්ධ නොකරයි. `zstd` සහ `br` යන දෙකම `std` රහිතව ගොඩනගා ගත හැක; `gzip` සහ `deflate` `std` ඉල්ලා සිටී, මන්ද `flate2` හි `no_std` ආකාරයක් නොමැති බැවිනි.

## භාවිතය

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

## අතුරුමුහුණත

- කේතන token: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (පුනරාවර්තනය වන සෑම හෙඩර් අගයක්ම එකම බෆරයකට අනුක්‍රමයෙන් ඒකාබද්ධ කරයි).
- සම්මුති: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- කේතන/විකේතන Trait: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- ස්ථිතික සංයෝජන: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- සීමා: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- ඇතුළත් ඇල්ගොරිතම (විශේෂාංග ස්විච් අනුව): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` විශේෂාංගය සක්‍රිය කළ යුතු අතර, මූලික සම්මුති ලැයිස්තුවට එක් නොවේ).
- දෝෂ: `CompressError`.
