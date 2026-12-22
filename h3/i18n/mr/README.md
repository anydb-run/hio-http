# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) ट्रान्सपोर्ट लेअरवर आधारित HTTP/3 आणि QPACK.

हे crate RFC 9114 मधील फ्रेम्स, कंट्रोल फ्लो आणि द्विदिशी रिक्वेस्ट फ्लोज तसेच RFC 9204 QPACK ची स्थिर टेबल आणि एकाच कनेक्शनमधील सर्व रिक्वेस्ट्सकडून सामायिक केलेले मर्यादित डायनॅमिक टेबल अंमलात आणते. प्रत्येक कनेक्शन केवळ एक QUIC कनेक्शन व्यापते, सर्व फ्लोज त्यांच्या संबंधित कोअरवरच राहतात आणि रिक्वेस्ट पथात `Arc`, लॉक, `dyn` ऑब्जेक्ट्स किंवा बॉक्स केलेले future नाहीत.

## कार्यक्षमता मूल्यांकन

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) च्या ड्युअल-स्टॅक सर्व्हरद्वारे एंड-टू-एंड तुलना. स्थानिक यंत्रावर चालवले असून टर्मिनलमधील सर्व मूल्ये प्रत्यक्ष मोजमापांतून मिळवलेली आहेत:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## मुख्य वैशिष्ट्ये

- RFC 9114 मधील `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` आणि `MAX_PUSH_ID` फ्रेम्स अंमलात आणले आहेत.
- कंट्रोल फ्लोची पहिली फ्रेम अनिवार्यपणे `SETTINGS` असली पाहिजे; पुनरावृत्त महत्त्वाचे एकदिशी फ्लोज नाकारले जातात आणि `GOAWAY` मधील फ्लो नंबरनुसार नवीन रिक्वेस्ट्स नाकारल्या जातात.
- क्लायंट कधीही `MAX_PUSH_ID` जाहीर करत नाही; `PUSH_PROMISE` मिळाल्यास किंवा पुश फ्लो `H3_ID_ERROR` सह कनेक्शन बंद केल्यास कनेक्शन बंद केले जाते; सर्व्हरला `PUSH_PROMISE` मिळाल्यास तो `H3_FRAME_UNEXPECTED` सह नाकारतो.
- अज्ञात फ्रेम प्रकार, GREASE फ्रेम प्रकार आणि अज्ञात सेटिंग्ज सुरक्षितपणे दुर्लक्षित केली जातात; HTTP/2 साठी राखून ठेवलेले फ्रेम नंबर `H3_FRAME_UNEXPECTED` सह नाकारले जातात.
- QPACK स्थिर टेबल, उपसर्ग पूर्णांक, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) मध्ये सामायिक केलेली Huffman स्ट्रिंग्ज, एन्कोडर आणि डिकोडर एकदिशी फ्लोज, डायनॅमिक टेबलमध्ये प्रविष्टी, प्रतिकृतीकरण, वलयाकार हटवणी, सेग्मेंट पुष्टीकरण, फ्लो रद्दीकरण आणि प्रविष्टी गणती वाढ. Huffman नसलेल्या लांब फील्ड नावे आणि फील्ड मूल्ये थेट HEADERS फ्रेम बफरमधून संदर्भित केली जातात; आता प्रत्येक फील्ड स्वतंत्रपणे कॉपी केले जात नाही.
- फील्ड सेग्मेंटसाठी आवश्यक प्रविष्टी गणती अद्याप पोहोचलेली नसल्यास, समोरच्या बाजूचा एन्कोडर फ्लो याची वाट पाहिली जाते; प्रविष्टी आल्यावर त्वरित डीकोड केले जाते आणि आधीच जाहीर केलेल्या ब्लॉक्ड फ्लोजच्या कमाल मर्यादेनुसार ते नियंत्रित केले जाते.
- एन्कोडर सेगमेंट पुष्टीनुसार प्राप्त इन्सर्ट काउंट पुढे सरकवतो आणि त्या काउंट वरून डायनॅमिक टेबल एंट्री विंडो पूर्ण झाल्यावर डायनॅमिक टेबलमध्ये इन्सर्ट करणे थांबवतो, त्यामुळे Required Insert Count हे समोरच्या पक्षाला रॅपअराउंड मूल्य म्हणून वाचले जात नाही.
- सर्व्हर आणि क्लायंट कनेक्शन प्रकार रिक्वेस्ट हेडर्स, स्ट्रीमिंग रिक्वेस्ट बॉडी, ट्रेलर, स्ट्रीमिंग रिस्पॉन्स आणि `GOAWAY` प्रदान करतात.
- सर्व्हर प्रत्येक रिक्वेस्ट फ्लोसाठी रिक्वेस्ट हेडर्स स्वतंत्रपणे पार्स करतो; मंद रिक्वेस्ट हेडर्स नंतर स्वीकारलेल्या फ्लोजना अडथळा येत नाही.
- अर्धवट वाचलेली रिक्वेस्ट किंवा रिस्पॉन्स बॉडी फेकून दिल्यास, समोरच्या बाजूला `STOP_SENDING` पाठवले जाते आणि फ्लो तसेच कनेक्शनचे फ्लो-कंट्रोल कोटा मुक्त केले जाते.
- `read_timeout` केवळ एकदिशी फ्लो हँडशेक आणि रिक्वेस्ट किंवा रिस्पॉन्स फ्लोच्या एका वाचनावर मर्यादा घालतो; प्रस्थापित कंट्रोल फ्लो आणि QPACK फ्लो दीर्घकाळ निष्क्रिय राहू शकतात, त्यामुळे हा कनेक्शन इनॅक्टिव्हिटी टाइमआउट नाही.
- `head_timeout` एका संपूर्ण हेडरच्या वाचन सुरू झाल्यापासून (पहिला बाइट मिळण्याची वाट पाहण्यासह) त्याच्या फील्ड्स डीकोड होईपर्यंतचा एकूण कालावधी मर्यादित करतो; यात QPACK ब्लॉकिंगची वाट पाहणेही समाविष्ट आहे. मंद किंवा ब्लॉक केलेले हेडर्स दीर्घकाळ हेडर टास्क व्यापून ठेवत नाहीत; बॉडी वाचनावर अद्याप केवळ `read_timeout` लागू होते.
- रिस्पॉन्स लिहिताना पुढील ब्लॉकची वाट पाहताना समोरच्या बाजूचा `STOP_SENDING` सुद्धा लक्षात घेतला जातो; फ्लो रद्द झाल्यास प्रोड्युसर त्वरित जागृत होऊन बाहेर पडतो.
- रिक्वेस्ट हेडर्स RFC 9114 नुसार तपासले जातात: हेडर नावे लहान अक्षरांत असली पाहिजेत, फील्ड मूल्ये SP किंवा HTAB ने सुरू किंवा संपू नयेत, प्सूडो-हेडर्स सामान्य फील्ड्सपूर्वी असली पाहिजेत, प्सूडो-हेडर्स पुनरावृत्त होऊ नयेत, हॉप-बाय-हॉप फील्ड्स मनाई केलेली आहेत आणि `content-length` ची तपासणी केली जाते.

