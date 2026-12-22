# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) सञ्चार तहमा आधारित HTTP/3 र QPACK कार्यान्वयन।

crate ले RFC 9114 का फ्रेम, नियन्त्रण स्ट्रिम र द्विदिशीय अनुरोध स्ट्रिम, तथा RFC 9204 QPACK को स्थिर तालिका र एउटै कनेक्सनभित्र सबै अनुरोधले साझा गर्ने सीमित गतिशील तालिका कार्यान्वयन गर्दछ। प्रत्येक कनेक्सनले एक मात्र QUIC कनेक्सन प्रयोग गर्छ, सबै स्ट्रिमहरू आफ्नो सम्बन्धित थ्रेडमा रहन्छन्, र अनुरोध पथमा `Arc`, लक, `dyn` वस्तु वा बक्स्ड फ्युचर हुँदैनन्।

## प्रदर्शन प्रमाणांकन

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) को द्वि-स्ट्याक सर्भर मार्फत सिरदेखिसिर (end-to-end) तुलना गरिएको छ। यस मेसिनमा चलाइएको, टर्मिनलमाका संख्याहरू सबै वास्तविक मापन हुन्:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## मुख्य विशेषताहरू

- RFC 9114 का `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` र `MAX_PUSH_ID` फ्रेम कार्यान्वयन गर्दछ।
- नियन्त्रण स्ट्रिमको पहिलो फ्रेम `SETTINGS` हुनुपर्छ, दोहोरो महत्त्वपूर्ण एकदिशीय स्ट्रिम अस्वीकार गरिन्छ, र `GOAWAY` माको स्ट्रिम नम्बर अनुसार नयाँ अनुरोध अस्वीकार गरिन्छ।
- क्लाइन्ट कसैपनि `MAX_PUSH_ID` घोषणा गर्दैन, `PUSH_PROMISE` वा पुश्ड स्ट्रिम पाएमा `H3_ID_ERROR` ले कनेक्सन बन्द गर्छ; सर्भरले `PUSH_PROMISE` पाए पनि `H3_FRAME_UNEXPECTED` ले अस्वीकार गर्छ।
- अज्ञात फ्रेम प्रकार, GREASE फ्रेम प्रकार र अज्ञात सेटिङ्गहरू सुरक्षित रूपमा बेवास्ता गरिन्छन्; HTTP/2 ले सुरक्षित गरेको फ्रेम नम्बर `H3_FRAME_UNEXPECTED` ले अस्वीकार गरिन्छ।
- QPACK स्थिर तालिका, प्रिफिक्स पूर्णांक, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) मार्फत साझा हुने Huffman स्ट्रिङ, एन्कोडर र डिकोडर एकदिशीय स्ट्रिम, गतिशील तालिकामा प्रविष्टि, प्रतिलिपी, चक्रीय विलोपन, खण्ड पुष्टि, स्ट्रिम रद्दीकरण र प्रविष्टि गणक वृद्धि। Huffman नभएका लामा फिल्ड नाम र फिल्ड मूल्यहरू सिधै HEADERS फ्रेम बफरलाई उल्लेख गर्छन्, फिल्ड-प्रति-फिल्ड प्रतिलिपी हुँदैन।
- फिल्ड खण्डलाई आवश्यक प्रविष्टि गणक अझ नआइरहेमा, प्रतिपक्षको एन्कोडर स्ट्रिम पर्खिन्छ, प्रविष्टि आउनेबित्तिकै तुरुन्तै डिकोड हुन्छ, र घोषित ब्लक स्ट्रिम सीमाको अवलम्बनमा हुन्छ।
- इनकोडरले सेगमेन्ट पुष्टिअनुसार प्राप्त इनसेरट काउन्ट अगाडि बढाउँछ, र उक्त काउन्ट जोडेर गतिशील टेबल प्रविष्टि विण्डो सकिएपछि गतिशील टेबलमा अगाडि प्रविष्टि गर्दैन, Required Insert Count विपक्षीले wraparound मानको रूपमा पढ्दैन।
- सर्भर र क्लाइन्ट कनेक्सन प्रकारहरूले अनुरोध हेडर, स्ट्रिमिङ अनुरोध बडी, ट्रेइलर, स्ट्रिमिङ प्रतिक्रिया र `GOAWAY` प्रदान गर्छन्।
- सर्भरले प्रत्येक अनुरोध स्ट्रिमका लागि अनुरोध हेडर स्वतन्त्र रूपमा विश्लेषण गर्छ, ढिलो अनुरोध हेडरले पछि स्वीकृत स्ट्रिमहरूलाई अवरोधित गर्दैन।
- पुरै नपढिएको अनुरोध बडी वा प्रतिक्रिया बडी हटाइँदा, प्रतिपक्षलाई `STOP_SENDING` पठाइन्छ, स्ट्रिम र कनेक्सन प्रवाह नियन्त्रण कोटा खाली गरिन्छ।
- `read_timeout` ले एकदिशीय स्ट्रिम हाँसह्यान्डशक र अनुरोध वा प्रतिक्रिया स्ट्रिमको एक्लै पढाइलाई मात्र संकेत गर्छ; स्थापित नियन्त्रण स्ट्रिम र QPACK स्ट्रिम दीर्घकालीन मौन रहन सक्छन्, त्यसैले यो कनेक्सन उन्मुक्त (idle) टाइमआउट होइन।
- `head_timeout` ले एउटा पूरा हेडर पढ्न सुरु (पहिलो बइट पर्खने समेत) देखि फिल्ड डिकोडिङ सम्पन्न हुनेसम्मको कुल समयलाई, QPACK ब्लकिङ पर्खने समेत, संकेत गर्छ; ढिलो वा अवरोधित हेडरले हेडर कार्यलाई दीर्घकालीन ओग्ट्दैन; बडी पढाइमा अझै `read_timeout` नै संकेत हुन्छ।
- प्रतिक्रिया लेखनले अर्को ब्लक पर्ख्दा प्रतिपक्षको `STOP_SENDING` समेत अनुसरण गर्छ, स्ट्रिम रद्दीकृत हुँदा उत्पादकलाई तुरुन्तै जागाएर सकिने गर्छ।
- अनुरोध हेडर RFC 9114 अनुसार प्रमाणीकरण गरिन्छ: हेडर नाम न्यून अक्षरमा हुनुपर्छ, फिल्ड मूल्य SP वा HTAB ले सुरु वा समाप्त हुन मिल्दैन, pseudo-head सामान्य फिल्डको अगाडि हुनुपर्छ, pseudo-head दोहोरो हुन मिल्दैन, hop-by-hop फिल्ड प्रतिबन्धित छ, र `content-length` परीक्षण गरिन्छ।

