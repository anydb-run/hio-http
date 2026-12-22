# hio_req

hio चा थ्रेड-लोकल HTTP क्लायंट।

हा URL व connection pool, HTTP/1.1 message, HTTP/2 multiplexing, HPACK, DNS, TLS आणि JSON एकाच पातळीवर ठेवतो, पण प्रत्येक घटक स्वतंत्र आहे: प्रत्येक connection फक्त एका core ला अनुसरतो, अवस्था `Rc`, `RefCell`, `Cell` द्वारे व्यवस्थापित होते, आणि hot path मध्ये लॉक किंवा atomics नाहीत.

वरच्या पातळीवर सामान्य क्लायंटप्रमाणे `get`, `post` आणि `.await` लिहिता येते, कळीत single-core connection pool आणि multiplexed connections पुन्हा वापरले जातात; middleware Rust 2024 च्या `AsyncFn` ने संयोजित केले जाते, संपूर्ण lan compile-time monomorphized असून `Box<dyn ...>` तयार होत नाही.

## कार्यक्षमता मूल्यांकन

${ ./bench.md }

## मुख्य वैशिष्ट्ये

- Single-core lock-free: connection pool, stream table, flow window सर्व thread ownership नुसार मॉडेल केले जाते, cross-core शेअरिंग नाही.
- Connection reuse: HTTP/1.1 idle connections साइटनुसार reclaim केली जातात, `keep-alive` response drain झाल्यावर automatically pool मध्ये परततात; HTTP/2 connections साइटनुसार resident राहून पुनर्वापरा जातात.
- Protocol auto-negotiation: TLS `AlpnPolicy` द्वारे `h2` आणि `http/1.1` दर्शवतो, handshake नंतर `alpn_protocol` नुसार multiplexing किंवा message connection निवडले जाते; plaintext मध्ये HTTP/2 prior knowledge थेट वापरता येते.
- Zero-copy upload: `.body_file(file, offset, len)` plaintext किंवा kernel-offloaded connections वर `send_file` वापरतो; user-space TLS वर automatically encrypted read/write वर परततो, record protection कधीही bypass करत नाही.
- Zero-copy receive: HTTP/2 च्या `chunk_managed` ने pooled frame chunks थेट परतवते; HTTP/1.1 connection read window मधून एक copy करून लगेच window परतवतो.
- Monomorphized middleware: `AsyncFn`, `Next`, `pipe` आणि `Middleware` zero-boxing pipeline तयार करतात, retry, timeout आणि authentication header सर्व compile-time inline होतात.
- Strict message protection: conflicting `Content-Length`, `Transfer-Encoding` आणि `Content-Length` एकत्र असणे, obs-fold इत्यादी request smuggling जोखीम reject केली जाते.
- Optional JSON: फक्त `json` feature on केल्यास `sonic-rs` include होतो, default build मध्ये JSON dependency नाही.
- डिफॉल्ट कंटेंट नेगोशिएशन आणि स्ट्रीमिंग डीकंप्रेशन: कॉलरने स्पष्टपणे `accept-encoding` निर्दिष्ट केलेले नसेल आणि `Range`/`HEAD` वापरलेले नसेल, तर स्वयंचलितपणे `zstd, br, gzip` पाठवले जाते; रिस्पॉन्स बॉडी `chunk_managed`, `into_buf` आणि `json` मध्ये इन्क्रीमेंटलपणे डीकोड केली जाते; `auto_decompress(false)` मूळ कंप्रेस्ड बाइट्स जतन करते, तर डीकंप्रेशनमध्ये अपयश आल्यास कनेक्शन पॉइजन होते आणि ते पूलमध्ये परत केले जात नाही. `compress` फीचर डिफॉल्टनुसार सक्षम असते.

## वापर आणि इंटरफेस

खालील उदाहरण `examples/req_basic.rs` शी संबंधित आहे, deterministic simulated backend वर keep-alive server start करून, retry middleware, authentication header middleware, thread-local `get`/`post` आणि `into_buf` क्रमाने demo करतो.

