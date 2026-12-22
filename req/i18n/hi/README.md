# hio_req

hio का थ्रेड-लोकल HTTP क्लाइंट।

यह URL और कनेक्शन पूल, HTTP/1.1 संदेश, HTTP/2 मल्टीप्लैक्सिंग, HPACK, DNS, TLS तथा JSON को एक ही स्तर पर रखता है, परंतु प्रत्येक घटक एक-दूसरे से स्वतंत्र है: प्रत्येक कनेक्शन केवल एक कोर से संबंधित है, स्थिति `Rc`, `RefCell`, `Cell` द्वारा प्रबंधित होती है, और हॉट पाथ में कोई लॉक या एटॉमिक ऑपरेशन नहीं होते।

उच्च स्तर पर सामान्य क्लाइंट की तरह `get`, `post` तथा `.await` लिखा जा सकता है, नीचे की परत में तब भी एकल-कोर कनेक्शन पूल और मल्टीप्लेक्स्ड कनेक्शन पुनर्उपयोग होते हैं; माध्यमिक Rust 2024 के `AsyncFn` से संयोजित होते हैं, और सम्पूर्ण श्रृंखला संकलनकाल में मोनोमोर्फाइज़ होती है, `Box<dyn ...>` उत्पन्न नहीं होता।

## प्रदर्शन मूल्यांकन

${ ./bench.md }

## मुख्य विशेषताएँ

- एकल-कोर, लॉक-मुक्त: कनेक्शन पूल, स्ट्रीम टेबल, और ट्रैफिक विंडो सभी थ्रेड स्वामित्व के अनुसार मॉडल किए जाते हैं, कोर-पार साझा नहीं किए जाते।
- कनेक्शन पुनर्उपयोग: HTTP/1.1 शून्य कनेक्शन साइट के अनुसार रिकल किए जाते हैं, `keep-alive` उत्तर खाली होने पर स्वतः पूल में लौटते हैं; HTTP/2 कनेक्शन साइट के अनुसार स्थायी रूप से बनाए रहते हैं और पुनर्उपयोग किए जाते हैं।
- प्रोटोकॉल स्वतः न्याय: TLS `AlpnPolicy` के अनुसार `h2` तथा `http/1.1` प्रदान करता है, हैंडशेक के बाद `alpn_protocol` के आधार पर मल्टीप्लेक्स्ड या संदेश कनेक्शन चुना जाता है; प्लेनटेक्स्ट में HTTP/2 प्राक-ज्ञान का प्रत्यक्ष उपयोग किया जा सकता है।
- शून्य-कॉपी अपलोड: `.body_file(file, offset, len)` प्लेनटेक्स्ट या कोर-ऑफलोड कनेक्शन पर `send_file` के माध्यम से चलता है; यूजर-सतह TLS पर स्वतः एन्क्रिप्टेड रीड/राइट पर लौट जाता है, रिकॉर्ड सुरक्षा कभी नहीं चला जाता।
- शून्य-कॉपी रिसीव: HTTP/2 का `chunk_managed` सीधे पूल्ड फ्रेम ब्लॉक लौटाना है; HTTP/1.1 कनेक्शन की रीड विंडो से एक कॉपी बनाकर तुरंत विंडो वापस कर देता है।
- मोनोमोर्फाइज़्ड माध्यमिक: `AsyncFn`, `Next`, `pipe` तथा `Middleware` शून्य-बॉक्सिंग पाइपाइन बनाते हैं, पुनःप्रयास, टाइमआउट तथा प्रमाणीकरण हेडर सभी संकलनकाल में इनलाइन होते हैं।
- कठोर संदेश सुरक्षा: विरोधाभासी `Content-Length`, `Transfer-Encoding` और `Content-Length` का एक साथ होना, obs-fold आदि रिक्वेस्ट स्मगलिंग जोखिम सब अस्वीकार किए जाते हैं।
- वैकल्पिक JSON: केवल `json` विशेषता सक्षम होने पर `sonic-rs` शामिल किया जाता है, डिफ़ॉल्ट बिल्ड में JSON निर्भरता नहीं होती।
- डिफ़ॉल्ट कंटेंट नेगोशिएशन और स्ट्रीमिंग डीकंप्रेशन: जब कॉलर ने स्पष्ट रूप से `accept-encoding` निर्दिष्ट नहीं किया और `Range`/`HEAD` का उपयोग नहीं किया, तो स्वचालित रूप से `zstd, br, gzip` भेजा जाता है; रिस्पॉन्स बॉडी का `chunk_managed`, `into_buf` और `json` में इंक्रीमेंटल डीकोडिंग होती है; `auto_decompress(false)` मूल कंप्रेस्ड बाइट्स को संरक्षित रखता है, और डीकंप्रेशन विफल होने पर कनेक्शन को पॉइज़न कर देता है, जिसे पूल में वापस नहीं किया जाता। `compress` फ़ीचर डिफ़ॉल्ट रूप से सक्षम है।

