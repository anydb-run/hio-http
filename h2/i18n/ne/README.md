[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![सरलीकृत चिनियाँ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio क्लाइन्ट र सर्भरले साझा गर्ने HTTP/2 लाइन-फर्म्याट प्रिमिटिभ।

यसले दुवै पक्षले समान राख्नुपर्ने भागहरूलाई एउटै ठाउँमा राख्छ: RFC 7541 HPACK, RFC 9113 फ्रेम एन्कोडिङ/डिकोडिङ, र एकल-कोरमा जनरेसन ब्रोडकास्ट गेट। बफरका लागि सार्वभौमिक रूपमा `hio_buf::LocalBuf` प्रयोग गरिन्छ; डिकोड गरिएका फिल्ड र फ्रेम पेलोडले ट्रान्समिसन रिड विन्डोलाई सङ्केत गर्छन्, अब कुनै प्रतिलिपि गरिँदैन। मोड्युलहरू एकअर्काबाट स्वतन्त्र हुन्छन् र कलरले आवश्यक भाग मात्र समावेश गर्छ।

## मुख्य विशेषताहरू

- HPACK स्थिर तालिका कम्पाइल समयमै उत्पन्न हुन्छ; सामान्यतया प्रयोग हुने फिल्डको एन्कोडिङका लागि एकपटक मात्र तालिका-खोजी र मिलान गरिएकाले स्क्यानिङ वा आवंटन आवश्यक पर्दैन।
- Huffman तालिका `hio_http_base` बाट आउँछ; डिकोडिङमा १२-बिट द्रुत तालिकाले एकैपटक एकदेखि दुईवटा सिम्बल डिकोड गर्छ, लामा कोडका लागि मानक अनुसार एक-एक बिट डिकोडिङमा फर्किन्छ; प्याडिङ बिट, अन्तर्निहित EOS र विस्तारको अधिकतम सीमा सबै जाँच गरिन्छन्।
- डायनामिक तालिकाले इन्ट्रीका बाइटहरूलाई एउटा `LocalBufMut` मा केन्द्रित गर्छ र डिस्क्रिप्टरका लागि मात्र रिङ इन्डेक्स कायम राख्छ; नामको ह्यास चेनले सटीक मिलान र केवल नामको मिलान दुवैका लागि एकपटकको ट्राभर्सल मात्र चाहिन्छ।
- डिकोडरले कलरको अधिकतम सीमा नाघे पनि पूर्ण हेडर ब्लक खपत गरिरहन्छ, जसले साझा डायनामिक तालिका र प्रतिपक्षलाई सिङ्कमा राख्छ; सीमा नाघ्दा सम्बन्धित स्ट्रिम मात्र असफल हुन्छ।
- फ्रेम रिडरले एउटै रिड विन्डो पुनःप्रयोग गर्छ; पूर्ण फ्रेमलाई सिधै विन्डोको भ्युमा विभाजन गरिन्छ, साना फ्रेमले रिडको सङ्ख्या बढाउँदैनन् र छुट्टै आवंटन पनि गर्दैनन्।
- जनरेसन ब्रोडकास्ट गेटले `Cell<u64>` मार्फत जनरेसन दर्ज गर्छ; प्रतीक्षारतहरूले पहिले जनरेसन प्रतिस्थापन गरेर पछि दर्ता गर्छन्, त्यसैले जाँच र दर्ताबीच भएका अवस्थागत परिवर्तनले जगाउने सूचना हराउँदैन।
- हरेक प्रतीक्षा आफ्नो छुट्टै नोड राख्छ; एउटै टास्क वकअपर साझा गर्ने धेरै प्रतीक्षाहरू एकअर्कालाई जगाउँदैनन् वा रद्द गर्दैनन्।
- यसले केवल `hio_buf`, `hio_sync` र `hio_trait` मा निर्भर गर्छ, कुनै विशिष्ट ट्रान्समिसन वा इभेन्ट लूपसँग बाँधिएको छैन।

## प्रयोग

तीनवटै मोड्युल छुट्टाछुट्टै समावेश गर्न सकिन्छ। एउटा फ्रेम पढ्न:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx कुनै पनि AsyncReadRent ट्रान्समिसन हो।
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id र frame.payload
}
```

अनुरोध हेडर ब्लक डिकोड गर्न:

```rust
use hio_h2::hpack::HpackDecoder;

// raw पूर्ण हेडर ब्लकको LocalBuf हो।
let mut dec = HpackDecoder::new();
// max_list_size भनेको RFC 9113 को 6.5.2 मा उल्लिखित header list size हो।
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name र field.val LocalBuf भ्यु हुन्।
  }
}
```

एउटा फिल्ड एन्कोड गर्न:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

साझा अवस्थाको परिवर्तन प्रतीक्षा गर्न:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## इन्टरफेस

- `frame`: `Frame` र `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, साथै फ्रेम प्रकार, फ्ल्याग, त्रुटि कोड, सेटिङ पहिचानक र आकारका स्थिराङ्कहरू।
- `head`：`PendingHead`、`HeadFragErr` र `MAX_EMPTY_FRAG` — बाइट सीमा र खाली फ्रेम बजेटअनुसार `CONTINUATION` मा फैलिएका हेडर ब्लकहरूलाई बढाबढीको रूपमा जोड्छ।
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` र `ENTRY_OVERHEAD`, ट्रेलर जाँच `trailer_ok`, र `hio_http_base` बाट पुनःरपोर्ट गरिएका Huffman एन्कोडिङ/डिकोडिङ फलनहरू: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`।
- `gate`: `Gate::new`, `ver`, `bump` र `wait`।
- `mux`：क्लाइन्ट र सर्भरले साझा गर्ने कनेक्सन मल्टिप्लेक्सिङ स्टेट मेसिन (`conn::{Conn, Slot, Role, Fail}`), रिसिभिङ विन्डो र क्रेडिट मापन (`flow::{ConnFlow, StreamFlow}`), स्ट्रिम पहिचान स्पेस (`id::StreamId`), आउटगोइङ फ्रेम कतार (`out::{Out, MAX_PENDING_CTRL}`), ब्याच राइट कार्य (`pump::{Writer, write_pump}`, `Unsupported` को लागि स्वचालित क्रमगत फिर्ता समर्थनसहित), र फ्लो-कन्ट्रोल बडी पठाइ (`send::{Env, SendSlot, SendEnd, send_body}`)।