## वापर

संपूर्ण चालणारे उदाहरण `examples/echo.rs` मध्ये आहे: ते स्व-स्वाक्षरित QUIC एंडपॉइंट सुरू करते, एक रिक्वेस्ट प्रक्रिया करते आणि रिस्पॉन्स प्रिंट करते.

सर्व्हर QUIC हँडशेक पूर्ण झाल्यानंतर:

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

क्लायंट:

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

QUIC चे TLS कॉन्फिगरेशन `alpn_protocols` मध्ये `hio_h3::ALPN_H3` सूचीबद्ध केलेले असले पाहिजे.

## इंटरफेस

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: समोरच्या बाजूच्या `SETTINGS` फ्रेममधील सेटिंग्ज.
- `QpackEncoder` आणि `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` आणि `static_entry`: डायनॅमिक टेबल आणि RFC स्थिर प्रविष्टी.
- `HeaderField`, `RequestHead`, `ResponseHead` आणि `validate_field`: डिकोड केलेल्या हेडर प्रकारांची आणि फील्ड सिंटॅक्सची पडताळणी.
- `response_from_field` आणि `trailer_from_field`: प्रतिसाद हेडर सेगमेंट व ट्रेलर सेगमेंट विभाजित करतात; प्रत्येक फील्डसाठी केवळ एकदाच व्याकरण-स्कॅन केला जातो आणि `content-length` त्याच स्कॅनमध्ये विभाजित केला जातो.
- `Error`, `Result`, `code` आणि `ALPN_H3`: त्रुटी प्रकार आणि प्रोटोकॉल स्थिरांक.