## उपयोग और इंटरफ़ेस

निम्न उदाहरण `examples/req_basic.rs` से मेल खाता है, एक निर्धारित साइम्युलेटेड बैकएंड पर की-अलाइव सर्वर शुरू करता है, क्रमशः पुनःप्रयास माध्यमिक, प्रमाणीकरण हेडर माध्यमिक, थ्रेड-लोकल `get`/`post` तथा `into_buf` की प्रदर्शनी करता है।

```rust
//! निर्धारित साइम्युलेटेड बैकएंड पर चलने वाला HTTP/1.1 प्रदर्शन।
//!
//! प्रक्रिया पहले इन-प्रोसेस में की-अलाइव सर्वर शुरू करती है, पहला उत्तर जानबूझकर कटकर ताकि पुनःप्रयास माध्यमिक को काम करने का अवसर मिले,
//! फिर क्रमशः टाइप्ड क्लाइंट और थ्रेड-लोकल सुविधा फ़ंक्शन के माध्यम से रिक्वेस्ट भेजी जाती हैं।
//! सम्पूर्ण प्रक्रिया में कोई वास्तविक सॉकेट छुआ नहीं जाता, इसलिए किसी भी प्लेटफॉर्म पर तुरंत चलकर पूरा हो जाता है।

use std::{
  cell::Cell,
  io::{Error as IoError, ErrorKind, Result as IoResult},
  net::Ipv4Addr,
  rc::Rc,
  time::Duration,
};

use hio_buf::{LocalBuf, LocalBufMut, WriteRentExt};
use hio_exec::{Executor, spawn_local};
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_req::mid::{RetryCfg, bearer_auth_mid, header_mid, retry_mid};
use hio_req::{ClientBuilder, get, install_default_client, post};
use hio_tcp::TcpListener;
use hio_trait::{AsyncReadRent, AsyncWriteRent, Clock, DriverCfg};

/// प्रदर्शन सर्वर के एकल पठन का अधिकतम बाइट संख्या।
const READ_CHUNK: usize = 4096;

/// कनेक्शन सामान्य होने के बाद सर्वर द्वारा लौटाने वाला उत्तर शरीर।
const BODY: &[u8] = b"hello from hio_req";

fn main() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("listener address");
    let first = Rc::new(Cell::new(true));
    let _server = spawn_local(async move {
      loop {
        let Ok((stream, _peer)) = listener.accept().await else {
          return;
        };
        let flag = Rc::clone(&first);
        drop(spawn_local(serve(stream, flag)));
      }
    });

    let client = ClientBuilder::new(Rc::clone(&driver))
      .with_clock(Rc::clone(&driver))
      .build()
      .expect("client");
    let url = format!("http://127.0.0.1:{}/demo", addr.port());

    // पहला रिक्वेस्ट कटे हुए उत्तर से मिलता है, पुनःप्रयास माध्यमिक एक नया कनेक्शन खोलकर सफल होता है।
    let resp = client
      .get(url.clone())
      .send_with(retry_mid(
        RetryCfg::new().with_delay(Duration::from_millis(1)),
      ))
      .await
      .expect("retried request");
    println!("retry status: {}", resp.status());
    let body = resp.into_buf().await.expect("retry body");
    println!("retry body: {}", String::from_utf8_lossy(body.as_slice()));

    // हेडर माध्यमिक साधारण रिक्वेस्ट में एक फ़ील्ड इंजेक्ट करता है।
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // सुविधा पाथ थ्रेड-लोकल डिफ़ॉल्ट क्लाइंट का उपयोग करता है।
    install_default_client(client);
    let body = get(url.clone())
      .header("x-demo", "convenience")
      .send()
      .await
      .expect("default get")
      .into_buf();
    println!("default get: {}", String::from_utf8_lossy(body.as_slice()));

    let body = post(url)
      .body_buf(b"payload".as_slice())
      .send()
      .await
      .expect("default post")
      .into_buf();
    println!("default post: {}", String::from_utf8_lossy(body.as_slice()));

    // माध्यमिक निर्माता फ़ंक्शन केवल साधारण मान है; यह पंक्ति केवल यह प्रदर्शित करती है कि क्लाइंट न रोकने पर भी हेडर सहायक मान निर्मित किया जा सकता है।
    let _mid = header_mid("x-example", "value");
  });
}

/// `buf` में और बाइट पढ़ना जारी रखना, इनपुट समाप्त होने पर `false` लौटाना।
async fn fill<S: AsyncReadRent>(stream: &mut S, buf: &mut Vec<u8>) -> bool {
  let chunk = LocalBufMut::with_cap(READ_CHUNK);
  let (res, chunk) = stream.read(chunk).await;
  match res {
    Ok(0) => false,
    Ok(cnt) => {
      buf.extend_from_slice(&chunk.as_slice()[..cnt]);
      true
    }
    Err(_) => false,
  }
}

/// एक रिक्वेस्ट हेडर पढ़ना और उसकी लंबाई लौटाना।
async fn read_head<S: AsyncReadRent>(stream: &mut S, buf: &mut Vec<u8>) -> IoResult<usize> {
  loop {
    if let Some(pos) = buf.windows(4).position(|win| win == b"\r\n\r\n") {
      return Ok(pos + 4);
    }
    if !fill(stream, buf).await {
      return Err(IoError::from(ErrorKind::UnexpectedEof));
    }
  }
}

/// की-अलाइव रिक्वेस्ट का उत्तर देना; पहला उत्तर जानबूझकर कटा हुआ।
async fn serve<S: AsyncReadRent + AsyncWriteRent>(mut stream: S, first: Rc<Cell<bool>>) {
  let mut buf = Vec::new();
  loop {
    let Ok(head_end) = read_head(&mut stream, &mut buf).await else {
      return;
    };
    buf.drain(..head_end);
    if first.replace(false) {
      let _ = stream
        .write_all(LocalBuf::from_static(b"HTTP/1.1 200 OK\r\nContent-Len"))
        .await;
      return;
    }
    let mut out = format!(
      "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nX-Demo: yes\r\n\r\n",
      BODY.len()
    )
    .into_bytes();
    out.extend_from_slice(BODY);
    if stream
      .write_all(LocalBuf::copy_from_slice(&out))
      .await
      .0
      .is_err()
    {
      return;
    }
    let _ = stream.flush().await;
  }
}
```

