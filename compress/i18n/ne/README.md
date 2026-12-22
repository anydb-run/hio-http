[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![अंग्रेजी](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![सरलीकृत चिनियाँ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio क्लाइन्ट र सर्भरले साझा गर्ने HTTP सामग्री एन्कोडिङ सम्झौता।

यो प्याकेजले प्रत्येक HTTP एन्डपोइन्टलाई आवश्यक पर्ने, तर शुद्ध लाइन-प्रोटोकल प्याकेजले वहन गर्नु नपर्ने तीन काम मात्र सम्हाल्छ: RFC 9110 एन्कोडिङ टोकन, `Accept-Encoding` सौदाबाजी सिस्टम, र शून्य `dyn` भएका एन्कोड/डिकोड Trait तथा Zstandard, Brotli र gzip का कार्यान्वयन। यो शुद्ध व्याकरण प्याकेजभन्दा माथि र `hio_srv` तथा `hio_req` भन्दा तल अवस्थित छ, त्यसैले केवल फिल्ड पार्स गर्ने स्लाइसले फ्रेम एन्कोड/डिकोड वा रनटाइम अनिवार्य रूपमा समावेश गर्नुपर्दैन।

## मुख्य विशेषताहरू

- `Encoding` ले `identity`, `zstd`, `br`, `gzip` तथा कुनै पनि `Custom(&'static str)` टोकन जनाउँछ। कस्टम टोकनको समानता HTTP टोकनको केस-इन्सेन्सिटिभ तुलनाअनुसार गरिन्छ, तर ती अंतर्निहित वेरिएन्टहरूसँग समान मानिँदैनन्।
- `parse_content_encoding_buf` ले एकै पटक पार गरेर `Content-Encoding` सूचीलाई कलरको आफ्नै बफरमा (स्ट्याकमै पनि, शून्य एलोकेसनसहित) पार्स गर्छ; टोकन नभएका, अज्ञात एन्कोडिङ र बाँकी क्षमताभन्दा बढी तह भएका आइटम अस्वीकार गर्छ। `parse_content_encoding_li` भने `Vec` मा थप्ने उही प्रकारको इन्ट्री पोइन्ट हो।
- `negotiate_accept_encoding` ले RFC 9110 §12.5.3 कार्यान्वयन गर्छ र सबै अवस्था स्ट्याकमै राखिन्छ। यो निश्चित एन्कोडिङलाई `*` ले समेट्छ, `q=0` लाई स्पष्ट रूपमा अस्वीकार गर्छ, अवैध `q` भएका आइटम छोड्छ र समान वेट भएका आइटममध्ये सर्भरको `pref_li` क्रमअनुसार विजेता छान्छ; `*` ले केवल अधिकार प्रदान गर्छ र परिणाम सधैँ प्राथमिकता सूचीकै कुनै तत्त्व हुन्छ।
- `Codec`, `OneShotEncoder`, `StreamEncoder` र `StreamDecoder` सबै स्ट्याटिक रूपमा डिस्प्याच गरिन्छन्। `CodecChain` ले `NoCodec` लाई अन्तिम युनिट बनाएर मनगढन्ते तहहरू जोड्छ, जसका लागि `Box<dyn ...>` आवश्यक पर्दैन।
- `DecodeLimit` ले अविश्वसनीय बाइटहरू एन्कोड/डिकोडरमा पस्नुअघि स्लाइडिङ विन्डो, सञ्चित आउटपुट र नेस्टेड तहहरूको सङ्ख्या सीमित गर्छ।
- Zstandard ले `mzstd` प्रयोग गर्छ, `window_log <= 23` स्पष्ट रूपमा लेखिन्छ (RFC 9659 को 8 MiB सीमा, जुन Chrome 123+ र Firefox 126+ ले अनिवार्य गर्छ), र `ZSTD_e_flush` मार्फत सिङ्क्रोनस रिफ्रेस सञ्चालित गरिन्छ।
- Brotli ले `brotli` प्रयोग गर्छ, जसको quality दायरा `0..=11` र `lgwin <= 22` हुन्छ; gzip र RFC 1950 zlib (`deflate`) ले `flate2` को शुद्ध Rust `zlib-rs` ब्याकएन्ड साझा गर्छन्। एन्कोड/डिकोड सीधै लक्ष्य क्षमतामा लेखिने भएकाले अनावश्यक कपिङ हुँदैन। यसमध्ये gzip ले धेरै-मेम्बर फाइल समर्थन गर्छ र सबै मेम्बरलाई एउटै आउटपुट बजेट साझा गराउँछ।
- `default-features = false` ले कुनै पनि कम्प्रेसन ब्याकएन्ड लिङ्क गर्दैन। `zstd` र `br` लाई `std` बिनै बनाउन सकिन्छ; `gzip` र `deflate` सँग `std` समावेश हुन्छ, किनकि `flate2` मा `no_std` मोड छैन।

## प्रयोग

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

## इन्टरफेसहरू

- एन्कोडिङ टोकन: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (दोहोरिएर आउने प्रत्येक फिल्ड मानलाई क्रमशः एउटै बफरमा मर्ज गर्छ)।
- सौदाबाजी: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`।
- एन्कोड/डिकोड Trait: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`।
- स्ट्याटिक संयोजन: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`।
- सीमाहरू: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`।
- अंतर्निहित एल्गोरिदमहरू (फिचर स्विचअनुसार): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` फिचर सक्रिय गर्नुपर्छ, यो डिफल्ट सौदाबाजी सूचीमा समावेश हुँदैन)।
- त्रुटि: `CompressError`।
