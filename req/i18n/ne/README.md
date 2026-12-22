# hio_req

hio को थ्रेड-लोकल HTTP क्लाइन्ट।

यसले URL र कनेक्सन पूल, HTTP/1.1 मेसेज, HTTP/2 मल्टिप्लेक्सिङ, HPACK, DNS, TLS र JSON लाई एउटै तहमा राख्छ, तर प्रत्येक भाग एकअर्कामा स्वतन्त्र हुन्छ: हरेक कनेक्सन केवल एउटा कोरको हुन्छ, अवस्था `Rc`, `RefCell`, `Cell` ले व्यवस्थापन गर्छ, र हट पाथमा कुनै लक वा एटमिक अपरेशन हुँदैन।

माथिल्लो तहले साधारण क्लाइन्टजस्तै `get`, `post` र `.await` लेख्न सक्छ, तल्लो तहमा अझै एक-कोर कनेक्सन पूल र मल्टिप्लेक्सिङ कनेक्सन पुनः प्रयोग हुन्छ; मिडलवेयर Rust 2024 को `AsyncFn` ले संयोजन हुन्छ, सम्पूर्ण लैन कम्पाइल समयमा मोनोथाइज्ड हुन्छ, `Box<dyn ...>` उद्भव हुँदैन।

## कार्यक्षमता मूल्याङ्कन

${ ./bench.md }

## मुख्य विशेषताहरू

- एक-कोर लक-मुक्त: कनेक्सन पूल, स्ट्रिम टेबल, ट्रान्सफर विन्डो सबै थ्रेड मालिकत्व अनुसार मोडलिङ गरिन्छ, क्रस-कोर साझेदारी हुँदैन।
- कनेक्सन पुनः प्रयोग: HTTP/1.1 आइडल कनेक्सन साइट अनुसार रिक्लेम गरिन्छ, `keep-alive` रिस्पन्स खाली भएपछि स्वतः पूलमा फर्कन्छ; HTTP/2 कनेक्सन साइट अनुसार स्थायी रहन्छ र पुनः प्रयोग हुन्छ।
- प्रोटोकल स्वतः अनुभव: TLS ले `AlpnPolicy` अनुसार `h2` र `http/1.1` प्रदान गर्छ, ह्यान्डसेक्रेर पछि `alpn_protocol` अनुसार मल्टिप्लेक्सिङ वा मेसेज कनेक्सन छानिन्छ; प्लेनटेक्स्टमा HTTP/2 प्राइर क्नोलेज प्रयोग गर्न सकिन्छ।
- ज़ीरो-कपी अपलोड: `.body_file(file, offset, len)` प्लेनटेक्स्ट वा कर्नेल अफलाड कनेक्सनमा `send_file` मार्फत जान्छ; युजर-स्टेट TLS मा स्वतः एन्क्रिप्टेड रीड/राइटमा फर्कन्छ, रिकर्ड सुरक्षा कहिल्यै ब्यास हुँदैन।
- ज़ीरो-कपी रिसेप्शन: HTTP/2 को `chunk_managed` ले पुल्ड फ्रेम ब्लक सिधै फर्काउँछ; HTTP/1.1 ले कनेक्सन रिड विन्डोबाट एउटा कपी गरी तुरुन्तै विन्डो फर्काउँछ।
- मोनोथाइज्ड मिडलवेयर: `AsyncFn`, `Next`, `pipe` र `Middleware` ले ज़ीरो-बक्सिङ पाइपलाइन बनाउँछन्, रिट्राइ, टाइमआउट र अथेन्टिकेसन हेडर सबै कम्पाइल समयमा इनलाइन हुन्छन्।
- कडा मेसेज सुरक्षा: विरोधाभासपूर्ण `Content-Length`, `Transfer-Encoding` र `Content-Length` एकसाथ रहनु, obs-fold जस्ता रिक्वेस्ट स्मगलिङ जोखिम सबै अस्वीकार हुन्छन्।
- वैकल्पिक JSON: `json` फीचर सक्रिय गर्दा मात्र `sonic-rs` समावेश हुन्छ, डिफाल्ट बिल्डमा JSON निर्भरता हुँदैन।
- डिफल्ट सामग्री समझौता र स्ट्रिमिङ डिकम्प्रेसन: कलरले स्पष्ट रूपमा `accept-encoding` घोषणा नगरेको र `Range`/`HEAD` पनि प्रयोग नगरेको अवस्थामा स्वचालित रूपमा `zstd, br, gzip` पठाइन्छ; प्रतिक्रिया-निकायलाई `chunk_managed`, `into_buf` र `json` मा क्रमिक रूपमा डिकोड गरिन्छ; `auto_decompress(false)` ले मूल कम्प्रेस्ड बाइटहरू जोगाउँछ, तर डिकम्प्रेसन असफल भए कनेक्सनलाई दूषित बनाएर पुनः पूलमा फर्काउँदैन। `compress` सुविधा डिफल्ट रूपमा सक्रिय हुन्छ।