## फ़ीचर गेटिंग

डिफ़ॉल्ट रूप से कोई वैकल्पिक निर्भरता सक्षम नहीं होती।

- `json`: `sonic-rs` कोडिंग/डीकोडिंग सक्षम करता है, `.json_body()`, `Response::json()` तथा `DefaultResponse::json()` जोड़ता है।
- `tls`：`hio_tls`、`rustls` और `webpki-roots` सक्षम करता है; HTTPS, अंतर्निहित Mozilla रूट सर्टिफ़िकेट, ALPN नेगोशिएशन, `ClientBuilder::with_tls_cfg` और `with_root_cert` जोड़ता है।

kTLS का कोई स्वतंत्र `hio_req` फ़ीचर नहीं है: यह डिपेंडेंसी ग्राफ़ में `hio_tls/ktls` द्वारा निर्धारित होता है। `Client::ktls_conn_cnt()` और `user_tls_size()` आइडल कनेक्शन के ऑफ़लोड की जानकारी देते हैं।

`Cargo.toml` की निर्भरताओं में आवश्यकता के अनुसार सक्षम करें, जैसे JSON और TLS एक साथ सक्षम करना: `features = ["json", "tls"]`।

## क्लाइंट

`ClientBuilder::new(driver)` एक ड्राइवर स्वीकार करता है, निर्माण के बाद क्लोन करने योग्य `Client` प्राप्त होता है। क्लोन केवल एक बार रेफरेंस गिनती बढ़ाता है, सभी हैंडल कनेक्शन पूल, रेज़ॉल्वर तथा TLS कॉन्फ़िग्यूरेशन साझा करते हैं।

`Client<D, C = SystemClock>` और `ClientBuilder<D, C = SystemClock>` का क्लॉक एक जेनेरिक पैरामीटर है, जो डिफ़ॉल्ट रूप से सिस्टम क्लॉक का उपयोग करता है।

सामान्य कॉन्फ़िगरेशन:

