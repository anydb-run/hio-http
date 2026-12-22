[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![इंग्रजी](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![सोपीकरणी चिनी](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio क्लायंट आणि सर्व्हर यांसाठी सामायिक HTTP/1.1 बाइट-स्तरीय फ्रेमिंग.

दोन्ही दिशांत एकच लाइन-फॉरमॅट पार्स केले जाते; त्यामुळे सुरक्षेच्या दृष्टीने संवेदनशील पार्सिंग कर्नेलची एकच प्रत राखली जाते: फील्ड-लाइन विभाजन, प्रीरीड विंडो, chunked ट्रान्सफर डिकोडिंग आणि कनेक्शन/फ्रेमिंग फील्ड्सचे फोल्डिंग. RFC 9110 टोकन तालिका आणि कंट्रोल-बाइट स्कॅनिंग [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) मधून घेतली असून ती HTTP/2 आणि HTTP/3 सोबत सामायिक आहे. प्रत्येक प्रोटोकॉल-स्तर केवळ स्वतःची स्टार्टिंग लाइन, दिशा-धोरण आणि एरर मॅपिंग राखतो.

## मुख्य वैशिष्ट्ये

- सामायिक कंट्रोल-बाइट स्कॅनिंग मशीन-वर्डच्या आधारे एका वेळी आठ बाइट्सचे निर्धारण करते; टोकन तालिका कम्पायल-टाइम वर तयार केली जाते.
- फील्ड-नावे आणि फील्ड-मूल्ये ही रीड विंडोवरील बाइट-अंतरालच असतात; फील्ड विभाजन करताना मजकूर कॉपी केला जात नाही.
- रीड विंडो केवळ आधीच वापरलेल्या स्थानापर्यंत पुढे सरकते, बाइट्स हलवले जात नाहीत; संपूर्ण हेडर एकाच ब्लॉकमध्ये झिरो-कॉपी व्ह्यूजमध्ये विभाजन होते.
- एकमेव इन्क्रीमेंटल हेडर स्कॅनर लाइन कर्सर, CRLF आणि रिकाम्या लाइनची ओळख, फील्ड-संख्या तसेच दोन कमाल-मर्यादा जतन करतो; क्लायंट आणि सर्व्हर केवळ स्टार्टिंग लाइन, दिशा-धोरण आणि एरर-रचना पुरवतात.
- `Connection`, `Content-Length` आणि `Transfer-Encoding` या फील्ड्सचे फोल्डिंग या crate मध्ये एकदाच राबवले जाते; दोन्ही बाजू केवळ पुनरावृत्तीची लांबी आणि अज्ञात coding साठीचे धोरण निवडतात.
- chunked डिकोडर केवळ स्टेट-मशीन जतन करतो; रीड विंडो, ट्रान्सफर आणि टाइमआउट कनेक्शनद्वारे पुरवले जातात.
- एकच एरर प्रकार स्मगलिंग, प्रोटोकॉल, फील्ड, मर्यादा-उल्लंघन, EOF, टाइमआउट आणि ट्रान्सफर-अपयश यांत फरक करतो; दोन्ही बाजू स्वतःच्या एररमध्ये मॅप करतात.
- केवळ `hio_buf`, `hio_exec` आणि `hio_trait` वर अवलंबून असते; कोणत्याही विशिष्ट ट्रान्सफर किंवा इव्हेंट-लूपशी बांधलेली नाही.

## वापर

एका लाइनमधील फील्ड्स विभाजन:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name आणि field.val इनपुट बाइट्सचे बोरो करतात.
```

कोणत्याही `AsyncReadRent` ट्रान्सफरवर हेडर वाचा, त्यानंतर chunked बॉडी वाचा:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// संपूर्ण हेडर समाविष्ट होईपर्यंत रीड विंडो भरत राहा, मग हेडर बाहेर काढा.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // बाइट्स कॉलरला द्या आणि नंतर ते वापरा.
  body.consume(cnt);
}
```

## इंटरफेस

- व्याकरण: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- अंतराल: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- फ्रेमिंग फोल्डिंग: `Framing`, `FramingErr`, `ContentLenPolicy`.
- रीड विंडो: `Recv`.
- हेडर स्कॅनिंग: `HeadScan`, `HeadLine`.
- बॉडी: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- एरर: `FrameErr`, `TXT_BARE_LF`, तसेच क्लायंट आणि सर्व्हर यांसाठी सामायिक `text` मजकूर.
