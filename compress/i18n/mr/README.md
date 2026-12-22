[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![इंग्रजी](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![सोप्रसिद्ध चिनी](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio क्लायंट आणि सर्व्हर यांमधील सामायिक HTTP कंटेंट एन्कोडिंग करार.

हे पॅकेज केवळ तीन अशा कामांसाठी जबाबदार आहे ज्यांची प्रत्येक HTTP एंडपॉइंटला आवश्यकता असते, परंतु शुद्ध लाइन-प्रोटोकॉल पॅकेजने वाहून नेऊ नयेत: RFC 9110 एन्कोडिंग टोकन, `Accept-Encoding` नेगोशिएटर, तसेच शून्य `dyn` असलेले एन्कोड/डिकोड Trait आणि Zstandard, Brotli, gzip अंमलबजावणी. हे शुद्ध व्याकरण-पॅकेजच्या वर आणि `hio_srv` व `hio_req` च्या खाली स्थित आहे; त्यामुळे केवळ फील्डचे स्लाइस विश्लेषण करताना फ्रेम एन्कोड/डिकोड किंवा रनटाइम सक्तीने समाविष्ट करावे लागत नाही.

## मुख्य वैशिष्ट्ये

- `Encoding` हे `identity`, `zstd`, `br`, `gzip` तसेच कोणतेही `Custom(&'static str)` टोकन दर्शवते. सानुकूल टोकनांची समानता HTTP टोकनच्या केस-इन्सेन्सिटिव्ह तुलनेनुसार ठरवली जाते; मात्र ते अंगभूत प्रकारांशी समान मानले जात नाहीत.
- `parse_content_encoding_buf` एकाच पासमध्ये `Content-Encoding` यादी विश्लेषण करून ती कॉलरच्या स्वतःच्या बफरमध्ये (स्टॅकवरही पुरेशी, शून्य अलोकेशन) ठेवते; टोकन नसलेली मूल्ये, अज्ञात एन्कोडिंग आणि उरलेल्या क्षमतेपेक्षा अधिक लेअर नाकारते; `parse_content_encoding_li` हे `Vec` मध्ये जोडण्यासाठीचे समान प्रवेशबिंदू आहे.
- `negotiate_accept_encoding` RFC 9110 §12.5.3 अंमलबजावणी करते आणि सर्व स्थिती स्टॅकवरच राहतात. अचूक एन्कोडिंग `*` ला व्यापते, `q=0` स्पष्टपणे नाकारते, अवैध `q` असलेली प्रविष्टी वगळते आणि समान वेट असल्यास सर्व्हरच्या `pref_li` क्रमानुसार विजेता निवडले जाते; `*` ला केवळ अधिकार दिला जातो आणि परिणाम नेहमी पसंतीच्या यादीतील एखादा घटक असतो.
- `Codec`, `OneShotEncoder`, `StreamEncoder` आणि `StreamDecoder` या सर्वांचे स्टॅटिक डिस्पॅच केले जाते. `CodecChain` कोणत्याही लेअरचा `NoCodec` च्या समाप्तीपर्यंत संयोग तयार करते आणि त्यासाठी `Box<dyn ...>` ची आवश्यकता नसते.
- `DecodeLimit` अविश्वसनीय बाइट्स एन्कोड/डिकोडरमध्ये प्रवेश करण्यापूर्वी स्लाइडिंग विंडो, संचित आउटपुट आणि नेस्टेड लेअर्सची संख्या मर्यादित करते.
- Zstandard साठी `mzstd` वापरले जाते; `window_log <= 23` स्पष्टपणे लिहिले जाते (RFC 9659 ची 8 MiB कमाल मर्यादा, जी Chrome 123+ आणि Firefox 126+ मध्ये सक्तीची आहे), आणि `ZSTD_e_flush` द्वारे सिंक्रोनस फ्लश चालवले जाते.
- Brotli साठी `brotli` वापरले जाते, ज्याची quality रेंज `0..=11` आणि `lgwin <= 22` आहे; gzip आणि RFC 1950 zlib (`deflate`) सामायिकपणे `flate2` च्या शुद्ध Rust `zlib-rs` बॅकएंडचा वापर करतात. एन्कोड/डिकोड थेट लक्ष्य क्षमतेत लिहिले जाते, त्यामुळे अनावश्यक कॉपी टाळता येते; यात gzip ला अनेक मेम्बर्स समर्थन मिळते आणि सर्व मेम्बर्सना एकच आउटपुट बजेट सामायिक करणे शक्य होते.
- `default-features = false` असल्यास कोणताही कंप्रेशन बॅकएंड लिंक केला जात नाही. `zstd` आणि `br` हे `std` शिवाय बिल्ड करता येतात; `gzip` आणि `deflate` साठी `std` आवश्यक आहे, कारण `flate2` मध्ये `no_std` मोड नाही.

## वापर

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

## इंटरफेस

- एन्कोडिंग टोकन: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (पुनरावृत्त होणारे प्रत्येक फील्ड-मूल्य एकाच बफरमध्ये क्रमाने एकत्र करते).
- नेगोशिएशन: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- एन्कोड/डिकोड Trait: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- स्टॅटिक संयोग: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- मर्यादा: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- अंगभूत अल्गोरिदम (फीचर स्विचनुसार): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` फीचर सक्रिय करणे आवश्यक; डिफॉल्ट नेगोशिएशन यादीत समाविष्ट केलेले नाही).
- त्रुटी: `CompressError`.