- `with_timeout(Duration)`: सम्पूर्ण रिक्वेस्ट के लिए डिफ़ॉल्ट समयसीमा, `.timeout()` रिक्वेस्ट-दर-रिक्वेस्ट ओवरराइड कर सकता है।
- `with_read_timeout(Duration)`：एकल रीड का आइडल टाइमआउट, डिफ़ॉल्ट `None`; TLS हैंडशेक, रिस्पॉन्स हेडर और रिस्पॉन्स बॉडी के चंक्ड रिसेप्शन को कवर करता है, हर डेटा रिसीप्ट पर स्वतः रीसेट, HTTP/2 के साइलेंट डेड-लिंक स्वतः बंद करके हटाए जाते हैं, `.read_timeout()` प्रति-रिक्वेस्ट ओवरराइड किया जा सकता है।
- `with_pool_cfg(PoolCfg)`: प्रत्येक साइट और वैश्विक खाली कनेक्शन सीमा, खाली टिकाऊ समय।
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` या `H2PriorKnowledge`।
- `with_max_redirect(u32)`: डिफ़ॉल्ट 5; 0 सेट करने पर रि-डायरेक्ट का पालन नहीं किया जाता।
- `with_resolver(Resolver)`：डिफ़ॉल्ट DNS रिज़ॉल्वर को बदलता है (डिफ़ॉल्ट रूप से `load_system_cfg` के माध्यम से सिस्टम DNS कॉन्फ़िग लोड होता है)।
- `with_clock<C2: Clock + 'static>(Rc<C2>)`：आइडल टाइमस्टैम्प में उपयोग किए जाने वाले क्लॉक को बदलता है और बिल्डर का क्लॉक पैरामीटर `C2` में बदलता है; निर्धारित टेस्ट में सिम्युलेटेड ड्राइवर पास किया जाता है।
- `with_tls_cfg(ClientConfig)`：कॉलर द्वारा निर्मित पूर्ण rustls कॉन्फ़िगरेशन का उपयोग करता है (अंतर्निहित रूट सर्टिफ़िकेट को बदलता है); बिल्ड के समय `alpn_protocols` को फिर भी ओवरराइड किया जाता है और ट्रैफ़िक की-एक्सट्रैक्शन सक्षम किया जाता है।
- `with_root_cert(der)`：अंतर्निहित Mozilla रूट सर्टिफ़िकेट (`webpki-roots`) के ऊपर एक DER ट्रस्ट एंकर जोड़ता है।

डिफ़ॉल्ट रूप से अंतर्निहित Mozilla रूट सर्टिफ़िकेट (`webpki-roots`) सक्षम होता है, सामान्य HTTPS साइटों को सीधे बिना अतिरिक्त कॉन्फ़िगरेशन के अनुरोध किया जा सकता है; यदि सेल्फ़-साइन्ड या निजी CA की आवश्यकता हो, तो `.with_root_cert(der)` कॉल करके ट्रस्ट एंकर जोड़ा जा सकता है, या `.with_tls_cfg(cfg)` के माध्यम से पूरी तरह कस्टम कॉन्फ़िगरेशन किया जा सकता है।

```rust
// अंतर्निहित रूट सर्टिफ़िकेट का सीधे उपयोग करके पब्लिक HTTPS पर पहुँचें; निजी CA के लिए .with_root_cert(der) कॉल करके ट्रस्ट एंकर जोड़ा जा सकता है
let client = hio_req::ClientBuilder::new(driver.clone())
  .with_timeout(std::time::Duration::from_secs(30))
  .build()?;

let resp = client
  .post("https://example.com/api")
  .header("accept", "application/json")
  .body_buf(b"payload".as_slice())
  .send()
  .await?;
```

`Client` में `get`, `post`, `put`, `delete`, `head`, `patch`, `options` और `request(method, url)` उपलब्ध हैं। `RequestBuilder<'a, D, C>` के सभी मेथड चेन करने योग्य हैं; URL और फ़ील्ड `Cow` के माध्यम से कॉलर के इनपुट को बरो करते हैं:

