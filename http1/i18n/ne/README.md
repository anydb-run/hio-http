[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![सरल चीनी](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio क्लाइन्ट र सर्भरले साझा गर्ने HTTP/1.1 बाइट-स्तरीय फ्रेमिङ।

दुवै दिशामा एउटै लाइन-फर्म्याट विश्लेषण हुन्छ, त्यसैले सुरक्षा-संवेदनशील विश्लेषण कर्नेल एउटा मात्र राखिएको छ: फिल्ड-लाइन विभाजन, अगाडिपढ्ने विन्डो, chunked ट्रान्सफर डिकोडिङ र कनेक्सन/फ्रेमिङ फिल्ड फोल्डिङ। RFC 9110 टोकन तालिका र कन्ट्रोल बाइट स्क्यान [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) बाट लिइएको हो, जुन HTTP/2, HTTP/3 सँग साझा छ। प्रत्येक प्रोटोकल तहले आफ्नै स्टार्ट लाइन, दिशा नीति र त्रुटि म्यापिंग मात्र राख्छ।

## मूल विशेषताहरू

- साझा कन्ट्रोल बाइट स्क्यानले मेसिन वर्ड अनुसार एकैपटक आठ बाइट निर्णय गर्छ, टोकन तालिका कम्पाइल समयमा उत्पन्न गरिन्छ।
- फिल्ड नाम र फिल्ड मान दुवै पढ्ने विन्डोमाका बाइट अन्तराल हुन्; फिल्ड विभाजन गर्दा सामग्री प्रतिलिपि हुँदैन।
- पढ्ने विन्डोले खपत भइसकेको स्थान मात्र अघि बढाउँछ, बाइट सार्दैन; पूरा हेडर सिधै एउटै ब्लकको शून्य-कपी भ्यूमा विभाजन हुन्छ।
- एकमै वृद्धिवादी हेडर स्क्यानरले लाइन कर्सर, CRLF र खाली लाइन पहिचान, फिल्ड गणना र दुईवटा सीमा राख्छ; क्लाइन्ट र सर्भरले स्टार्ट लाइन, दिशा नीति र त्रुटि निर्माण मात्र उपलब्ध गराउँछन्।
- `Connection`、`Content-Length` र `Transfer-Encoding` को फिल्ड फोल्डिङ यो crate मा एकपटक मात्र कार्यान्वयन गरिएको छ; दुवै छेउले दोहो्रिएको लम्बाइ र अज्ञात coding को नीति मात्र छान्छन्।
- chunked डिकोडरले केवल स्टेट मेसिन राख्छ; पढ्ने विन्डो, ट्रान्सफर र टाइमआउट कनेक्सनले उपलब्ध गराउँछ।
- एकमै त्रुटि प्रकारले स्मगलिंग, प्रोटोकल, फिल्ड, सीमा-उल्लंघन, EOF, टाइमआउट र ट्रान्सफर विफलता छुट्याउँछ; दुवै छेउले आफ्नै त्रुटिमा म्याप गर्छन्।
- केवल `hio_buf`、`hio_exec` र `hio_trait` मा निर्भर छ, कुनै विशिष्ट ट्रान्सफर वा इभेन्ट लूपसँग बाँधिँदैन।

## प्रयोग

एउटा लाइनका फिल्डहरू विभाजन गर्नुहोस्:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name र field.val ले इनपुट बाइटहरू उधारो लिन्छन्।
```

कुनै पनि `AsyncReadRent` ट्रान्सफरमा हेडर पढ्नुहोस्, त्यसपछि chunked मूलभाग पढ्नुहोस्:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// पूरा हेडर समावेश हुनसम्म पढ्ने विन्डो निरन्तर भर्नुहोस्, त्यसपछि हेडर निष्कासन गर्नुहोस्।
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // बाइटहरू कलरलाई दिनुहोस्, अनि खपत गर्नुहोस्।
  body.consume(cnt);
}
```

## इन्टरफेस

- व्याकरण: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`।
- अन्तराल: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`।
- फ्रेमिङ-सङ्कुचन: `Framing`, `FramingErr`, `ContentLenPolicy`。
- पढाइ विन्डो: `Recv`।
- हेडर स्क्यान: `HeadScan`, `HeadLine`।
- बडी: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`।
- त्रुटि: `FrameErr`, `TXT_BARE_LF`, र क्लाइन्ट-सर्भर साझा `text` पाठहरू।