## प्रयोग र इन्टरफेस

तलको उदाहरण `examples/req_basic.rs` सँग मेल खान्छ, निश्चित सिमुलेटेड ब्याकएन्डमा किप-लाइभ सर्भर सञ्चालन गरी, क्रमशः रिट्राइ मिडलवेयर, अथेन्टिकेसन हेडर मिडलवेयर, थ्रेड-लोकल `get`/`post` र `into_buf` प्रदर्शन गर्छ।

```rust
//! निर्धारित सिमुलेटेड ब्याकएन्डमा चल्ने HTTP/1.1 प्रदर्शन।
//!
//! कार्यक्रमले पहिले प्रोसेस-भित्र किप-लाइभ सर्भर सञ्चालन गर्छ, पहिलो रिस्पन्स जानबुझेर टाउके ताकि रिट्राइ मिडलवेयरलाई काम छ,
//! त्यसपछि टाइपेड क्लाइन्ट र थ्रेड-लोकल कन्भिनियन्स फङ्सनद्वारा क्रमशः रिक्वेस्ट पठाउँछ।
//! सम्पूर्ण प्रक्रियामा वास्तविक सकेट छुँदैन, त्यसैले कुनै पनि प्लेटफर्ममा तुरुन्तै पूरा हुन्छ।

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

/// प्रदर्शन सर्भरले एउटा पढ्दा अधिकतम बाइट संख्या।
const READ_CHUNK: usize = 4096;

/// कनेक्सन सामान्य भएपछि सर्भरले फर्काउने रिस्पन्स बडी।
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

    // पहिलो रिक्वेस्टले टाउकिएको रिस्पन्स भेट्छ, रिट्राइ मिडलवेयरले अर्को कनेक्सन खोलेर सफल हुन्छ।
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

    // हेडर मिडलवेयरले साधारण रिक्वेस्टमा एउटा फिल्ड इन्जेक्ट गर्छ।
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // कन्भिनियन्स पाथले थ्रेड-लोकल डिफाल्ट क्लाइन्ट प्रयोग गर्छ।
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

    // मिडलवेयर कन्स्ट्रक्टरहरू साधारण मानहरू हुन्; यो पंक्तिले क्लाइन्ट राखेन पनि हेडर सहायक मान निर्माण गर्न सकिन्छ भन्ने प्रदर्शन गर्छ।
    let _mid = header_mid("x-example", "value");
  });
}

/// `buf` मा थप बाइट लेखन जारी राख्छ, इनपुट अन्त्यमा `false` फर्काउँछ।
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

/// एउटा रिक्वेस्ट हेडर पढेर त्यसको लम्बाइ फर्काउँछ।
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

/// किप-लाइभ रिक्वेस्ट सेवा गर्छ; पहिलो रिस्पन्स जानबुझेर टाउकिएको।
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

## सुविधा गेटिङ

डिफाल्टमा कुनै वैकल्पिक निर्भरता सक्रिय हुँदैन।

- `json`: `sonic-rs` कोडिङ/डिकोडिङ सक्रिय, `.json_body()`, `Response::json()` र `DefaultResponse::json()` थपिन्छ।
- `tls`: `hio_tls`, `rustls` र `webpki-roots` सक्रिय गर्छ, र HTTPS, अन्तर्निहित Mozilla रुट प्रमाणपत्र, ALPN वार्ता, `ClientBuilder::with_tls_cfg` तथा `with_root_cert` थप्छ।

kTLS को छुट्टै `hio_req` सुविधा छैन: यो निर्भरता-ग्राफको `hio_tls/ktls` ले निर्धारण गर्छ। `Client::ktls_conn_cnt()` र `user_tls_size()` ले निष्क्रिय कनेक्सनहरूको अफलोड अवस्था जनाउँछन्।

`Cargo.toml` को निर्भरताहरूमा आवश्यक अनुसार खोल्नुहोस्, उदाहरणका लागि JSON र TLS दुवै सक्रिय: `features = ["json", "tls"]`।

## क्लाइन्ट

`ClientBuilder::new(driver)` ले एउटा ड्राइभर लिन्छ, बिल्ड पछि क्लोन सक्ने `Client` प्राप्त हुन्छ। क्लोनले एकपटक मात्र रेफरेन्स काउन्ट बढाउँछ, सबै ह्यान्डलले कनेक्सन पूल, पार्सर र TLS सेटिङ साझा गर्छन्।

`Client<D, C = SystemClock>` र `ClientBuilder<D, C = SystemClock>` को घडी जेनेरिक प्यारामिटर हो, जसले डिफल्ट रूपमा सिस्टम घडी प्रयोग गर्छ।

सामान्य सेटिङ:

- `with_timeout(Duration)`: सम्पूर्ण रिक्वेस्टको डिफाल्ट समयसीमा, `.timeout()` ले रिक्वेस्ट अनुसार ओभरराइट गर्न सकिन्छ।
- `with_read_timeout(Duration)`: एकल पढाइको निष्क्रियता समयसीमा, डिफल्ट `None`; यसले TLS ह्यान्डसेक, प्रतिक्रिया हेडर र प्रतिक्रिया-शरीरको खण्डीय प्राप्तिलाई समेट्छ, डेटा प्राप्त हुनासाथ स्वतः रिसेट हुन्छ, HTTP/2 का मौन मृत कनेक्सनहरू स्वतः बन्द गरी हटाइन्छन्, र `.read_timeout()` ले अनुरोधअनुसार ओभरराइड गर्न सकिन्छ।
- `with_pool_cfg(PoolCfg)`: प्रत्येक साइट र ग्लोबल आइडल कनेक्सन सीमा, आइडल अवधि।
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` वा `H2PriorKnowledge`।
- `with_max_redirect(u32)`: डिफाल्ट 5; 0 राख्दा रेडायरेक्ट फलो हुँदैन।
- `with_resolver(Resolver)`: डिफल्ट DNS रिजोल्भर प्रतिस्थापन गर्छ (डिफल्ट रूपमा `load_system_cfg` मार्फत सिस्टमको DNS कन्फिगरेसन लोड गरिन्छ)।
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: निष्क्रिय टाइमस्ट्याम्पका लागि प्रयोग हुने घडी प्रतिस्थापन गर्छ र बिल्डरको घडी प्यारामिटरलाई `C2` मा परिवर्तन गर्छ; निर्धारणात्मक परीक्षणमा सिमुलेटेड ड्राइभर पास गरिन्छ।
- `with_tls_cfg(ClientConfig)`: कलरले निर्माण गरेको पूर्ण rustls कन्फिगरेसन प्रयोग गर्छ (अन्तर्निहित रुट प्रमाणपत्र प्रतिस्थापन गर्छ); निर्माणका क्रममा `alpn_protocols` अझै ओभरराइड गरिन्छ र ट्राफिक कुञ्जी निष्कर्षण सक्रिय गरिन्छ।
- `with_root_cert(der)`: अन्तर्निहित Mozilla रुट प्रमाणपत्र (`webpki-roots`) माथि एउटा DER विश्वास-एङ्कर थप्छ।

