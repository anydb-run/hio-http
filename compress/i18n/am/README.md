[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![እንግሊዝኛ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![ቀላል ቺኛ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

የ hio ሀገጊያ እና ሰርቨር ባጋራ የ HTTP ይዞታ ኮዲፊንግ ድምጂ።

ይህ ፓኬጅ ሶስት ነገሮችን ብቻ ያስገድፋል፤ ሁሉም የ HTTP ነጥቦች ያስፈልጋቸዋል ግን ንጹህ የሊን ፕሮቶኮል ፓኬጅ ላይ ሊያከብት ይገባው የሆኑ፡፡ RFC 9110 ኮዲፊንግ ቶከኖች፣ `Accept-Encoding` ወቅሳን፣ እና ዜሮ `dyn` ኮዲንግ/ዲኮዲንግ ትሬቶች ከ Zstandard፣ Brotli፣ gzip ዕርምጃት። ከንጹህ የግራማቲክ ፓኬጅ በላይ፣ ከ `hio_srv` እና `hio_req` ዝቅ ይገኛል፣ ስለዚህ ፊልድን ብቻ የሚታገበስ ሰንጠረዥ ፍሬማ ኮዲንግ/ዲኮዲንግ ወይም ራንታይምን ሊያስገባ አይገድፍም።

## ዋና ዋና ባህሪያት

- `Encoding` ለ `identity`፣ `zstd`፣ `br`፣ `gzip` እና ማንኛውም `Custom(&'static str)` ቶከን ይወክላል። የተገላጭ ቶከን እኩለነት በ HTTP ቶከን ውድድር-ፍንጊ-ግንዛቤ የሚነጻጸር ሲሆን ከተገኘ ተለዋዋጮች ግን አይወዳደርም።
- `parse_content_encoding_buf` በአንድ ጊዜ የሚገመግም ሂደት `Content-Encoding` ዝርዝርን ወደ መጠየቂያው የራስ-ሆነ ማሳኪያ (ስታክ ላይ ይቻላል፣ ዜሮ ክፍፍል) ያቅርባል፤ ቶከን ያልሆነ፣ ጠቆምቷል-ሌለው ኮዲንግ እና ከቀሪ ክፍይታ በላይ ያሉ ደረጃዎችን ይገድባል፤ `parse_content_encoding_li` ወደ `Vec` የሚያክል አንሳይ-ተመሳይ መግቢያ ነው።
- `negotiate_accept_encoding` RFC 9110 §12.5.3ን ያሳካል፣ ሁሉም ክልል በስታክ ላይ ነው። ትክክለኛ ኮዲንግ `*`ን ይሸፍናል፣ `q=0` ቀጥተኛ መተወወጅ ነው፣ ህግፋዊ `q` ሁንታዊ ሆኖ ይዘጋባል፣ ተመሳሳይ ክብር በሰርቨር `pref_li` ቅደም ተከተል ይሸልማል፤ `*` ብቻ ክብር ይሰጣል፣ ውጤቱ ሁልጊዜ ከምርጥ ዝርዝር ውስጥ ያለ ንጽህ-ገባሽ ነው።
- `Codec`፣ `OneShotEncoder`፣ `StreamEncoder` እና `StreamDecoder` ሁሉም ሰቲክ ስፕሪት ያላቸዋል። `CodecChain` `NoCodec`ን ማብቃት-መተዋወቂያ ሆኖ ማንኛውንም ደረጃ ያጣመራል፣ `Box<dyn ...>` ሳይፈልግ።
- `DecodeLimit` አማላጅ-ሌለው ባዮች ወደ ኮዲክ/ዲኮዲክ ከገቡ በፊት የሚንቀሳቀስ መስክን፣ የተጠቃጨፈ ውጤት እና የተደረበ ደረጃዎችን ይገድባል።
- Zstandard `mzstd`ን ይጠቀማል፣ `window_log <= 23`ን በግልጽ ያስገባል (የ RFC 9659 8 MiB ወሰን፣ በ Chrome 123+ እና Firefox 126+ የተገደበ)፣ እና በ `ZSTD_e_flush` የሚሸከም ተከታተኛ ማሳጠፊያ ያስገዳዳል።
- Brotli `brotli`ን ይጠቀማል፣ ክብደት ወሰን `0..=11`፣ `lgwin <= 22`፤ gzip እና RFC 1950 zlib (`deflate`) የ `flate2` ንጹህ Rust `zlib-rs` በካንድን ይካፈላሉ፣ ኮዲንግ/ዲኮዲንግ በቀጥታ ወደ ዓላማ ክፍይታ ያጽናል ለመለጠጥን ለማስወገድ፣ ከዚያም gzip ብዙ አባላትን ይደግፋል እና ሁሉም አባላት ራራ-ሆነ ውጤት ተጠቃሽን ይካፈላሉ።
- `default-features = false` ምንም የመጫወቻ በካንድን አያገናኝም። `zstd` እና `br` ከ `std` ነጻ መረባቢያ ይችላሉ፤ `gzip` እና `deflate` `std`ን ይጠይቃሉ፣ ምክንያቱም `flate2` `no_std` ሁኔታ የለውም።

## ጥቅም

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

## መገናኛ

- ኮዲንግ ቶከኖች፡ `Encoding` (`as_token`፣ `from_token`፣ `is_compress`፣ `priority`)፣ `is_token`፣ `is_tchar`፣ `trim_ows`፣ `parse_content_encoding_buf`፣ `parse_content_encoding_field_li` (የተደጋጋፉ ሁሉም ገድፍ ዋጋዎችን በተከታታይ ወደ ተመሳሳይ ማሳኪያ ያጣመራል)።
- ወቅሳጮች፡ `negotiate_accept_encoding`፣ `negotiate_accept_encoding_owned`፣ `NEGOTIATE_MAX_PREF`።
- ኮዲንግ/ዲኮዲንግ ትሬቶች፡ `Codec`፣ `OneShotEncoder`፣ `StreamEncoder`፣ `StreamDecoder`፣ `DecodeStep`።
- ስቲክ ድርስታት፡ `CodecStack`፣ `CodecChain`፣ `NoCodec`፣ `ChainEncoder`፣ `ChainDecoder`፣ `PassEncoder`፣ `PassDecoder`።
- ወሰኖች፡ `DecodeLimit`፣ `DEFAULT_MAX_WINDOW_BYTE`፣ `DEFAULT_MAX_OUTPUT_BYTE`፣ `DEFAULT_MAX_LAYER_CNT`።
- በውስጥ ያሉ አልጎሪዝሞች (በፍላጎት መቆጣጠሪያ)፡ `BuiltinCodec`፣ `BuiltinOneShot`፣ `BuiltinStream`፣ `BuiltinDecoder`፣ `DEFAULT_PREF_LI`፣ `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`፣ `br::{BrCfg, BrCodec}`፣ `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`፣ `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (የ `deflate` ባህሪ መገኛ ያስፈልጋል፣ ወደ መደበኛ ወቅሳጭ ዝርዝር አይገባም)።
- ጋግሎቶች፡ `CompressError`።