```rust
//! Deterministic simulated backend वर चालणारा HTTP/1.1 demo.
//!
//! Program आधी in-process keep-alive server start करतो, पहिला response हद्दपणे truncate करून retry middleware ला काम मिळवतो,
//! नंतर respectively typed client आणि thread-local convenience functions द्वारे request पाठवतो.
//! संपूर्ण प्रक्रियेत real socket छुपल जात नाही, त्यामुळे कोणत्याही platform वर त्वरित चालतो.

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

/// Demo server ने एकदा वाचण्याची कमाल bytes.
const READ_CHUNK: usize = 4096;

/// Connection ठीक झाल्यावर server ने परतवलेले response body.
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

    // पहिल्या request ला truncate झालेले response मिळते, retry middleware नवीन connection उघडून यशस्वी होते.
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

    // Header middleware साधारण request मध्ये एक field inject करतो.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Convenience path thread-local default client वापरतो.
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

    // Middleware constructor फक्त साधारण value आहे; ही line client hold न केल्यानेही header helper value तयार करता येते याचे demo देते.
    let _mid = header_mid("x-example", "value");
  });
}

/// अधिक bytes वाचून `buf` मध्ये लिहिण्यास सुरू ठेवतो, input संपल्यावर `false` परतवतो.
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

/// एक request header वाचून त्याची लांबी परतवतो.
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

/// Keep-alive request serve करतो; पहिला response हद्दपणे truncate केला आहे.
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

## वैशिष्ट्य-नियंत्रण

By default कोणतीही optional dependency enabled नसते.

- `json`: `sonic-rs` encode/decode on करते, `.json_body()`, `Response::json()` आणि `DefaultResponse::json()` add करते.
- `tls`: `hio_tls`, `rustls` आणि `webpki-roots` सक्रिय करते; HTTPS, अंतर्निहित Mozilla रूट प्रमाणपत्रे, ALPN वाटाघाटी, `ClientBuilder::with_tls_cfg` आणि `with_root_cert` जोडते।

kTLS साठी स्वतंत्र `hio_req` वैशिष्ट्य नाही: ते अवलंबित्व आलेखातील `hio_tls/ktls` द्वारे निर्धारित होते. `Client::ktls_conn_cnt()` आणि `user_tls_size()` मुक्त कनेक्शनच्या अनअपलोड स्थितीचे वर्णन करतात.

`Cargo.toml` च्या dependencies मध्ये आवश्यकता नुसार on करा, उदा. JSON आणि TLS दोन्ही on करणे: `features = ["json", "tls"]`.

## क्लायंट

`ClientBuilder::new(driver)` driver घेते, build नंतर cloneable `Client` मिळते. Clone फक्त reference count एक वाढवतो, सर्व handles connection pool, parser आणि TLS config शेअर करतात.

`Client<D, C = SystemClock>` आणि `ClientBuilder<D, C = SystemClock>` मधील क्लॉक हा जनरिक पॅरामीटर असून, डीफॉल्टने सिस्टम क्लॉक वापरला जातो.

सामान्य configuration:

- `with_timeout(Duration)`: संपूर्ण request ची default deadline, `.timeout()` request-per-request override करू शकतो.
- `with_read_timeout(Duration)`: एका वाचनाचा निष्क्रियता-अवधी; डीफॉल्टने `None`. TLS हँडशेक, प्रतिसाद हेडर आणि प्रतिसाद बॉडीचे चंक-वाचन यांवर हे लागू होते; प्रत्येक डेटा प्राप्तीनंतर टाइमआउट स्वयंचलितपणे रीसेट होते. HTTP/2 मधील चुपटीत मृत कनेक्शन स्वयंचलितपणे बंद करून काढले जातात. `.read_timeout()` द्वारे प्रत्येक विनंतीसाठी हे मूल्य बदलता येते.
- `with_pool_cfg(PoolCfg)`: प्रत्येक site आणि global साठी idle connection limits, idle survival time.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` किंवा `H2PriorKnowledge`.
- `with_max_redirect(u32)`: default 5; 0 केल्यास redirect follow करत नाही.
- `with_resolver(Resolver)`: डीफॉल्ट DNS रिझॉल्व्हर बदलते (डीफॉल्टने `load_system_cfg` वापरून सिस्टमचे DNS कॉन्फिगरेशन लोड केले जाते).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: निष्क्रियता-टाइमस्टॅम्पसाठी वापरला जाणारा क्लॉक बदलते आणि बिल्डरचा क्लॉक पॅरामीटर `C2` मध्ये बदलते; ठराविक चाचणींमध्ये सिम्युलेटेड ड्रायव्हर पास करण्यासाठी वापरले जाते.
- `with_tls_cfg(ClientConfig)`: कॉलरने तयार केलेले संपूर्ण rustls कॉन्फिगरेशन वापरते (अंतर्निहित रूट प्रमाणपत्रे बदलते); बिल्डिंगदरम्यान `alpn_protocols` तरीही ओवरराइट केले जाते आणि ट्रॅफिक की एक्सट्रॅक्शन सक्रिय केले जाते.
- `with_root_cert(der)`: अंतर्निहित Mozilla रूट प्रमाणपत्रांवर (`webpki-roots`) एक अतिरिक्त DER ट्रस्ट-अँकर जोडते.