डिफल्ट रूपमा अन्तर्निहित Mozilla रुट प्रमाणपत्र (`webpki-roots`) सक्रिय हुन्छ, जसले सामान्य HTTPS साइटहरूमा थप कन्फिगरेसनबिनै सिधै अनुरोध गर्न दिन्छ; स्व-हस्ताक्षरित वा निजी CA चाहिएमा `.with_root_cert(der)` कल गरी विश्वास-एङ्कर थप्न सकिन्छ, वा `.with_tls_cfg(cfg)` मार्फत पूर्ण रूपमा अनुकूलित कन्फिगरेसन गर्न सकिन्छ।

```rust
// अन्तर्निहित रुट प्रमाणपत्र प्रयोग गरी सार्वजनिक HTTPS मा सिधै पहुँच; निजी CA का लागि थप विश्वास-एङ्करका रूपमा .with_root_cert(der) कल गर्न सकिन्छ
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

`Client` ले `get`, `post`, `put`, `delete`, `head`, `patch`, `options` र `request(method, url)` उपलब्ध गराउँछ। `RequestBuilder<'a, D, C>` का मेथडहरू सबै चेन गर्न मिल्ने छन्, र URL तथा फिल्डहरूले `Cow` मार्फत कलरको इनपुट उधारो लिन्छन्:

