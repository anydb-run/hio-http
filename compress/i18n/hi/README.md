[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![अंग्रेज़ी](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![सरलीकृत चीनी](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio क्लाइंट और सर्वर दोनों द्वारा साझा HTTP कंटेंट एन्कोडिंग अनुबंध।

यह पैकेज केवल तीन चीज़ों के लिए ज़िम्मेदार है, जिन्हें हर HTTP एंडपॉइंट को ज़रूरत होती है पर शुद्ध लाइन-प्रोटोकॉल पैकेज को नहीं संभालना चाहिए: RFC 9110 एन्कोडिंग टोकन, `Accept-Encoding` नेगोशिएटर, और शून्य `dyn` के एन्कोड/डिकोड Trait तथा Zstandard, Brotli, gzip के कार्यान्वयन। यह शुद्ध-व्याकरण पैकेज के ऊपर और `hio_srv` तथा `hio_req` के नीचे स्थित है, इसलिए केवल फ़ील्ड पार्स करने वाला स्लाइस फ़्रेम एन्कोड/डिकोड या रनटाइम को ज़बरदस्ती शामिल करने के लिए नहीं मजबूर होता।

## मुख्य विशेषताएँ

- `Encoding` का अर्थ है `identity`, `zstd`, `br`, `gzip` और कोई भी `Custom(&'static str)` टोकन। कस्टम टोकन की समानता HTTP टोकन के केस-असंवेदी नियमों से तुलना की जाती है, परंतु वे अंतर्निहित वेरिएंट के समान नहीं माने जाते।
- `parse_content_encoding_buf` एकल-पारगमन में `Content-Encoding` सूची को कॉलर के स्वयं के बफ़र (स्टैक पर भी उपलब्ध, शून्य एलोकेशन) में पार्स करता है; यह गैर-टोकन, अज्ञात एन्कोडिंग और शेष क्षमता से अधिक लेयर की संख्या को अस्वीकार करता है। `parse_content_encoding_li` इसी प्रविर्तनीय `Vec` में जोड़ने वाला समान प्रवेश-बिंदु है।
- `negotiate_accept_encoding` RFC 9110 §12.5.3 को लागू करता है और समूची स्थिति स्टैक पर रखी जाती है। निश्चित एन्कोडिंग `*` को कवर करती है, `q=0` स्पष्ट रूप से अस्वीकार करती है, अमान्य `q` वाले आइटम को छोड़ दिया जाता है, और समान वेट में सर्वर की `pref_li` क्रम के अनुसार विजय मिलती है; `*` केवल प्रारंभ देती है और परिणम हमेशा पसंदीदा सूची का तत्व होता है।
- `Codec`, `OneShotEncoder`, `StreamEncoder` और `StreamDecoder`—all स्टैटिक रूप से डिस्पैच किए जाते हैं। `CodecChain` किसी भी लेयर को `NoCodec` को अंतिम इकाई मानकर संयोजित करती है, `Box<dyn ...>` की आवश्यकता नहीं होती।
- `DecodeLimit` अविश्वसनीय बाइट्स के एन्कोड/डिकोडर में प्रवेश करने से पहले स्लाइडिंग विंडो, संचित आउटपुट और नेस्टेड लेयर की संख्या को सीमित करता है।
- Zstandard में `mzstd` का उपयोग किया जाता है, जिसमें स्पष्ट रूप से `window_log <= 23` लिखा जाता है (RFC 9659 की 8 MiB सीमा, जिसे Chrome 123+ और Firefox 126+ अनिवार्य करते हैं), और `ZSTD_e_flush` के माध्यम से सिंक्रोनस फ़्लश प्रेरित किया जाता है।
- Brotli में `brotli` का उपयोग किया जाता है, क्वालिटी रेंज `0..=11`, `lgwin <= 22`; gzip और RFC 1950 zlib (`deflate`) दोनों `flate2` के शुद्ध-Rust `zlib-rs` बैकएंड साझा करते हैं। एन्कोड/डिकोड सीधे लक्ष्य क्षमता में लिखे जाते हैं, जिससे अनावश्यक कॉपी टलती है। gzip में कई मेम्बर का समर्थन है और सभी मेम्बर एक ही आउटपुट बजट साझा करते हैं।
- `default-features = false` किसी भी कंप्रेशन बैकएंड को लिंक नहीं करता। `zstd` और `br` को `std` के बिना बिल्ड किया जा सकता है; `gzip` और `deflate` में `std` अभिन्न है, क्योंकि `flate2` का कोई `no_std` मोड नहीं है।

## उपयोग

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

## इंटरफ़ेस

- एन्कोडिंग टोकन: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (दोहराए गए प्रत्येक फ़ील्ड मान को क्रमिक रूप से एक ही बफ़र में मर्ज करता है)।
- नेगोशिएशन: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`।
- एन्कोड/डिकोड Trait: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`।
- स्टैटिक संयोजन: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`।
- सीमाएँ: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`।
- अंतर्निहित एल्गोरिदम (फ़ीचर स्विच के अनुसार): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` फ़ीचर सक्षम करना आवश्यक है, डिफ़ॉल्ट नेगोशिएशन सूची में शामिल नहीं)।
- त्रुटि: `CompressError`।