डीफॉल्टने अंतर्निहित Mozilla रूट प्रमाणपत्रे (`webpki-roots`) सक्रिय असतात, त्यामुळे सामान्य HTTPS साइट्सवर थेट विचारणा करताना अतिरिक्त कॉन्फिगरेशनची गरज भासत नाही. स्व-स्वाक्षरित किंवा खासगी CA आवश्यक असल्यास, `.with_root_cert(der)` वापरून ट्रस्ट-अँकर जोडता येतो किंवा `.with_tls_cfg(cfg)` वापरून संपूर्ण कॉन्फिगरेशन सानुकूलित करता येते.

```rust
// अंतर्निहित रूट प्रमाणपत्रांचा थेट वापर करून सार्वजनिक HTTPS वर पोहोचा; खासगी CA साठी .with_root_cert(der) वापरून ट्रस्ट-अँकर जोडा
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

`Client` मध्ये `get`, `post`, `put`, `delete`, `head`, `patch`, `options` आणि `request(method, url)` उपलब्ध आहेत. `RequestBuilder<'a, D, C>` च्या सर्व मेथड्स चेनेबल आहेत; URL आणि फील्ड्ससाठी कॉलरचे इनपुट `Cow` द्वारे उधार घेतले जाते:

- `header(name, value)`: फील्ड जोडते; नावे स्वयंचलितपणे लोअरकेसमध्ये रूपांतरित केली जातात. नाव आणि मूल्य `&str` मध्ये उधार घेता येतात; 8 पेक्षा कमी फील्ड्स असल्यास ते इनलाइन संग्रहित केले जातात.
- `body_buf(impl IoBuf)`: visible prefix memory body मध्ये copy करतो.
- `body_local(LocalBuf)`: memory body थेट hand over करतो, पुन्हा copy करत नाही.
- `body_file(file, offset, len)`: file range request body म्हणून वापरतो.
- `timeout(Duration)`: या request ची deadline override करतो.
- `read_timeout(Duration)`: या विनंतीचा वाचन-निष्क्रियता-अवधी बदलते.
- `json_body(&T)`: JSON body मध्ये serialize करून content type set करतो.
- `send()`: default pipeline ने send करतो.
- `send_with(mid)`: `Client::execute` बाहेर एक middleware layer wrap करतो.
- `into_request()`: फक्त URL parse करून `Request` परतवतो, custom service composition साठी सुविधाजनक.

`Response` उघडतो:

- `status()`: `StatusCode`; त्याचे `as_u16()` आणि `reason()` वाचता येतात, तसेच `is_success()` / `is_bodyless()` द्वारे त्याची श्रेणी तपासता येते.
- `header(name)`: नावानुसार पहिले field शोधतो, case-insensitive.
- `header_li()`: सर्व फील्ड्स क्रमाने ट्रॅव्हर्स करणारा शून्य-अलोकेशन इटरेटर परत करते.
- `chunk_managed()`: पुढील `LocalBuf` chunk परतवतो, संपल्यावर `None` परतवतो.
- `into_buf()`: उरलेली प्रतिसाद बॉडी एका `LocalBuf` मध्ये एकत्रित करते. डीफॉल्ट क्लायंटचा प्रतिसाद आधीच संपूर्ण बॉडी धारण केलेला असल्यामुळे, त्याचा `into_buf()` बफर समकालिकपणे परत करतो आणि आता `Result` मध्ये वेढलेला नसतो.
- `json::<T>()`: उरलेले response body JSON मध्ये decode करतो.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: पुढील प्रतिसाद बॉडी प्राप्त करतानाचा निष्क्रियता-अवधी वाचते किंवा गतिशीलपणे समायोजित करते.

विनंती-बॉडी, मेथड, स्टेटस-कोड आणि हेडर-पेअरचे प्रकार अनुक्रमे `Body`, `Method`, `StatusCode` आणि `HeaderPair` आहेत. `Method` आणि `StatusCode` हे `hio_http_base::vocab` मधून आले असून, सर्व्हरसोबत त्यांचा एकच संच सामायिक केला जातो. विस्तारित मेथड्ससाठी `custom_method(name)` वापरून RFC 9110 च्या टोकन नियमांनुसार सत्यापन करा; ते मेथड व्हेरिएंट आणि मूळ टोकन परत करते. बिल्डरचा `method(name)` थेट मेथड बदलतो.

