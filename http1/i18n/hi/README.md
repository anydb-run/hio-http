[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![सरल चीनी](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio क्लाइंट और सर्वर द्वारा साझा किया जाने वाला HTTP/1.1 बाइट-लेयर फ़्रेमिंग।

दोनों दिशाएँ एक ही वायर फ़ॉर्मैट को पार्स करती हैं, इसलिए सुरक्षा-संवेदनशील पार्सिंग कर्नेल की केवल एक प्रति रखी जाती है: फ़ील्ड लाइन विभाजन, प्री-रीड विंडो, chunked ट्रांसमिशन डिकोडिंग और कनेक्शन/फ़्रेमिंग फ़ील्ड फ़ोल्डिंग। RFC 9110 token तालिका और कंट्रोल बाइट स्कैनिंग [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) से आती है, जो HTTP/2 और HTTP/3 के साथ साझा है। प्रत्येक प्रोटोकॉल लेयर केवल अपनी स्टार्ट लाइन, दिशा नीति और त्रुटि मैपिंग रखती है।

## मुख्य विशेषताएँ

- साझा कंट्रोल बाइट स्कैनिंग मशीन शब्द के अनुसार एक बार में आठ बाइट जाँचती है, token तालिका कंपाइल समय पर बनाई जाती है।
- फ़ील्ड नाम और फ़ील्ड मान दोनों रीड विंडो पर बाइट अंतराल हैं, फ़ील्ड विभाजित करने में सामग्री की प्रतिलिपि नहीं होती।
- रीड विंडो केवल उपभुक्त स्थिति को आगे बढ़ाती है और बाइट्स को स्थानांतरित नहीं करती, पूर्ण हेडर सीधे उसी ब्लॉक के ज़ीरो-कॉपी व्यू में विभाजित किया जाता है।
- एकमात्र इंक्रीमेंटल हेडर स्कैनर लाइन कर्सर, CRLF और खाली पंक्ति का निर्धारण, फ़ील्ड गणना और दो सीमाएँ रखता है, क्लाइंट और सर्वर केवल स्टार्ट लाइन, दिशा नीति और त्रुटि निर्माण प्रदान करते हैं।
- `Connection`, `Content-Length` और `Transfer-Encoding` की फ़ील्ड फ़ोल्डिंग इस crate में एक बार लागू होती है, दोनों सिरे केवल दोहराई गई लंबाई और अज्ञात coding की नीति चुनते हैं।
- chunked डिकोडर केवल स्टेट मशीन रखता है, रीड विंडो, ट्रांसमिशन और टाइमआउट कनेक्शन द्वारा प्रदान किए जाते हैं।
- एक ही त्रुटि प्रकार स्मगलिंग, प्रोटोकॉल, फ़ील्ड, सीमा-अतिक्रमण, EOF, टाइमआउट और ट्रांसमिशन विफलता में अंतर करता है, दोनों पक्ष अपनी-अपनी त्रुटियों में मैप करते हैं।
- केवल `hio_buf`, `hio_exec` और `hio_trait` पर निर्भर करता है, किसी विशिष्ट ट्रांसमिशन या इवेंट लूप से बंधा नहीं है।

## उपयोग

एक पंक्ति के फ़ील्ड को विभाजित करें:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name और field.val इनपुट बाइट्स को उधार लेते हैं।
```

किसी भी `AsyncReadRent` ट्रांसमिशन पर हेडर पढ़ें, फिर chunked बॉडी पढ़ें:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// रीड विंडो को तब तक भरते रहें जब तक उसमें पूरा हेडर न आ जाए, फिर हेडर को काट लें।
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // बाइट्स को कॉलर को सौंपें, फिर उन्हें उपभुक्त करें।
  body.consume(cnt);
}
```

## इंटरफ़ेस

- व्याकरण: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`।
- अंतराल: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`।
- फ़्रेमिंग फ़ोल्डिंग: `Framing`, `FramingErr`, `ContentLenPolicy`।
- रीड विंडो: `Recv`।
- हेडर स्कैनिंग: `HeadScan`, `HeadLine`।
- बॉडी: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`।
- त्रुटियाँ: `FrameErr`, `TXT_BARE_LF`, और क्लाइंट तथा सर्वर द्वारा साझा किया जाने वाला `text` टेक्स्ट।