- `header(name, value)`: फिल्ड थप्छ, नामहरू सबै साना अक्षरमा रूपान्तरण गरिन्छन्; नाम र मानका लागि `&str` उधारो लिन सकिन्छ, फिल्ड ८ वटाभन्दा बढी नभए इनलाइन राखिन्छन्।
- `body_buf(impl IoBuf)`: देख्न सकिने उपसमूह कपी गरी मेमोरी बडी बनाउँछ।
- `body_local(LocalBuf)`: मेमोरी बडी सिधै हस्तान्तरण गर्छ, अर्को कपी गर्दैन।
- `body_file(file, offset, len)`: फाइल दायरा रिक्वेस्ट बडीको रूपमा प्रयोग गर्छ।
- `timeout(Duration)`: यस रिक्वेस्टको समयसीमा ओभरराइट गर्छ।
- `read_timeout(Duration)`: यस अनुरोधको पढाइ-निष्क्रियता समयसीमा ओभरराइड गर्छ।
- `json_body(&T)`: JSON बडीको रूपमा सीरियलाइज र कन्टेन्ट टाइप सेट गर्छ।
- `send()`: डिफाल्ट पाइपलाइनमार्फत पठाउँछ।
- `send_with(mid)`: `Client::execute` बाहिर अर्को मिडलवेयर तह थप्छ।
- `into_request()`: URL मात्र पार्स गरी `Request` फर्काउँछ, कस्टम सेर्विस संयोजनको लागि सजिलो।

`Response` ले प्रदर्शन गर्छ:

- `status()`: `StatusCode`, यसबाट `as_u16()` र `reason()` पढ्न सकिन्छ, र `is_success()` / `is_bodyless()` ले वर्ग निर्धारण गर्छ।
- `header(name)`: नाम अनुसार पहिलो फिल्ड खोज्छ, साइज-सेन्सिटिभ।
- `header_li()`: सबै फिल्डहरूलाई लाइन-क्रममा पार गर्ने शून्य-आवण्टन इटरेटर फर्काउँछ।
- `chunk_managed()`: अर्को `LocalBuf` चंक फर्काउँछ, अन्त्यमा `None` फर्काउँछ।
- `into_buf()`: बाँकी प्रतिक्रिया-शरीरलाई एउटा `LocalBuf` मा एकत्रित गर्छ। डिफल्ट क्लाइन्टको प्रतिक्रियाले पहिले नै पूर्ण प्रतिक्रिया-शरीर समातेको हुन्छ, त्यसको `into_buf()` ले बफर तुरुन्तै फर्काउँछ, थप `Result` लपेट्दैन।
- `json::<T>()`: बाँकी रिस्पन्स बडी JSON को रूपमा डिकोड गर्छ।
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: पछिका प्रतिक्रिया-शरीर प्राप्तिको निष्क्रियता समयसीमा पढ्छ वा गतिशील रूपमा समायोजन गर्छ।