## middleware

Middleware `AsyncFn` वर आधारित आहे: service कोणतेही `AsyncFn(Request) -> Result<Response>` असू शकते, middleware `AsyncFn(Request, Next<&S>) -> Result<Response>` आहे. `pipe` दोन्ही combine करतो, `Middleware` combined result आणखी wrap करतो, संपूर्ण lan मध्ये dynamic dispatch नाही.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Configuration store करायच्या middleware साठी `Mid` implement करा: त्याची `run` method internal service generic parameter म्हणून घेते, त्यामुळे helper functions ला specific service type नावाची गरज नसते, तरीही पूर्णपणे monomorphized राहते.

- `retry_mid(RetryCfg)`: केवळ आइडेम्पॉटेंट मेथड्स पुन्हा प्रयत्न करते; डीफॉल्टने दोन पुनर्प्रयत्न केले जातात. `RetryCfg` मध्ये `with_max_retry`, `with_delay` आणि `with_backoff` समर्थित आहेत. अंतर्निहित निकषांमध्ये `UnexpectedEof`, कनेक्शन रीसेट, बंद कनेक्शन आणि टाइमआउ्ट यांचा समावेश होतो. पुनर्वापर करता न येणाऱ्या प्रतिसाद बॉडी असलेल्या विनंत्या (उदा. उघडलेली फाइल) पुन्हा प्रयत्न केल्या जात नाहीत.
- `timeout_mid(Duration)`: single attempt ची deadline, timeout झाल्यास `ReqError::Timeout` परतवतो.
- `header_mid(name, value)`: तो field नसल्यास inject करतो.
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` inject करतो.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` मध्ये मूळ `AsyncFn` मिडलवेअर जोडते, तर `Middleware::with_mid` मध्ये `Mid` कंस्ट्रक्टर जोडते; दोन्ही परस्परांनंतर चेन करता येतात.

## थ्रेड-लोकल डीफॉल्ट क्लायंट

`install_default_client(client)` एक specific client current thread मध्ये install करतो, `clear_default_client()` remove करतो. नंतर free functions थेट call करता येतात, client explicitly hold करण्याची गरज नाही:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

फ्री फंक्शन्समध्ये `get`, `post`, `put`, `delete`, `head`, `patch`, `options` आणि `request(method, url)` यांचा समावेश होतो. ते `DefaultRequestBuilder` परत करतात आणि पाठवल्यानंतर `DefaultResponse` मिळते. डीफॉल्ट स्लॉट `thread_local! { LazyCell<RefCell<Option<...>>> }` वापरून साठवला जातो; वापर नसताना कोणतीही मेमरी अलोकेट केली जात नाही.

ही convenience path specific driver type erase करणे आवश्यक असते, त्यामुळे प्रत्येक call मध्ये एक local future box होते; typed `Client` आणि संपूर्ण middleware pipeline zero-boxing राहते. Client install न झाल्यास send `ReqError::NoDefaultClient` परतवतो.

## connection reuse आणि protocol negotiation