## प्रयोग

पूरा चलाउन मिल्ने उदाहरण `examples/echo.rs` मा छ: यसले स्व-साइन QUIC एण्डप्व्वयन्ट सुरु गर्छ, एउटा अनुरोध संभाल्छ र प्रतिक्रिया प्रिन्ट गर्छ।

सर्भरले QUIC हाँसह्यान्डशक पूरा भएपछि:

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

क्लाइन्ट:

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

QUIC को TLS कन्फिगरेसनमा `alpn_protocols` मा `hio_h3::ALPN_H3` राख्नुपर्छ।

## इन्टरफेस

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`।
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`।
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`।
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`।
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`।
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`।
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`।
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`।
- `H3Setting`: प्रतिपक्ष `SETTINGS` फ्रेममाका सेटिङ्गहरू।
- `QpackEncoder` र `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`।
- `DynTable`, `STATIC_TABLE` र `static_entry`: गतिशील तालिका र RFC स्थिर प्रविष्टि।
- `HeaderField`、`RequestHead`、`ResponseHead` र `validate_field`：डिकोड भएका हेडर प्रकारहरू र क्षेत्र वाक्यविन्यास सत्यापन।
- `response_from_field` र `trailer_from_field`: जवाफ हेडर सेगमेन्ट र trailer सेगमेन्टको विश्लेषण गर्दछ, प्रत्येक फिल्डमा केवल एकपटक व्याकरण स्क्यान हुन्छ, `content-length` उही एउटै स्क्यानमा विश्लेषण हुन्छ।
- `Error`、`Result`、`code` र `ALPN_H3`：त्रुटि प्रकारहरू र प्रोटोकल स्थिराङ्कहरू।
