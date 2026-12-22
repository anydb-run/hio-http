[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![सरलीकृत चीनी](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio क्लाइंट और सर्वर दोनों द्वारा साझा किए जाने वाले HTTP/2 लाइन-फ़ॉर्मेट प्रिमिटिव।

यह उन हिस्सों को एक साथ रखता है जिन्हें दोनों पक्षों को समान रखना अनिवार्य है: RFC 7541 HPACK, RFC 9113 फ़्रेम एन्कोडिंग-डिकोडिंग, और सिंगल-कोर पर जनरेशन ब्रॉडकास्ट गेट। बफ़र के लिए समान रूप से `hio_buf::LocalBuf` का उपयोग किया जाता है; डिकोड किए गए फ़ील्ड और फ़्रेम पेलोड ट्रांसमिशन रीड विंडो की ओर संदर्भित करते हैं, अब कोई कॉपी नहीं होती। मॉड्यूल एक-दूसरे से स्वतंत्र हैं; कॉलर केवल आवश्यक हिस्से ही शामिल करता है।

## प्रमुख विशेषताएँ

- HPACK स्टैटिक टेबल कंपाइल-टाइम पर जनरेट होती है; सामान्य रूप से उपयोग किए जाने वाले फ़ील्ड के एन्कोडिंग के लिए केवल एक बार टेबल-लुकअप और मिलान की आवश्यकता होती है—कोई स्कैनिंग नहीं, कोई एलोकेशन नहीं।
- Huffman टेबल `hio_http_base` से आती है; डिकोडिंग के लिए 12-बिट फ़ास्ट टेबल एक बार में एक से दो सिंबल डिकोड करती है, जबकि लंबे कोड के लिए मानक बिट-वार डिकोडिंग पर फ़ॉलबैक होता है; पैडिंग बिट्स, इनलाइन EOS और अनपैकिंग सीमा की सत्यापन की जाती है।
- डायनामिक टेबल एंट्री बाइट्स को एक ही `LocalBufMut` में केंद्रित करती है, और केवल डिस्क्रिप्टर के लिए रिंग इंडेक्स बनाए रखती है; नाम हैश चेन के कारण सटीक मिलान और केवल-नाम मिलान दोनों के लिए केवल एक ट्रैवर्सल की आवश्यकता होती है।
- डिकोडर कॉलर की सीमा से अधिक होने पर भी पूरे हेडर ब्लॉक को उपभोग करता है, जिससे साझा डायनामिक टेबल का विरोधी पक्ष के साथ सिंक बना रहता है; सीमा पार होने पर केवल संबंधित स्ट्रीम विफल होती है।
- फ़्रेम रीडर एक ही रीड विंडो का पुन: उपयोग करता है; पूर्ण फ़्रेम को सीधे विंडो व्यू में विभाजित किया जाता है, छोटे फ़्रेम रीड की संख्या नहीं बढ़ाते और न ही अलग से एलोकेट करते हैं।
- जनरेशन ब्रॉडकास्ट गेट `Cell<u64>` का उपयोग करके जनरेशन रिकॉर्ड करता है; प्रतीक्षा करने वाला पहले जनरेशन को प्रतिस्थापित करता है और फिर पंजीकरण करता है, जिससे जाँच और पंजीकरण के बीच हुए स्टेट परिवर्तनों से वेक-अप नष्ट नहीं होता।
- प्रत्येक प्रतीक्षा एक स्वतंत्र नोड रखती है; एक ही टास्क वेकर को साझा करने वाले कई प्रतीक्षा करने वाले एक-दूसरे को वेक या कैंसिल नहीं करते।
- यह केवल `hio_buf`, `hio_sync` और `hio_trait` पर निर्भर करता है, और किसी विशिष्ट ट्रांसमिशन या इवेंट लूप से बंधा नहीं है।

## उपयोग

तीनों मॉड्यूल को अलग-अलग इम्पोर्ट किया जा सकता है। एक फ़्रेम पढ़ना:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx कोई भी AsyncReadRent ट्रांसमिशन है।
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id और frame.payload
}
```

अनुरोध हेडर ब्लॉक को डिकोड करना:

```rust
use hio_h2::hpack::HpackDecoder;

// raw पूरा हेडर ब्लॉक LocalBuf है।
let mut dec = HpackDecoder::new();
// max_list_size यानी RFC 9113 6.5.2 का header list size है।
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name और field.val LocalBuf व्यू हैं।
  }
}
```

एक फ़ील्ड को एन्कोड करना:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

साझा स्टेट परिवर्तन की प्रतीक्षा करना:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## इंटरफ़ेस

- `frame`: `Frame` और `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, साथ ही फ़्रेम प्रकार, फ़्लैग, त्रुटि कोड, सेटिंग आईडेंटिफ़ायर और साइज़ कॉन्स्टेंट।
- `head`：`PendingHead`、`HeadFragErr` और `MAX_EMPTY_FRAG` — बाइट सीमा और खाली फ्रेम बजट के अनुसार `CONTINUATION` पर फैले हेडर ब्लॉक को बढ़तवार जोड़ा जाता है।
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` और `ENTRY_OVERHEAD`, ट्रेलर सेक्शन सत्यापन `trailer_ok`, Huffman एन्कोडिंग-डिकोडिंग `hio_http_base` से री-एक्सपोर्ट की जाती है: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`।
- `gate`: `Gate::new`, `ver`, `bump` और `wait`।
- `mux`：क्लाइंट और सर्वर के साझा कनेक्शन मल्टीप्लेक्सिंग स्टेट मशीन (`conn::{Conn, Slot, Role, Fail}`), रिसीव विंडो और क्रेडिट मापन (`flow::{ConnFlow, StreamFlow}`), स्ट्रीम पहचान स्थान (`id::StreamId`), आउटबाउंड फ्रेम कतार (`out::{Out, MAX_PENDING_CTRL}`), बैच राइट टास्क (`pump::{Writer, write_pump}`, `Unsupported` के लिए स्वचालित क्रमिक रोलबैक सपोर्ट) और फ्लो-कंट्रोल्ड बॉडी सेंडिंग (`send::{Env, SendSlot, SendEnd, send_body}`)।