HTTP/1.1 कनेक्शन साइटनिहाय `ConnPool` मध्ये ठेवले जातात. प्रतिसाद मजकूर पूर्णपणे रिकामा झाल्यावर आणि `keep-alive` सक्रिय असताना, लीज `mark_reusable` वापरून पुन्हा पूलमध्ये परतवले जाते; विनंती हेडरमध्ये `Connection: close` असल्यास, प्रतिसादात दीर्घकालीन कनेक्शन असले तरीही पूलमध्ये परत केले जात नाही, आधीच नष्ट केलेली, प्रोटोकॉल त्रुटी किंवा टाइमआउट झालेली कनेक्शन थेट बंद केली जातात. एक्झिक्युटरवरील 1 Hz रिक्लेमेशन हुक उलटलेली निष्क्रिय कनेक्शने साफ करते; `Client::idle_conn_cnt()`, `idle_site_cnt()` मधून पूलची स्थिती पाहता येते; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` आणि `driver` हे उरलेले निरीक्षण प्रवेशबिंदू आहेत.

HTTP/2 कनेक्शन साइटनिहाय सिंगल-कोर मॅपमध्ये संग्रहित केली जातात; एकाच कनेक्शनवरील अनेक विनंत्या प्रत्येकी स्वतंत्र `H2Stream` धारण करतात. कनेक्शनवर `GOAWAY` आल्यास, ट्रान्समिशन अपयशी झाल्यास किंवा कनेक्शन बंद झाल्यास, पुढच्या शोधात ते काढून टाकले जाते आणि आवश्यकतेनुसार नवीन कनेक्शन तयार केले जाते; मॅपमध्ये साइटची कमाल मर्यादा असते आणि ती ओलांडल्यास प्रथम अवापरणीय कनेक्शन काढून टाकल्या जातात. समकालीन स्ट्रीमची संख्या RFC 9113 §5.1.2 नुसार नोंदवलेल्या स्ट्रीमच्या आधारे मोजली जाते: स्थानिकपणे `END_STREAM` पाठवलेल्या स्ट्रीमला अजूनही half-closed मानले जाते आणि रिस्पॉन्स दिशाही समाप्त होईपर्यंत ती समोरच्या पक्षाची क्षमता व्यापून ठेवते. `1xx` मध्यंतरीचे रिस्पॉन्स फेकून दिले जातात आणि समकालीनतेच्या कमाल मर्यादेत मोजले जात नाहीत; `END_STREAM` असलेले `1xx` आणि 8 पेक्षा जास्त `1xx` दोन्ही स्ट्रीम त्रुटीप्रमाणे रीसेट केले जातात; `te` फक्त त्याचे मूल्य `trailers` असल्यासच फॉरवर्ड केले जाते, इतर कनेक्शनसंबंधी फील्ड्स ऑनलाइन केले जात नाहीत. बंद झालेल्या स्ट्रीमवर उशिरा आलेले `DATA` अजूनही कनेक्शन विंडोमध्ये मोजले जातात; त्यांची क्षमता सामान्य रिसेप्शन पाथप्रमाणेच अर्ध-विंडोच्या आधारे बॅचमध्ये परत केली जाते आणि प्रत्येक फ्रेमसाठी `WINDOW_UPDATE` वाढवले जात नाही.

Protocol निवडताना:

- Plaintext plus `H2PriorKnowledge`: `TcpStream` थेट split करून HTTP/2 prior knowledge पाठवतो.
- Plaintext plus इतर policy: HTTP/1.1 वापरतो.
- TLS: हँडशेकनंतर ALPN वाचले जाते; `h2` नेगोशिएट झाल्यास TLS स्ट्रीम विभागून HTTP/2 मध्ये प्रवेश केला जातो. `H2PriorKnowledge` ने `h2` नेगोशिएट केले नसल्यास थेट प्रोटोकॉल त्रुटी परत केली जाते; इतर धोरणांसाठी HTTP/1.1 वर रिट्रीट केले जाते.

URL host IPv4 किंवा IPv6 literal असल्यास थेट connect होतो, DNS query होत नाही; इतर hosts RFC 8305 च्या Happy Eyeballs v2 नुसार process होतात: parallel AAAA आणि A query, family-wise interleaved sort, दर 250 ms ला पुढील connection attempt, पहिली successful connection बाकी cancel करते. एका family च्या query fail किंवा empty असल्याने दुसऱ्या family वर परिणाम होत नाही.

Redirect default maximal 5 hops, 301, 302, 303, 307, 308 समर्थित. 303 आणि 301/302 चे non-idempotent requests `GET` मध्ये बदलतात आणि request body drop होतो, तसेच त्या request body वर्णन करणारे fields delete होतात; 307/308 method आणि re-playable request body राखतात, re-play न झाल्यास response तसेच परतवतो. Relative `Location` RFC 3986 नुसार merge होतो, `#fragment` सारखे fragment-only reference current path आणि query string राखतो, cross-origin jump मध्ये `authorization`, `cookie`, `proxy-authorization` आणि जुने `host` fields delete होतात. Hop limit संपल्यास `ReqError::TooManyRedirect` परतवतो; `with_max_redirect` 0 केल्यास follow करत नाही, थेट `3xx` response परतवतो.

## फाइल रचना