- `header(name, value)`：एक फ़ील्ड जोड़ता है; नाम को एकसिरा से लोवरकेस में बदला जाता है; नाम और मान `&str` बरो कर सकते हैं, 8 या उससे कम फ़ील्ड होने पर वे इनलाइन संग्रहीत किए जाते हैं।
- `body_buf(impl IoBuf)`: दृश्य प्रीफ़िक्स की मेमोरी शरीर में प्रतिलिपि लेना।
- `body_local(LocalBuf)`: मेमोरी शरीर सीधे हस्तान्तरित करना, प्रतिलिपि नहीं लेना।
- `body_file(file, offset, len)`: फ़ाइल क्षेत्र को रिक्वेस्ट शरीर के रूप में उपयोग करना।
- `timeout(Duration)`: इस रिक्वेस्ट की समयसीमा ओवरराइड करना।
- `read_timeout(Duration)`：इस रिक्वेस्ट के रीड आइडल टाइमआउट को ओवरराइड करता है।
- `json_body(&T)`: JSON शरीर में सीरीलाइज़ करना और कंटेंट टाइप सेट करना।
- `send()`: डिफ़ॉल्ट पाइपाइन से भेजना।
- `send_with(mid)`: `Client::execute` के बाहर एक और स्तर का माध्यमिक लिपेटा जाना।
- `into_request()`: केवल URL पार्स कर `Request` लौटाना, स्व-परिभाषित सर्विस संयोजन के लिए सुविधाजनक।

`Response` प्रकट करता है:

- `status()`：`StatusCode`, जिसे `as_u16()` और `reason()` से पढ़ा जा सकता है; `is_success()` / `is_bodyless()` से श्रेणी का निर्धारण किया जाता है।
- `header(name)`: नाम के आधार पर पहली फ़ील्ड खोजना, कैस-संवेदी-रहित।
- `header_li()`：सभी फ़ील्ड को वायर-ऑर्डर में ट्रैवर्स करने वाला ज़ीरो-अलोकेशन इटरेटर लौटाता है।
- `chunk_managed()`: अगला `LocalBuf` खंड लौटाना, समाप्ति पर `None` लौटाना।
- `into_buf()`：शेष रिस्पॉन्स बॉडी को एक `LocalBuf` में एग्रीगेट करता है। डिफ़ॉल्ट क्लाइंट रिस्पॉन्स पहले से पूरी बॉडी रखता है, इसलिए इसका `into_buf()` सिंक्रोनस रूप से बफ़र लौटाता है और अब `Result` से एनकैप्सुलेटेड नहीं होता।
- `json::<T>()`: शेष उत्तर शरीर को JSON में डिकोड करना।
- `read_timeout()` / `set_read_timeout(Option<Duration>)`：आने वाले रिस्पॉन्स बॉडी रिसेप्शन के आइडल टाइमआउट को पढ़ता है या डायनामिक रूप से समायोजित करता है।

रिक्वेस्ट बॉडी, मेथड और स्टेटस कोड के प्रकार क्रमशः `Body`, `Method`, `StatusCode` और `HeaderPair` हैं; `Method` और `StatusCode` `hio_http_base::vocab` से आते हैं, सर्वर के साथ साझा किए जाते हैं। एक्सटेन्डेड मेथड के लिए `custom_method(name)` RFC 9110 के टोकन सिंटैक्स के अनुसार सत्यापन करता है और मेथड वेरिएंट तथा मूल टोकन लौटाता है; बिल्डर का `method(name)` सीधे मेथड को बदल देता है।

## माध्यमिक

माध्यमिक `AsyncFn` पर आधारित है: सेवा कोई भी `AsyncFn(Request) -> Result<Response>` है, माध्यमिक `AsyncFn(Request, Next<&S>) -> Result<Response>` है। `pipe` दोनों को संयोजित करता है, `Middleware` संयोजन परिणाम को और लिपेटा है, सम्पूर्ण श्रृंखला में कोई डायनामिक डिस्पैच नहीं।

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

कॉन्फ़िग सहेजने वाले माध्यमिक के लिए `Mid` का उपयोग करें: इसकी `run` विधि आंतरिक सेवा को जनरिक पैरामीटर के रूप में लेती है, इसलिए सहायक फ़ंक्शन को विशिष्ट सेवा प्रकार का नाम देना आवश्यक नहीं, फिर भी पूर्णतः मोनोमोर्फाइज़्ड रहता है।

