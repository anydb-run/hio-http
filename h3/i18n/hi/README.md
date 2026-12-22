# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) ट्रांसपोर्ट लेयर पर आधारित HTTP/3 और QPACK।

यह crate, RFC 9114 के फ़्रेम, कंट्रोल फ़्लो और द्वि-तरफ़ा रिक्वेस्ट फ़्लो, साथ ही RFC 9204 QPACK की स्टैटिक टेबल और उसी कनेक्शन में सभी रिक्वेस्ट द्वारा साझा की जाने वाली सीमित डायनामिक टेबल लागू करता है। प्रत्येक कनेक्शन केवल एक QUIC कनेक्शन उपयोग करता है; सभी फ़्लो अपने संबंधित कोर पर ही रहते हैं, और रिक्वेस्ट पाथ में न तोही `Arc`, लॉक, `dyn` ऑब्जेक्ट या बॉक्स्ड future मौजूद है।

## प्रदर्शन बेन्चमार्क

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) के डुअल-स्टैक सर्वर के माध्यम से एंड-टू-एंड तुलना। स्थानीय मशीन पर चलाया गया; टर्मिनल में सभी मान वास्तविक माप हैं:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## मुख्य विशेषताएँ

- RFC 9114 के `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` और `MAX_PUSH_ID` फ़्रेम लागू किए गए हैं।
- कंट्रोल फ़्लो का प्रथम फ़्रेम अनिवार्य रूप से `SETTINGS` होना चाहिए; दोहराए गए महत्वपूर्ण सिंगल-डायरेक्शन फ़्लो अस्वीकृत किए जाते हैं, और `GOAWAY` में दिए गए फ़्लो आईडी के आधार पर नई रिक्वेस्ट अस्वीकृत की जाती है।
- क्लाइंट कभी `MAX_PUSH_ID` घोषित नहीं करता; `PUSH_PROMISE` या पुश स्ट्रीम प्राप्त होने पर कनेक्शन `H3_ID_ERROR` से बंद कर दिया जाता है; सर्वर `PUSH_PROMISE` प्राप्त करने पर भी `H3_FRAME_UNEXPECTED` से अस्वीकार करता है।
- अज्ञात फ्रेम प्रकार, GREASE फ्रेम प्रकार और अज्ञात सेटिंग आइटम सुरक्षित रूप से अनदेखे किए जाते हैं; HTTP/2 के आरक्षित फ्रेम नंबरों को `H3_FRAME_UNEXPECTED` से अस्वीकार किया जाता है।
- QPACK स्टैटिक टेबल, प्रीफिक्स पूर्णांक, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) के माध्यम से साझा किए गए Huffman स्ट्रिंग, एन्कोडर और डिकोडर की एक-दिशीय स्ट्रीम, डायनामिक टेबल में प्रविष्टि, प्रतिलिपि, रिंग-आधारित समाप्ति, खंड पुष्टि, स्ट्रीम रद्दीकरण और प्रविष्टि गणना में वृद्धि। गैर-Huffman लंबे फ़ील्ड नाम और फ़ील्ड मान HEADERS फ्रेम बफ़र का सीधा संदर्भ लेते हैं, अब फ़ील्ड-दर-फ़ील्ड प्रतिलिपि नहीं की जाती।
- जब फ़ील्ड खंड के लिए आवश्यक प्रविष्टि गणना अभी तक प्राप्त नहीं हुई होती है, तो विपरीत पक्ष के एन्कोडर स्ट्रीम की प्रतीक्षा की जाती है; एंट्री आते ही तुरंत डिकोड किया जाता है, और यह घोषित ब्लॉक्ड स्ट्रीम सीमा से बंधा रहता है।
- एन्कोडर सेगमेंट पुष्टि के साथ प्राप्त इंसर्शन काउंट को आगे बढ़ाता है, और जब इस काउंट और डायनामिक टेबल एंट्री विंडो का योग उपयोग हो जाता है, तो डायनामिक टेबल में और इंसर्शन नहीं किया जाता; Required Insert Count को पीयर साइड द्वारा रैप-अराउंड मान के रूप में नहीं पढ़ा जाएगा।
- सर्वर और क्लाइंट कनेक्शन प्रकार अनुरोध हेडर, स्ट्रीमिंग अनुरोध बॉडी, ट्रेलर, स्ट्रीमिंग प्रतिक्रिया और `GOAWAY` प्रदान करते हैं।
- सर्वर प्रत्येक अनुरोध स्ट्रीम के लिए अनुरोध हेडर को स्वतंत्र रूप से पार्स करता है; धीमे अनुरोध हेडर बाद में स्वीकृत स्ट्रीमों को बाधित नहीं करते।
- जब अपठित अनुरोध बॉडी या प्रतिक्रिया बॉडी को त्याग दिया जाता है, तो विपरीत पक्ष को `STOP_SENDING` भेजा जाता है और स्ट्रीम तथा कनेक्शन फ़्लो-कंट्रोल कोटा मुक्त किए जाते हैं।
- `read_timeout` केवल एक-दिशीय स्ट्रीम हैंडशेक और अनुरोध या प्रतिक्रिया स्ट्रीम के एकल पठन को सीमित करता है; स्थापित नियंत्रण स्ट्रीम और QPACK स्ट्रीम लंबे समय तक निष्क्रिय रह सकती हैं, इसलिए यह कनेक्शन आइडल टाइमआउट नहीं है।
- `head_timeout` एक पूर्ण हेडर के पठन की शुरुआत (प्रथम बाइट की प्रतीक्षा सहित) से फ़ील्ड डिकोडिंग पूर्ण होने तक की कुल अवधि को सीमित करता है, जिसमें QPACK ब्लॉकिंग प्रतीक्षा भी शामिल है; धीमे या ब्लॉक्ड हेडर लंबे समय तक हेडर कार्य को नहीं रोकते; बॉडी पठन अभी भी केवल `read_timeout` से बंधा है।
- प्रतिक्रिया लेखन अगले चंक की प्रतीक्षा करते समय एक साथ विपरीत पक्ष के `STOP_SENDING` को भी मॉनिटर करता है; स्ट्रीम रद्द होने पर उत्पादक को तुरंत जागृत कर बाहर निकलने के लिए कहा जाता है।
- अनुरोध हेडर को RFC 9114 के अनुसार सत्यापित किया जाता है: हेडर नाम निचले अक्षरों में होने चाहिए, फ़ील्ड मान SP या HTAB से शुरू या समाप्त नहीं हो सकते, प्री-हेडर सामान्य फ़ील्ड से पहले होने चाहिए, प्री-हेडर दोहराए नहीं जा सकते, होप-बाय-होप फ़ील्ड निषिद्ध हैं, और `content-length` की जाँच की जाती है।