- `src/client/`: क्लायंट, बिल्डर, विनंती आणि प्रतिसाद, डिफॉल्ट क्लायंट तसेच प्रोटोकॉल डिस्पॅच. कार्यानुसार ते `mod.rs` (क्लायंटचा मुख्य भाग आणि प्रोटोकॉल डिस्पॅच), `builder.rs` (क्लायंटचे धोरणे आणि TLS कॉन्फिगरेशन), `h2_pool.rs` (मल्टीप्लेक्स्ड कनेक्शन तालिका व निष्क्रिय कनेक्शने साफ करणे), `request.rs` (विनंती मॉडेल आणि बिल्डर), `response.rs` (प्रतिसाद हेडर व स्ट्रीमिंग प्रतिसाद मजकूर), `conn.rs` (ट्रान्समिशन व कनेक्शन लीज), `redirect.rs` (रीडायरेक्ट पुनर्विनंती) आणि `default.rs` (थ्रेड-लोकल डिफॉल्ट क्लायंट) मध्ये विभागले आहे.
- `src/mid.rs`: `AsyncFn` middleware, `Next`, `pipe`, `Middleware` आणि retry, timeout, header injection.
- `src/auth.rs`: URL parsing आणि 24-byte inline authority.
- `src/pool/`: साइट आणि एकूण आकारानुसार नियंत्रित होणारे निष्क्रिय कनेक्शन पूल तसेच रिक्लेमेशन हुक; ते `mod.rs` (धोरणे), `inner.rs` (साइट तालिका व LRU हीप), `lease.rs` (पूल हँडल्स व लीज) आणि `reclaim.rs` (रिक्लेमेशन हुक) मध्ये विभागले आहे.
- `src/h1/`: HTTP/1.1 हेडर व्ह्यू, चंक्ड रीडिंग आणि विनंती एन्कोडिंग; ते `scan.rs`, `head.rs`, `conn.rs` आणि `encode.rs` मध्ये विभागले आहे. सामान्य व्याकरण आणि रीड विंडो `hio_http1` मधून मिळतात; `scan.rs` मध्ये केवळ HTTP/1.1 साठी विशिष्ट पातळ पॅकेजिंग राखली आहे.
- `src/h2/`: HTTP/2 क्लायंट मल्टीप्लेक्सिंग, द्विदिश फ्लो कंट्रोल, स्ट्रीम स्टेट मशीन आणि कनेक्शन एंट्री पॉइंट; ते `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs` आणि `stream.rs` मध्ये विभागले आहे. फ्रेम एन्कोडिंग/डिकोडिंग आणि स्थिरांक `hio_h2::frame` मधून मिळतात.
- `src/error.rs`: एकसमान `ReqError`; अवलंबून त्रुटी पारदर्शकपणे फॉरवर्ड केल्या जातात.
- `tests/client.rs`: HTTP/1.1, HTTP/2, file upload, redirect, JSON, middleware, default client आणि TLS end-to-end cases.
- `tests/read_timeout.rs`: वाचन निष्क्रियता टाइमआउट, संथ स्ट्रीम रीसेट, मोठ्या बॉडी ट्रंकेशन, रीडायरेक्ट इन्हेरिटन्स आणि HTTP/2 मल्टीप्लेक्स्ड जॉम्बी कनेक्शन हटवणे यांचे टेस्ट केस.
- `tests/h1.rs`: HTTP/1.1 मेसेज स्कॅनिंग आणि हेडर पार्सिंगचे टेस्ट केस.
- `tests/h2.rs`: HPACK codec, frame state machine, flow control, cancel आणि wakeup regression cases.
- `tests/pool.rs`: कनेक्शन पूल लीज, साइटची कमाल मर्यादा आणि रिक्लेमेशनचे टेस्ट केस.
- `tests/miri_mem.rs`: cancel, partial-packet retry, hundred-stream cancel, reclaim-zero आणि thousand-connection density audit.

## tests

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` मधील सिम्युलेशन भाग Miri च्या Tree Borrows आणि कडक सोर्स चेकिंगखाली चालतो; वास्तविक लूपबॅक भाग Linux आणि macOS वर एक हजार अॅक्टिव्ह कनेक्शने तयार करून `ktls_cnt`, `user_tls_size`, `rss_delta_kb` आणि `kb_per_conn` प्रिंट करतो तसेच डिस्क्रिप्टर संख्या पुन्हा मूळ स्थितीत आली आहे की नाही ते तपासतो. Linux वर `ktls` सक्रिय असून कर्नेलमध्ये `tls` मॉड्यूल लोड केलेले असल्यास `ktls_cnt` 1000 आणि `user_tls_size` 0 असावे; अन्यथा यूझर-स्पेस TLS वर परतले जाते आणि प्रत्येक कनेक्शन 2 KB पेक्षा कमी जागा व्यापते.

## कार्यक्षमता मूल्यमापनेचा तपशील

${ ./bench/detail.md }