- `retry_mid(RetryCfg)`：केवल आइडंपोटेंट मेथड को ही रिट्राई करता है; डिफ़ॉल्ट रूप से दो बार रिट्राई। `RetryCfg` में `with_max_retry`, `with_delay` और `with_backoff` समर्थित हैं; अंतर्निहित निर्णय `UnexpectedEof`, कनेक्शन रीसेट, ब्रोकन पाइप और टाइमआउट को कवर करते हैं। जिन रिक्वेस्ट की बॉडी को री-प्ले किया नहीं जा सकता (जैसे खुली फ़ाइलें), उन्हें रिट्राई नहीं किया जाता।
- `timeout_mid(Duration)`: एकल प्रयास की समयसीमा, समयसीमा पार होने पर `ReqError::Timeout` लौटाना।
- `header_mid(name, value)`: जब यह फ़ील्ड अनुपस्थित हो तो इंजेक्ट करना।
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` इंजेक्ट करना।

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` मूल `AsyncFn` माध्यमिक जोड़ता है, `Middleware::with_mid` `Mid` निर्माता फ़ंक्शन जोड़ता है, दोनों को क्रमशः चेन-शैली में संयोजित किया जा सकता है।

## थ्रेड-लोकल डिफ़ॉल्ट क्लाइंट

`install_default_client(client)` वर्तमान थ्रेड में एक विशिष्ट क्लाइंट इंस्टॉल करता है, `clear_default_client()` इसे हटा देता है। इसके बाद फ्री फ़ंक्शन सीधे आहूत किए जा सकते हैं, क्लाइंट स्पष्ट रूप से रोकने की आवश्यकता नहीं:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

फ्री फ़ंक्शन में `get`, `post`, `put`, `delete`, `head`, `patch`, `options` और `request(method, url)` शामिल हैं, जो `DefaultRequestBuilder` लौटाते हैं; भेजने के बाद `DefaultResponse` प्राप्त होता है। डिफ़ॉल्ट स्लॉट `thread_local! { LazyCell<RefCell<Option<...>>> }` में संग्रहीत होता है, उपयोग न होने पर कोई अलोकेशन नहीं होता।

यह सुविधा पाथ विशिष्ट ड्राइवर प्रकार को मिटाने की आवश्यकता होती है, इसलिए हर आहूतन पर एक लोकल फ्यूचर बॉक्स किया जाता है; टाइप्ड `Client` और सम्पूर्ण माध्यमिक पाइपाइन शून्य-बॉक्सिंग बनाए रखते हैं। क्लाइंट इंस्टॉल न होने पर भेजने पर `ReqError::NoDefaultClient` लौटता है।

## कनेक्शन पुनर्उपयोग और प्रोटोकॉल न्याय