## उपयोग

पूर्ण चालू-योग्य उदाहरण के लिए `examples/echo.rs` देखें: यह स्व-हस्ताक्षरित QUIC एंडपॉइंट शुरू करता है, एक अनुरोध संसाधित करता है और प्रतिक्रिया प्रिंट करता है।

QUIC हैंडशेक पूर्ण होने के बाद सर्वर:

```rust
use hio_h3::{H3ConnCfg, H3ServerConn, ResponseHead};

let mut h3 = H3ServerConn::accept(conn, H3ConnCfg::default()).await?;
while let Some(req) = h3.accept_request().await? {
  let (head, mut body, writer) = req.into_part();
  let data = body.read_all(1 << 20).await?;
  writer
    .write_head(ResponseHead::new(200), false)
    .await?;
  writer.write_chunk(&data, true).await?;
}
```

क्लाइंट:

```rust
use hio_h3::{H3ClientConn, H3ConnCfg, HeaderField, RequestHead};
use hio_buf::LocalBuf;

let h3 = H3ClientConn::connect(conn, H3ConnCfg::default()).await?;
let resp = h3
  .request(
    RequestHead {
      method: LocalBuf::from_static(b"POST"),
      scheme: Some(LocalBuf::from_static(b"https")),
      authority: Some(LocalBuf::from_static(b"localhost")),
      path: Some(LocalBuf::from_static(b"/echo")),
      field_li: vec![HeaderField::new(b"x-trace".to_vec(), b"demo".to_vec())],
      content_length: None,
    },
    b"hello",
  )
  .await?;
```

QUIC का TLS कॉन्फ़िगरेशन `alpn_protocols` में `hio_h3::ALPN_H3` सूचीबद्ध करना आवश्यक है।

## इंटरफ़ेस

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`।
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`।
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`।
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`।
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`।
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`।
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`।
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`।
- `H3Setting`: विपरीत पक्ष के `SETTINGS` फ्रेम में सेटिंग।
- `QpackEncoder` और `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`।
- `DynTable`, `STATIC_TABLE` और `static_entry`: डायनामिक टेबल और RFC स्टैटिक एंट्री।
- `HeaderField`, `RequestHead`, `ResponseHead` और `validate_field`: डिकोड किए गए हेडर प्रकारों और फ़ील्ड सिंटैक्स का सत्यापन।
- `response_from_field` और `trailer_from_field`: रिस्पॉन्स हेडर सेगमेंट और ट्रेलर सेगमेंट को पार्स करते हैं; प्रत्येक फ़ील्ड केवल एक बार व्याकरणिक स्कैन होता है, और `content-length` उसी स्कैन के दौरान पार्स होती है।
- `Error`, `Result`, `code` और `ALPN_H3`: त्रुटि प्रकार और प्रोटोकॉल स्थिरांक।