अनुरोध-शरीर, मेथड, स्टेटस-कोड र हेडर-जोडीका प्रकार क्रमशः `Body`, `Method`, `StatusCode` र `HeaderPair` हुन्; `Method` र `StatusCode` `hio_http_base::vocab` बाट आउँछन् र सर्भरसँग एउटै प्रतिलिपि साझा गर्छन्। एक्सटेन्सन मेथडहरू `custom_method(name)` ले RFC 9110 को token व्याकरणअनुसार प्रमाणित गर्छ र मेथड भेरिएन्ट तथा मूल token फर्काउँछ; बिल्डरको `method(name)` ले मेथड सिधै प्रतिस्थापन गर्छ।

## मिडलवेयर

मिडलवेयर `AsyncFn` मा आधारित: सेवा कुनै पनि `AsyncFn(Request) -> Result<Response>` हो, मिडलवेयर `AsyncFn(Request, Next<&S>) -> Result<Response>` हो। `pipe` ले दुवै मिलाउँछ, `Middleware` ले संयोजन नतिजालाई थप ल्याप गर्छ, सम्पूर्ण लैनमा डायनामिक डिस्प्याच हुँदैन।

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

सेटिङ राख्नुपर्ने मिडलवेयर `Mid` मार्फत: यसको `run` विधिले आन्तरिक सेवालाई जेनेरिक प्यारामेटरको रूपमा राख्छ, त्यसैले सहायक फङ्सनले विशिष्ट सेवा टाइप नाम राख्नुपर्दैन, अझै पूर्ण रूपमा मोनोथाइज्ड रहन्छ।

- `retry_mid(RetryCfg)`: केवल इडेम्पोटेन्ट मेथडहरू मात्र पुनःप्रयास गर्छ; डिफल्ट रूपमा दुईपटक पुनःप्रयास गर्छ। `RetryCfg` ले `with_max_retry`, `with_delay` र `with_backoff` समर्थन गर्छ, र अन्तर्निहित निर्णयले `UnexpectedEof`, कनेक्सन रिसेट, टुटेको पाइप र समयसीमा समेट्छ। प्रतिक्रिया-शरीर पुनः चलाउन नमिल्ने अनुरोधहरू (जस्तै खोलिएका फाइल) पुनःप्रयास गरिँदैनन्।
- `timeout_mid(Duration)`: एकल प्रयासको समयसीमा, टाइमआउटमा `ReqError::Timeout` फर्काउँछ।
- `header_mid(name, value)`: उक्त फिल्ड नभए इन्जेक्ट गर्छ।
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` इन्जेक्ट गर्छ।

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` ले मूल `AsyncFn` मिडलवेयर जोड्छ, `Middleware::with_mid` ले `Mid` कन्स्ट्रक्टर जोड्छ, दुवै विनामितीय चेन सक्छन्।

## थ्रेड-लोकल डिफाल्ट क्लाइन्ट

`install_default_client(client)` ले विशिष्ट क्लाइन्टलाई वर्तमान थ्रेडमा इन्स्टल गर्छ, `clear_default_client()` ले हटाउँछ। त्यसपछि सिधै फ्री फङ्सन बोलाउन सकिन्छ, क्लाइन्ट स्पष्ट रूपमा राख्नुपर्दैन:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