HTTP/1.1 कनेक्शन को साइट के अनुसार `ConnPool` में रखा जाता है। जब रिस्पॉन्स बॉडी पूरी तरह खाली हो जाती है और `keep-alive` प्रभावी रहता है, तो लीज़ को `mark_reusable` के माध्यम से पूल में वापस किया जाता है; यदि रिक्वेस्ट हेडर में `Connection: close` हो, तो रिस्पॉन्स में पERSISTENT कनेक्शन घोषित होने पर भी पूल में वापस नहीं किया जाता — प्रिमैतुर ड्रॉप, प्रोटोकॉल त्रुटि या टाइमआउट वाले कनेक्शन सीधे बंद किए जाते हैं। एक्ज़ीक्यूटर पर 1 Hz का रिकोलेक्शन हुक पुराने आइडल कनेक्शन को साफ़ करता है; `Client::idle_conn_cnt()` और `idle_site_cnt()` से पूल की स्थिति देखी जा सकती है; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` और `driver` अन्य ऑब्ज़र्वेशन एंट्री हैं।

HTTP/2 कनेक्शन साइट के अनुसार सिंगल-कोर मैपिंग में संग्रहीत किए जाते हैं; एक ही कनेक्शन पर कई अनुरोध प्रत्येक स्वतंत्र `H2Stream` रखते हैं। कनेक्शन को `GOAWAY`, ट्रांसमिशन विफलता या बंद होने के बाद, अगली खोज में इसे हटा दिया जाता है और आवश्यकतानुसार नया बनाया जाता है; मैपिंग में साइटों की एक ऊपरी सीमा होती है, और सीमा पार होने पर पहले अनुपलब्ध कनेक्शन हटाए जाते हैं। समवर्ती स्ट्रीम संख्या की गणना RFC 9113 §5.1.2 के अनुसार पंजीकृत स्ट्रीम पर की जाती है: स्थानीय रूप से `END_STREAM` भेजे गए स्ट्रीम अभी भी half-closed माने जाते हैं और रिस्पॉन्स दिशा के समाप्त होने तक पीयर के कोटा को व्यस्त रखते हैं। `1xx` मध्यवर्ती रिस्पॉन्स को त्याजित किया जाता है और समवर्ती सीमा में शामिल नहीं किया जाता; `END_STREAM` वाले `1xx` और 8 से अधिक `1xx` दोनों को स्ट्रीम त्रुटि के रूप में रीसेट किया जाता है; `te` केवल तभी फॉरवर्ड किया जाता है जब उसका मान `trailers` हो, अन्य कनेक्शन-संबंधी फ़ील्ड वायर पर नहीं जातीं। बंद स्ट्रीम पर देर से प्राप्त `DATA` अभी भी कनेक्शन विंडो में गिनी जाती है; इसका कोटा सामान्य रिसेप्शन पथ की तरह ही आधी विंडो के बैच में वापस किया जाता है, जिससे `WINDOW_UPDATE` फ़्रेम-दर-फ़्रेम नहीं बढ़ता।

प्रोटोकॉल चयन करते समय:

- प्लेनटेक्स्ट + `H2PriorKnowledge`: सीधे `TcpStream` विभाजित करना, HTTP/2 प्राक-ज्ञान भेजना।
- प्लेनटेक्स्ट + अन्य नीतियाँ: HTTP/1.1 उपयोग करना।
- TLS: हैंडशेक के बाद ALPN पढ़ा जाता है; यदि `h2` पर सहमति बनती है, तो TLS स्ट्रीम को विभाजित करके HTTP/2 में प्रवेश किया जाता है; यदि `H2PriorKnowledge` पर `h2` की सहमति नहीं बनती, तो सीधे प्रोटोकॉल त्रुटि लौटाई जाती है, और अन्य रणनीतियाँ HTTP/1.1 पर वापस चली जाती हैं।

URL होस्ट IPv4 या IPv6 लिटरल हो तो सीधे कनेक्ट करना, DNS क्वेरी नहीं; अन्य होस्ट RFC 8305 के हैपी एयबॉल्स v2 के अनुसार प्रोसेस किए जाते हैं: समानांतर AAAA तथा A क्वेरी, फ़ैमिली के अनुसार इंटरलीव्ड क्रम, हर 250 मिल्सेकंड में अगला कनेक्शन प्रारंभ, प्रथम सफल विजयी और शेष प्रयास रद्द। किसी भी फ़ैमिली की क्वेरी विफल या खाली होने से दूसरी फ़ैमिली रुकेगी नहीं।

रि-डायरेक्ट डिफ़ॉल्ट में अधिकतम 5 जंप, 301, 302, 303, 307, 308 समर्थित। 303 तथा 301/302 के शक्ति-विपरीत रिक्वेस्ट `GET` में बदले जाएंगे और रिक्वेस्ट शरीर हटा दिया जाएगा, साथ ही उस शरीर का वर्णन करने वाली फ़ील्ड भी हटाई जाएगी; 307/308 विधि और पुनर्निर्गमन-योग्य शरीर बनाए रखते हैं, पुनर्निर्गमन संभव न होने पर उत्तर यथाव्य लौटाना। सापेक्ष `Location` RFC 3986 के अनुसार मर्ज होता है, `#fragment` जैसी केवल फ़्रेगमेंट रीफरेंस वर्तमान पाथ और क्वेरी स्ट्रिंग बनाए रखती है, क्रॉस-सोर्स जंप `authorization`, `cookie`, `proxy-authorization` तथा पुराना `host` फ़ील्ड हटा देते हैं। जंप सीमा समाप्त होने पर `ReqError::TooManyRedirect` लौटता है; `with_max_redirect` को 0 सेट करने पर पालन नहीं किया जाता, सीधे `3xx` उत्तर लौटता है।

## फ़ाइल लेआउट

