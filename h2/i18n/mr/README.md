[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![इंग्रजी](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![सोप्रसिद्ध चिनी](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio क्लायंट आणि सर्व्हरसाठी सामायिक HTTP/2 लाइन-फॉर्मॅट प्रिमिटिव्ह.

यात दोन्ही बाजूंनी समान ठेवणे आवश्यक असलेले भाग एकत्र ठेवले आहेत: RFC 7541 HPACK, RFC 9113 फ्रेम एन्कोडिंग-डिकोडिंग, तसेच सिंगल-कोरवरील जनरेशन ब्रॉडकास्ट गेट. बफरसाठी एकसमान `hio_buf::LocalBuf` वापरले जाते; डिकोड केलेले फील्ड आणि फ्रेम पेलोड ट्रान्समिशन रीड विंडोच्या दिशेने शीर्षित असतात, आता कॉपी केली जात नाही. मॉड्यूल्स परस्पर स्वतंत्र असल्यामुळे कॉलरला केवळ आवश्यक भाग इम्पोर्ट करावे लागतात.

## मुख्य वैशिष्ट्ये

- HPACK स्टॅटिक टेबल कंपाइल-टाइमवर तयार केले जाते; वारंवार वापरल्या जाणाऱ्या फील्ड्सच्या एन्कोडिंगसाठी केवळ एकदा टेबल-लुकअप करून मॅचिंग होते—स्कॅनिंग किंवा अलोकेशन नसते.
- Huffman टेबल `hio_http_base` मधून येते; डिकोडिंगसाठी 12-बिट फास्ट टेबलद्वारे एकदाच एक किंवा दोन सिम्बल डिकोड होतात, तर लांब कोडसाठी मानक बिट-वाइज डिकोडिंगवर परतले जाते; पॅडिंग बिट्स, अंतर्निहित EOS आणि एक्सपॅन्शनची कमाल मर्यादा यांची तपासणी केली जाते.
- डायनॅमिक टेबलमध्ये एंट्रीचे बाइट्स एका `LocalBufMut` मध्ये केंद्रित केले जातात; केवळ डिस्क्रिप्टरसाठी रिंग इंडेक्स राखले जाते. नावांच्या हॅश चेनमुळे अचूक मॅचिंग आणि केवळ नावाचे मॅचिंग—दोन्हींसाठी एकच ट्रॅव्हर्सल पुरेसे ठरते.
- कॉलरची कमाल मर्यादा ओलांडली तरी डिकोडर संपूर्ण हेडर ब्लॉक कन्झ्यूम करतो, ज्यामुळे सामायिक डायनॅमिक टेबल समोरच्या बाजूशी सिंकमध्ये राहते; मर्यादा ओलांडल्यास केवळ संबंधित स्ट्रीमच फेल होते.
- फ्रेम रीडर एकच रीड विंडो पुनःवापरतो; पूर्ण फ्रेम थेट विंडो व्ह्यूमध्ये विभागली जाते. छोट्या फ्रेम्समुळे रीडची संख्या वाढत नाही आणि स्वतंत्र अलोकेशनही केले जात नाही.
- जनरेशन ब्रॉडकास्ट गेट `Cell<u64>` वापरून जनरेशन नोंदवतो; वेटिंग करणाऱ्यांना आधी जनरेशन बदलून नंतर रजिस्टर करावे लागते, त्यामुळे तपासणी आणि रजिस्ट्रेशनदरम्यान घडलेले स्टेट बदल जाणार नाहीत.
- प्रत्येक वेटिंग स्वतंत्र नोड धारण करते; एकाच टास्क वकनरला सामायिक करणाऱ्या अनेक वेटिंग्स एकमेकांना वकन किंवा कॅन्सल करत नाहीत.
- केवळ `hio_buf`, `hio_sync` आणि `hio_trait` वर अवलंबून असते; कोणत्याही विशिष्ट ट्रान्समिशन किंवा इव्हेंट लूपशी बंधित नाही.

## वापर

तीनही मॉड्यूल्स स्वतंत्रपणे इम्पोर्ट करता येतात. एक फ्रेम वाचणे:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx हे कोणतेही AsyncReadRent ट्रान्समिशन आहे.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id आणि frame.payload
}
```

रिक्वेस्ट हेडर ब्लॉक डिकोड करणे:

```rust
use hio_h2::hpack::HpackDecoder;

// raw हा संपूर्ण हेडर ब्लॉक असलेला LocalBuf आहे.
let mut dec = HpackDecoder::new();
// max_list_size म्हणजे RFC 9113 च्या 6.5.2 मधील header list size.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name आणि field.val हे LocalBuf व्ह्यूज आहेत.
  }
}
```

एक फील्ड एन्कोड करणे:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

सामायिक स्टेट बदलाची वाट पाहणे:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## इंटरफेस

- `frame`: `Frame` आणि `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, तसेच फ्रेम प्रकार, फ्लॅग, एरर कोड, सेटिंग आणि आकारासंबंधी स्थिरांक.
- `head`:`PendingHead`, `HeadFragErr` आणि `MAX_EMPTY_FRAG` यांचा वापर करून, बाइट मर्यादा आणि रिकाम्या फ्रेम बजेटनुसार `CONTINUATION` हेडर ब्लॉकांचं वाढीव जोडणं.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` आणि `ENTRY_OVERHEAD`; ट्रेलरची तपासणी `trailer_ok` द्वारे; Huffman एन्कोडिंग-डिकोडिंग `hio_http_base` मधून पुनर्निर्यात केले जाते: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` आणि `wait`.
- `mux`: क्लायंट आणि सर्व्हरमध्ये सामायिक कनेक्शन मल्टीप्लेक्सिंग स्टेट मशीन (`conn::{Conn, Slot, Role, Fail}`), रिसीव्ह विंडो आणि क्रेडिट मोजमाप (`flow::{ConnFlow, StreamFlow}`), स्ट्रीम ओळख स्पेस (`id::StreamId`), आउटगोइंग फ्रेम क्यू (`out::{Out, MAX_PENDING_CTRL}`), बॅच राइटिंग कार्ये (`pump::{Writer, write_pump}`, `Unsupported` ची स्वयंचलित अनुक्रमिक माघार समर्थित) आणि फ्लो-कंट्रोल बॉडी पाठवणी (`send::{Env, SendSlot, SendEnd, send_body}`).