स्वतन्त्र फङ्सनहरूमा `get`, `post`, `put`, `delete`, `head`, `patch`, `options` र `request(method, url)` समावेश छन्, जसले `DefaultRequestBuilder` फर्काउँछन् र पठाएपछि `DefaultResponse` प्राप्त हुन्छ। डिफल्ट स्लट `thread_local! { LazyCell<RefCell<Option<...>>> }` मा राखिन्छ, प्रयोग नभएसम्म कुनै आवण्टन हुँदैन।

यो कन्भिनियन्स पाथले विशिष्ट ड्राइभर टाइप एरस गर्न आवश्यक छ, त्यसैले हरेक कलमा एउटा लोकल फ्युचर बक्सिङ हुन्छ; टाइपेड `Client` र सम्पूर्ण मिडलवेयर पाइपलाइन ज़ीरो-बक्सिङ रहन्छ। क्लाइन्ट इन्स्टल नभए पठाउँदा `ReqError::NoDefaultClient` फर्काउँछ।

## कनेक्सन पुनः प्रयोग र प्रोटोकल अनुभव

HTTP/1.1 कनेक्सनहरू साइटअनुसार `ConnPool` मा राखिन्छन्। प्रतिक्रिया-शरीर पूर्ण रूपमा खाली भई `keep-alive` कार्यान्वित हुँदा, लिजलाई `mark_reusable` मार्फत पूलमा फर्काइन्छ; अनुरोध हेडरमा `Connection: close` भएमा प्रतिक्रियाले स्थायी कनेक्सन घोषणा गरे पनि पूलमा फर्काइँदैन, बरु अग्रिम रूपमा त्यागिन्छ, र प्रोटोकल त्रुटि वा समयसीमा नाघेका कनेक्सनहरू सिधै बन्द गरिन्छन्। एक्जिक्युटरमा रहेको १ Hz को पुनःप्राप्ति हुकले म्याद सकिएका निष्क्रिय कनेक्सनहरू सफा गर्छ, `Client::idle_conn_cnt()`, `idle_site_cnt()` ले पूलको अवस्था अवलोकन गर्न सकिन्छ; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` र `driver` अन्य अवलोकन प्रवेशबिन्दु हुन्।

HTTP/2 कनेक्सनहरू साइटअनुसार एकल-कोर म्यापमा सङ्ग्रहित गरिन्छन्, र एउटै कनेक्सनमा रहेका धेरै अनुरोधहरूले आ-आफ्ना स्वतन्त्र `H2Stream` राख्छन्। कनेक्सनले `GOAWAY` पाएपछि, ट्रान्समिसन असफल भएपछि वा बन्द भएपछि, अर्को खोजीमा त्यसलाई हटाएर आवश्यकतानुसार नयाँ कनेक्सन बनाइन्छ; म्यापमा साइटहरूको अधिकतम सीमा तोकिएको हुन्छ, जुन पार भएपछि पहिले अप्रयोगयोग्य कनेक्सनहरू हटाइन्छन्। समानान्तर स्ट्रिमहरूको सङ्ख्या RFC 9113 §5.1.2 अनुसार दर्ता गरिएका स्ट्रिमहरूका आधारमा गनिन्छ: स्थानीय रूपमा `END_STREAM` पठाइसकेका स्ट्रिमहरूलाई अझै `half-closed` मानिन्छ र प्रतिक्रियातर्फको पक्षले पनि समाप्त नगरेसम्म प्रतिपक्षको कोटा ओगटिरहन्छन्। `1xx` मध्यवर्ती प्रतिक्रियाहरू फालिन्छन् र समानान्तर सीमामा समावेश गरिँदैनन्; `END_STREAM` भएका `1xx` र ८ वटाभन्दा बढी `1xx` लाई स्ट्रिम त्रुटिका रूपमा रिसेट गरिन्छ; `te` को मान `trailers` हुँदा मात्र अघि पठाइन्छ, अन्य कनेक्सनसम्बन्धी क्षेत्रहरू लाइनमा राखिँदैनन्। बन्द भइसकेको स्ट्रिममा ढिलो आएका `DATA` पनि कनेक्सन विन्डोमा गनिन्छन्, र तिनको कोटा सामान्य रिसिभ पथजस्तै आधा विन्डोका आधारमा समूहमा फिर्ता गरिन्छ; फ्रेमअनुसार `WINDOW_UPDATE` बढाइन्छैन।

प्रोटोकल छान्दा:

- प्लेनटेक्स्ट + `H2PriorKnowledge`: `TcpStream` सिधै टाउके, HTTP/2 प्राइर क्नोलेज पठाउँछ।
- प्लेनटेक्स्ट + अन्य नीति: HTTP/1.1 प्रयोग गर्छ।
- TLS: ह्यान्डसेकपछि ALPN पढिन्छ; `h2` सहमत भए TLS स्ट्रिमलाई विभाजन गरेर HTTP/2 मा प्रवेश गराइन्छ, `H2PriorKnowledge` ले `h2` सहमत नगरे प्रोटोकल त्रुटि सीधै फर्काइन्छ, अन्य रणनीतिहरू HTTP/1.1 मा फर्किन्छन्।

URL होस्ट IPv4 वा IPv6 लिटेरल भए सिधै कनेक्ट, DNS खोजी हुँदैन; अन्य होस्टहरू RFC 8305 को ह्यापी एइबल्स v2 अनुसार: AAAA र A समाज खोजी, क्यु अनुसार इन्टरलिन्ड सोर्ट, 250 मिलिसेकेन्डमा अर्को कनेक्सन, पहिलो सफल विजयी बाँकी खेलेर। एउटा फमिली खोजी फेल वा खाली हुन अर्को फमिली रोक्दैन।

रेडायरेक्ट डिफाल्टमा अधिकतम 5 हप, 301, 302, 303, 307, 308 समर्थन। 303 र 301/302 को न-आइडपोटेन्ट रिक्वेस्ट `GET` मा परिणत हुन्छ र रिक्वेस्ट बडी फ्याङके, उक्त बडी वर्णन गर्ने फिल्ड हटाइन्छ; 307/308 ले मेथड र पुनः प्रयोग योग्य रिक्वेस्ट बडी राख्छ, पुनः प्रयोग गर्न नसकेमा रिस्पन्स सिधै फर्काउँछ। सापेक्ष `Location` RFC 3986 अनुसार मिलाइन्छ, `#fragment` जस्ता फ्रेगमेन्ट-ओनली रेफरेन्सले वर्तमान पाथ र क्वेरी स्ट्रिङ राख्छ, क्रस-ओरिजन हपमा `authorization`, `cookie`, `proxy-authorization` र पुरानो `host` फिल्ड हटाइन्छ। हप सीमा पुग्दा `ReqError::TooManyRedirect` फर्काउँछ; `with_max_redirect` 0 राख्दा फलो हुँदैन, सिधै `3xx` रिस्पन्स फर्काउँछ।