- `src/client/`: क्लाइंट, बिल्डर, अनुरोध और प्रतिक्रियाएँ, डिफ़ॉल्ट क्लाइंट और प्रोटोकॉल डिस्पैचर। कार्य के अनुसार इसे `mod.rs` (क्लाइंट कोर और प्रोटोकॉल डिस्पैच), `builder.rs` (क्लाइंट नीतियाँ और TLS कॉन्फ़िगरेशन), `h2_pool.rs` (मल्टीप्लेक्स्ड कनेक्शन तालिका और निष्क्रिय सफ़ाई), `request.rs` (अनुरोध मॉडल और बिल्डर), `response.rs` (प्रतिक्रिया हेडर और स्ट्रीमिंग प्रतिक्रिया बॉडी), `conn.rs` (ट्रांसमिशन और कनेक्शन लीज), `redirect.rs` (रीडायरेक्ट रीप्ले), और `default.rs` (थ्रेड-लोकल डिफ़ॉल्ट क्लाइंट) में विभाजित किया गया है।
- `src/mid.rs`: `AsyncFn` माध्यमिक, `Next`, `pipe`, `Middleware` तथा पुनःप्रयास, टाइमआउट, हेडर इंजेक्शन।
- `src/auth.rs`: URL पार्सिंग तथा 24 बाइट इनलाइन अथोरिटी।
- `src/pool/`: साइट और कुल मात्रा के आधार पर नियंत्रित निष्क्रिय कनेक्शन पूल और रिक्लेम हुक, जिन्हें `mod.rs` (नीतियाँ), `inner.rs` (साइट तालिका और LRU हीप), `lease.rs` (पूल हैंडल और लीज), और `reclaim.rs` (रिक्लेम हुक) में विभाजित किया गया है।
- `src/h1/`: HTTP/1.1 हेडर व्यू, चंक्ड रीडिंग और अनुरोध एन्कोडिंग, जिन्हें `scan.rs`, `head.rs`, `conn.rs`, और `encode.rs` में विभाजित किया गया है; सामान्य व्याकरण और रीड विंडो `hio_http1` से आते हैं, जबकि `scan.rs` केवल HTTP/1.1 के लिए विशिष्ट पतला एनकैप्सुलेशन बनाए रखता है।
- `src/h2/`: HTTP/2 क्लाइंट मल्टीप्लेक्सिंग, द्विदिश फ़्लो कंट्रोल, स्ट्रीम स्टेट मशीन और कनेक्शन एंट्री, जिन्हें `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, और `stream.rs` में विभाजित किया गया है; फ़्रेम एन्कोडिंग/डिकोडिंग और स्थिरांक `hio_h2::frame` से आते हैं।
- `src/error.rs`: एकीकृत `ReqError`, निर्भरता त्रुटि पारदर्शी रूप से आगे भेजी जाती है।
- `tests/client.rs`: HTTP/1.1, HTTP/2, फ़ाइल अपलोड, रि-डायरेक्ट, JSON, माध्यमिक, डिफ़ॉल्ट क्लाइंट तथा TLS एंड-टू-एंड केस।
- `tests/read_timeout.rs`: रीडिंग आइडल टाइमआउट, धीमी स्ट्रीम रीसेट, बड़ी बॉडी ट्रंकेशन, रीडायरेक्ट वारसा और HTTP/2 मल्टीप्लेक्स्ड ज़ॉम्बी कनेक्शन निष्कासन केस।
- `tests/h1.rs`: HTTP/1.1 पैकेट स्कैनिंग और हेडर पार्सिंग केस।
- `tests/h2.rs`: HPACK एन्कोडिंग/डिकोडिंग, फ्रेम स्टेट मशीन, ट्रैफिक नियंत्रण, रद्दीकरण और जागृति रिग्रेशन केस।
- `tests/pool.rs`: कनेक्शन पूल लीज, साइट सीमा और रिक्लेम केस।
- `tests/miri_mem.rs`: रद्दीकरण, आधा-पैकेट पुनःप्रयास, सैकड़ों स्ट्रीम रद्दीकरण, रिकवरी शून्यता और हज़ार-कनेक्शन घनत्व ऑडिट।

## परीक्षण

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` का साइम्युलेटेड भाग Miri के Tree Borrows तथा कठोर स्रोत जाँच के अंतर्गत चलता है; वास्तविक लूपबैक भाग Linux और macOS पर एक हज़ार की-अलाइव कनेक्शन बनाता है, `ktls_cnt`, `user_tls_size`, `rss_delta_kb` तथा `kb_per_conn` प्रिंट करता है, और वर्णनकर्ता संख्या मूल बिंदु पर लौटी है यह सत्यापित करता है। Linux पर `ktls` सक्षम और कर्नल में `tls` मॉड्यूल लोड होने पर, `ktls_cnt` का 1000 तथा `user_tls_size` का 0 होना चाहिए; अन्यथा यूजर-सतह TLS पर लौट जाएगा, प्रत्येक कनेक्शन पर 2 KB से कम उपयोग।

## प्रदर्शन मूल्यांकन विवरण

${ ./bench/detail.md }