## फाइल संरचना

- `src/client/`: क्लाइन्ट, बिल्डर, अनुरोध र प्रत्युत्तर, डिफल्ट क्लाइन्ट र प्रोटोकल डिस्प्याचर। कामअनुसार `mod.rs` (क्लाइन्टको मूल र प्रोटोकल डिस्प्याचर), `builder.rs` (क्लाइन्ट नीति र TLS कन्फिगरेसन), `h2_pool.rs` (मल्टिप्लेक्स कनेक्सन तालिका र निष्क्रिय सफाइ), `request.rs` (अनुरोध मोडेल र बिल्डर), `response.rs` (प्रत्युत्तर हेडर र स्ट्रिमिङ प्रत्युत्तर बडी), `conn.rs` (ट्रान्समिसन र कनेक्सन लिज), `redirect.rs` (रिडाइरेक्ट पुनःपठन), `default.rs` (थ्रेड-लोकल डिफल्ट क्लाइन्ट) मा विभाजित गरिएको छ।
- `src/mid.rs`: `AsyncFn` मिडलवेयर, `Next`, `pipe`, `Middleware` र रिट्राइ, टाइमआउट, हेडर इन्जेक्सन।
- `src/auth.rs`: URL पार्सिङ र 24 बाइट इनलाइन अथोरिटी।
- `src/pool/`: साइट र कुल सङ्ख्याअनुसार नियन्त्रित निष्क्रिय कनेक्सन पूल तथा रिकभरी हुक, `mod.rs` (नीति), `inner.rs` (साइट तालिका र LRU हिप), `lease.rs` (पूल ह्यान्डल र लिज), `reclaim.rs` (रिकभरी हुक) मा विभाजित छ।
- `src/h1/`: HTTP/1.1 हेडर भ्यु, चङ्क्ड रिडिङ र अनुरोध एन्कोडिङ, `scan.rs`, `head.rs`, `conn.rs`, `encode.rs` मा विभाजित; सामान्य व्याकरण र रिडिङ विन्डो `hio_http1` बाट लिइन्छ, `scan.rs` मा HTTP/1.1 का लागि विशेषीकृत पातलो फ्रेमवर्क मात्र राखिएको छ।
- `src/h2/`: HTTP/2 क्लाइन्ट मल्टिप्लेक्सिङ, द्विदिशात्मक फ्लो कन्ट्रोल, स्ट्रिम स्टेट मेसिन र कनेक्सन इन्ट्री, `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs` मा विभाजित; फ्रेम एन्कोडिङ/डिकोडिङ र स्थिराङ्कहरू `hio_h2::frame` बाट लिइन्छन्।
- `src/error.rs`: एकीकृत `ReqError`, निर्भरता त्रुटि पारदर्शी फर्वार्ड।
- `tests/client.rs`: HTTP/1.1, HTTP/2, फाइल अपलोड, रेडायरेक्ट, JSON, मिडलवेयर, डिफाल्ट क्लाइन्ट र TLS एन्ड-टु-एन्ड केस।
- `tests/read_timeout.rs`: पढाइ निष्क्रियता टाइमआउट, धीमा स्ट्रिम रिसेट, ठूलो बडी ट्रङ्केटिङ, रिडाइरेक्ट इन्हरिटेन्स र HTTP/2 मल्टिप्लेक्सिङ जोम्बी कनेक्सन हटाउने परीक्षणहरू।
- `tests/h1.rs`: HTTP/1.1 सन्देश स्क्यानिङ र हेडर पार्सिङका परीक्षणहरू।
- `tests/h2.rs`: HPACK कोडिङ/डिकोडिङ, फ्रेम स्टेट मेसिन, ट्रान्सफर नियन्त्रण, क्युटल र वेकअप रिग्रेशन केस।
- `tests/pool.rs`: कनेक्सन पूल लिज, साइट सीमा र रिकभरीका परीक्षणहरू।
- `tests/miri_mem.rs`: क्युटल, हाफ-प्याकेट रिट्राइ, सय स्ट्रिम क्युटल, रिक्लेम शून्य र हजार कनेक्सन घनत्व अनुसन्धान।

## टेस्टिङ

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` को सिमुलेटेड भाग Miri को Tree Borrows र कडा स्रोत जाँचमा चल्छ; वास्तविक लूपब्याक भाग Linux र macOS मा हजार किप-लाइभ कनेक्सन बन्छ, `ktls_cnt`, `user_tls_size`, `rss_delta_kb` र `kb_per_conn` छापिन्छ, र डिस्क्रिप्टर संख्या सुरुमा फर्किएको जाँचिन्छ। Linux मा `ktls` सक्रिय र कर्नेलमा `tls` मोड्युल लोड भए, `ktls_cnt` 1000 हुनुपर्छ, `user_tls_size` 0 हुनुपर्छ; अन्यथा युजर-स्टेट TLS मा फर्कन्छ, प्रति कनेक्सन 2 KB भन्दा कम।

## प्रदर्शन मूल्याङ्कन विस्तृत विवरण

${ ./bench/detail.md }
