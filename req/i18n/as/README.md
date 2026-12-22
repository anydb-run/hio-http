# hio_req

hio-ৰ থ্ৰেড-স্থানীয় HTTP ক্লায়েণ্ট।

ইয়াত URL, সংযোগ পুল, HTTP/1.1 মেছেজ, HTTP/2 মাল্টিপ্লেক্সিং, HPACK, DNS, TLS আৰু JSON একেই স্তৰত ৰাখিছে, কিন্তু প্ৰতিটো অংশ পৰস্পৰ স্বাধীন: প্ৰতিটো সংযোগ কেৱল এটা কোাৰৰ, অৱস্থা `Rc`, `RefCell`, `Cell` ৰ দ্বাৰা পৰিচালিত, গৰম পথত কোনো লক বা পৰমাণু ক্ৰিয়া নাথাকে।

ওপৰৰ স্তৰত সাধাৰণ ক্লিয়েন্টৰ দৰে `get`, `post` আৰু `.await` লিখিব পাৰি, তলৰ স্তৰত একক-কোাৰ সংযোগ পুল আৰু মাল্টিপ্লেক্স সংযোগ পুনৰ্ব্যৱহাৰ কৰা হয়; মিডলৱেৰ Rust 2024 ৰ `AsyncFn` ৰে সংযোজিত, গোটেই চেইনটো কম্পাইল-সময়ত মন'মৰফাইজ, `Box<dyn ...>` সৃষ্টি নহয়।

## কাৰ্যক্ষমতা মূল্যায়ন

${ ./bench.md }

## মূল বৈশিষ্ট্য

- একক-কোাৰ লকমুক্ত: সংযোগ পুল, স্ট্ৰীম টেবুল, ট্ৰাফিক উইন্ড' প্ৰতিটোৱেই থ্ৰেড মালিকীত্ব অনুসৰি মডেল কৰা, কোাৰ-অতিক্ৰমীয়া শেয়াৰ নহয়।
- সংযোগ পুনৰ্ব্যৱহাৰ: HTTP/1.1 খালী সংযোগ সাইট অনুসৰি পুনৰুদ্ধাৰ কৰা হয়, `keep-alive` ৰেসপ'ন্স সম্পূৰ্ণ নিৰ্গত হ'লে স্বয়ংক্ৰিয়ভাৱে পুললৈ ঘূৰি আহে; HTTP/2 সংযোগ সাইট অনুসৰি স্থায়ী আৰু পুনৰ্ব্যৱহাৰ কৰা হয়।
- প্ৰ'ট'কল স্বয়ংক্ৰিয় সাক্ৰমণ: TLS-এ `AlpnPolicy` অনুসৰি `h2` আৰু `http/1.1` প্ৰদান কৰে, হেণ্ডশেকৰ পিছত `alpn_protocol` অনুসৰি মাল্টিপ্লেক্স বা মেছেজ সংযোগ বাছি লয়; প্লেইনেক্সত HTTP/2 পূৰ্বজ্ঞ প্ৰাস্তাৱলিক ব্যৱহাৰ কৰিব পাৰি।
- শূন্য-কপি আপল'ড: `.body_file(file, offset, len)` প্লেইনেক্স বা কেৰনেল-অফল'ড সংযোগত `send_file` ৰে যায়; ইউজাৰ-ষ্টেট TLS-ত স্বয়ংক্ৰিয়ভাৱে এনক্ৰিপ্টেড ৰিড/ৰাইটলৈ ঘূৰি, ৰেক'ৰ্ড সংৰক্ষণ কেতিয়াও চৰচা নকৰা।
- শূন্য-কপি গ্ৰহণ: HTTP/2 ৰ `chunk_managed` পুলাইজড ফ্ৰেম ব্লক প্ৰাস্তাৱলিক ঘূৰাই দিয়ে; HTTP/1.1 সংযোগৰ পঢ়া উইন্ড'ৰ পৰা এটা কপি কৰি দৰ্ঘেই উইন্ড' ঘূৰাই দিয়া হয়।
- মন'মৰফাইজড মিডলৱেৰ: `AsyncFn`, `Next`, `pipe` আৰু `Middleware` শূন্য-বক্সিং পাইপলাইন গঠন কৰে, ৰিট্ৰাই, টাইমআউট আৰু প্ৰমাণন হেডাৰ সকলো কম্পাইল-সময়ত ইনলাইন কৰা।
- কঠ'ৰ মেছেজ সুৰক্ষা: সংঘৰ্ষপূৰ্ণ `Content-Length`, `Transfer-Encoding` আৰু `Content-Length` একেলগে থাকি, obs-fold আদি প্ৰাৰ্থনা-স্মাৰ্টিং বিপদ সকলো নাকচ কৰা হয়।
- পৰিৱৰ্তনশীল JSON: কেৱল `json` ফিচাৰ সক্ৰিয় কৰিলেহে `sonic-rs` অন্তৰ্ভুক্ত কৰা হয়, ডিফ'ল্ট বীল্ডত JSON নিৰ্ভৰশীলতা নাথাকে।
- ডিফল্ট কনটেণ্ট নেগোচিয়েচন আৰু ষ্ট্ৰীমিং ডিকম্প্ৰেচন: কলাৰে স্পষ্টভাৱে `accept-encoding` ঘোষণা নকৰা আৰু `Range`/`HEAD` ব্যৱহাৰ নকৰা অৱস্থাত স্বয়ংক্ৰিয়ভাৱে `zstd, br, gzip` পঠিয়ায়; ৰেছপন্স বডি `chunk_managed`, `into_buf` আৰু `json`-ত ক্ৰমবৰ্ধমানভাৱে ডিকোড কৰা হয়; `auto_decompress(false)`-এ মূল কম্প্ৰেছড বাইটসমূহ অক্ষুণ্ণ ৰাখে, আৰু ডিকম্প্ৰেচন বিফল হ’লে কানেকচনটো বিষাক্ত কৰি পুনৰ পুললৈ ঘূৰাই নিদিয়ে। `compress` ফিচাৰ ডিফল্টত সক্ৰিয় থাকে।

## ব্যৱহাৰ আৰু ইণ্টাৰফেচ

তলৰ উদাহৰণ `examples/req_basic.rs`-ৰ সৈতে মিলে, নিৰ্ধাৰীত প্ৰত্যাৰ্হ প্ৰ'থৰত কেপ-অলাইৱ স'ৰ্ভাৰ চলাই ৰিট্ৰাই মিডলৱেৰ, প্ৰমাণন হেডাৰ মিডলৱেৰ, থ্ৰেড-স্থানীয় `get`/`post` আৰু `into_buf` ক্ৰমে প্ৰদৰ্শন কৰে।

```rust
//! নিৰ্ধাৰীত প্ৰত্যাৰ্হ প্ৰ'থৰত চলন কৰা HTTP/1.1 প্ৰদৰ্শন।
//!
//! প্ৰগ্ৰামটো প্ৰথমে প্ৰ'চেশ-আভ্যন্তৰীণতে কেপ-অলাইৱ স'ৰ্ভাৰ চলাই, প্ৰথম ৰেসপ'ন্স ইচ্ছাকৃতভাৱে কেটাউন কৰি ৰিট্ৰাই মিডলৱেৰক কাম দিয়া,
//! তাৰ পিছত টাইপেড ক্লিয়েন্ট আৰু থ্ৰেড-স্থানীয় সুবিধা-ফাংকশ্যনৰে প্ৰাৰ্থনা পঠিয়াওঁ।
//! গোটেই প্ৰক্ৰিয়াত প্ৰকৃত ছ'কেটৰ সৈতে সম্পৰ্ক নাই, সেয়ে প্ৰতিটো প্লেটফৰ্মত তৎক্ষণাৎ চলিব পাৰে।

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

/// প্ৰদৰ্শন স'ৰ্ভাৰৰ এক পঢ়াত সৰ্বাধিক বাইট সংখ্যা।
const READ_CHUNK: usize = 4096;

/// সংযোগ স্বাভাৱিক হ'লৰ পিছত স'ৰ্ভাৰে ঘূৰাই দিয়া ৰেসপ'ন্স বডি।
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

    // প্ৰথম প্ৰাৰ্থনাই কেটাউন ৰেসপ'ন্স সন্মুখীন হয়, ৰিট্ৰাই মিডলৱেৰে আন এটা সংযোগ খুলি সফল হয়।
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

    // হেডাৰ মিডলৱেৰে সাধাৰণ প্ৰাৰ্থনাত এটা ফিল্ড ইনজেক্ট কৰে।
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // সুবিধা-পথত থ্ৰেড-স্থানীয় ডিফ'ল্ট ক্লিয়েন্ট ব্যৱহাৰ কৰা হয়।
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

    // মিডলৱেৰ ক'ন্ষ্ট্ৰাক্টাৰ কেৱল সাধাৰণ মান; এই লাইনত ক্লিয়েন্ট হেল্ড নকৰাকৈও হেডাৰ সহকাৰী মান গঠন কৰাটো প্ৰদৰ্শন কৰা হ'ল।
    let _mid = header_mid("x-example", "value");
  });
}

/// `buf`-ত অধিক বাইট পঢ়ি লিখি থাকে, ইনপুট শেষত `false` ঘূৰাই দিয়ে।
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

/// এটা ৰিকোৱেষ্ট হেডাৰ পঢ়ি ইয়াৰ দৈৰ্ঘ্য ঘূৰাই দিয়ে।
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

/// কেপ-অলাইৱ প্ৰাৰ্থনা সেৱা; প্ৰথম ৰেসপ'ন্স ইচ্ছাকৃতভাৱে কেটাউন।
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

## বৈশিষ্ট্য নিয়ন্ত্ৰণ

ডিফ'ল্টতে কোনো পৰিৱৰ্তনশীল নিৰ্ভৰশীলতা সক্ৰিয় নহয়।

- `json`: `sonic-rs` এনক'ড/ডিক'ড সক্ৰিয় কৰে, `.json_body()`, `Response::json()` আৰু `DefaultResponse::json()` যোগ কৰে।
- `tls`: `hio_tls`, `rustls` আৰু `webpki-roots` সক্ৰিয় কৰে, HTTPS, অন্তৰ্নিহিত Mozilla ৰুট সনদ, ALPN সমঝোতা, `ClientBuilder::with_tls_cfg` আৰু `with_root_cert` যোগ কৰে।

kTLS-ৰ কোনো স্বতন্ত্ৰ `hio_req` বৈশিষ্ট্য নাই: ইয়াক নিৰ্ভৰতা-চিত্ৰৰ `hio_tls/ktls`-এ নিৰ্ধাৰণ কৰে। `Client::ktls_conn_cnt()` আৰু `user_tls_size()`-এ নিষ্ক্ৰিয় সংযোগসমূহৰ আনলোডিং অৱস্থা জানায়।

`Cargo.toml` ৰ নিৰ্ভৰশীলতাত প্ৰয়োজন অনুসৰি খোলক, যেনে JSON আৰু TLS একেলগে সক্ৰিয় কৰা: `features = ["json", "tls"]`।

## ক্লিয়েন্ট

`ClientBuilder::new(driver)` এটা ড্ৰাইভাৰ গ্ৰহণ কৰে, বীল্ড কৰাৰ পিছত ক্ল'ন-যোগ্য `Client` পোৱা যায়। ক্ল'নে কেৱল এটা চৰাই-গণনা বৃদ্ধি কৰে, সকলো হেণ্ডল সংযোগ পুল, পাৰ্সাৰ আৰু TLS কনফিগেচ্যন শেয়াৰ কৰে।

`Client<D, C = SystemClock>` আৰু `ClientBuilder<D, C = SystemClock>`-ৰ ঘড়ীটো এটা জেনেৰিক পেৰামিটাৰ; ডিফল্টভাৱে ছিষ্টেম ঘড়ী ব্যৱহাৰ কৰা হয়।

সাধাৰণ কনফিগেচ্যন:

- `with_timeout(Duration)`: গোটেই প্ৰাৰ্থনাৰ ডিফ'ল্ট মেয়াদ, `.timeout()` প্ৰাৰ্থনা অনুসৰি ওভাৰৰাইড কৰিব পাৰি।
- `with_read_timeout(Duration)`: এটা পঢ়া কাৰ্যৰ নিষ্ক্ৰিয় সময়সীমা; ডিফল্ট `None`। ই TLS হেণ্ডশেক, ৰেছপন্স হেডাৰ আৰু ৰেছপন্স বডিৰ খণ্ড-প্ৰাপ্তি অতিক্ৰম কৰে; প্ৰতিবাৰ তথ্য পোৱাৰ লগে লগে সময়সীমা স্বয়ংক্ৰিয়ভাৱে পুনৰ সেট হয়, HTTP/2-ৰ নিঃশব্দ মৃত সংযোগ স্বয়ংক্ৰিয়ভাৱে বন্ধ কৰি আঁতৰাই দিয়া হয়, `.read_timeout()`-এ অনুৰোধ অনুসৰি ইয়াক অতিক্ৰম কৰিব পাৰে।
- `with_pool_cfg(PoolCfg)`: প্ৰতিটো সাইট আৰু গ্ল'বেল খালী সংযোগৰ সীমা, খালী অৱস্থাত ৰাহিৰ সময়।
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` বা `H2PriorKnowledge`।
- `with_max_redirect(u32)`: ডিফ'ল্ট ৫; ০ কৰিলে ৰিডাইৰেক্ট ফলো কৰা নহয়।
- `with_resolver(Resolver)`: ডিফল্ট DNS ৰিজলভাৰটো প্ৰতিস্থাপন কৰে (ডিফল্টভাৱে `load_system_cfg`-ৰ জৰিয়তে ছিষ্টেমৰ DNS কনফিগাৰেচন লোড কৰা হয়)।
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: নিষ্ক্ৰিয় টাইমষ্টেম্প ব্যৱহাৰ কৰা ঘড়ীটো প্ৰতিস্থাপন কৰে আৰু বিল্ডাৰৰ ঘড়ী পেৰামিটাৰক `C2`-লৈ সলনি কৰে; নিৰ্দিষ্ট টেষ্টত অনুকৰিত ড্ৰাইভাৰ প্ৰেৰণ কৰা হয়।
- `with_tls_cfg(ClientConfig)`: কলাৰ-পক্ষে নিৰ্মাণ কৰা সম্পূৰ্ণ rustls কনফিগাৰেচন ব্যৱহাৰ কৰে (অন্তৰ্নিহিত ৰুট সনদ প্ৰতিস্থাপন কৰে); নিৰ্মাণৰ সময়ত `alpn_protocols` এতিয়াও অতিক্ৰম কৰা হয় আৰু ট্ৰেফিক কী নিষ্কাশন সক্ৰিয় কৰা হয়।
- `with_root_cert(der)`: অন্তৰ্নিহিত Mozilla ৰুট সনদৰ (`webpki-roots`) ওপৰত এটা DER ট্ৰাষ্ট এংকৰ যোগ কৰে।

ডিফল্টভাৱে অন্তৰ্নিহিত Mozilla ৰুট সনদ (`webpki-roots`) সক্ৰিয় থাকে; সাধাৰণ HTTPS ছাইটলৈ প্ৰত্যক্ষ অনুৰোধ কৰিবলৈ অতিৰিক্ত কনফিগাৰেচনৰ প্ৰয়োজন নহয়। স্ব-হস্তাক্ষৰিত বা ব্যক্তিগত CA প্ৰয়োজন হ'লে `.with_root_cert(der)`-ৰ জৰিয়তে ট্ৰাষ্ট এংকৰ যোগ কৰিব পাৰি, অথবা `.with_tls_cfg(cfg)`-ৰ জৰিয়তে সম্পূৰ্ণ কাষ্টম কনফিগাৰেচন কৰিব পাৰি।

```rust
// অন্তৰ্নিহিত ৰুট সনদ ব্যৱহাৰ কৰি প্ৰত্যক্ষভাৱে পাব্লিক HTTPS অ্যাক্সেছ কৰক; ব্যক্তিগত CA-ৰ বাবে `.with_root_cert(der)`-ৰ জৰিয়তে ট্ৰাষ্ট এংকৰ যোগ কৰিব পাৰি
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

`Client`-এ `get`, `post`, `put`, `delete`, `head`, `patch`, `options` আৰু `request(method, url)` প্ৰদান কৰে। `RequestBuilder<'a, D, C>`-ৰ সকলো মেথড চেইনযোগ্য; URL আৰু ফিল্ডবোৰে `Cow` ব্যৱহাৰ কৰি কলাৰ-পক্ষৰ ইনপুট ঋণ লয়:

- `header(name, value)`: এটা ফিল্ড যোগ কৰে; নামবোৰ একেভাৱে সৰু আখৰলৈ ৰূপান্তৰ কৰা হয়। নাম আৰু মান হিচাপে `&str` ঋণ ল'ব পাৰি; ফিল্ড ৮টাতকৈ কম হ'লে সেইবোৰ ইনলাইনভাৱে সংৰক্ষণ কৰা হয়।
- `body_buf(impl IoBuf)`: দৃশ্যমান পূৰ্বাৰ্ধ মেম'ৰী বডিলৈ কপি কৰে।
- `body_local(LocalBuf)`: মেম'ৰী বডি প্ৰাস্তাৱলিক হস্তান্তৰ কৰে, আনকি কপি নকৰা।
- `body_file(file, offset, len)`: ফাইল পৰ্যায়ক প্ৰাৰ্থনা বডি হিচাপে ব্যৱহাৰ কৰে।
- `timeout(Duration)`: এই প্ৰাৰ্থনাৰ মেয়াদ ওভাৰৰাইড কৰে।
- `read_timeout(Duration)`: এই অনুৰোধৰ পঢ়া-নিষ্ক্ৰিয় সময়সীমা অতিক্ৰম কৰে।
- `json_body(&T)`: JSON বডিলৈ ছেৰিয়ালাইজ কৰি ক'ণ্টেণ্ট টাইপ স্থাপিত কৰে।
- `send()`: ডিফ'ল্ট পাইপলাইনৰে পঠিয়াওঁ।
- `send_with(mid)`: `Client::execute`-ৰ বাহিৰত আন এটা স্তৰ মিডলৱেৰ লাগোৱে।
- `into_request()`: কেৱল URL পাৰ্স কৰি `Request` ঘূৰাই দিয়ে, কাস্টম স'ৰ্ভেছ সংযোজনৰ সুবিধাৰ বাবে।

`Response` প্ৰকাশ কৰে:

- `status()`: `StatusCode`; ইয়াৰ পৰা `as_u16()` আৰু `reason()` পঢ়িব পাৰি, আৰু `is_success()` / `is_bodyless()`-ৰ জৰিয়তে শ্ৰেণী নিৰ্ণয় কৰিব পাৰি।
- `header(name)`: নামৰে প্ৰথম ফিল্ড সন্ধান কৰে, কেছ-সেন্সিটিভ নহয়।
- `header_li()`: সকলো ফিল্ড লাইন-ক্ৰম অনুসৰি পৰিভ্ৰমণ কৰা শূন্য-আলকটা ইটাৰেটৰ এটা ঘূৰাই দিয়ে।
- `chunk_managed()`: পৰৱৰ্তী `LocalBuf` খণ্ড ঘূৰাই দিয়ে, শেষত `None` ঘূৰাই দিয়ে।
- `into_buf()`: বাকী থকা ৰেছপন্স বডিটো এটা `LocalBuf`-ত একত্ৰিত কৰে। ডিফল্টভাৱে ক্লায়েণ্টৰ ৰেছপন্সে ইতিমধ্যে সম্পূৰ্ণ ৰেছপন্স বডি ধাৰণ কৰি থাকে; সেয়েহে ইয়াৰ `into_buf()`-এ বাফাৰটো সমকালীনভাৱে ঘূৰাই দিয়ে আৰু `Result`-ত আৱৰ্ণ নকৰে।
- `json::<T>()`: বাকী ৰেসপ'ন্স বডি JSON-লৈ ডিক'ড কৰে।
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: পৰৱৰ্তী ৰেছপন্স বডি গ্ৰহণৰ নিষ্ক্ৰিয় সময়সীমা পঢ়ে বা গতিশীলভাৱে সলনি কৰে।

ৰিকুৱেছ্ট বডি, মেথড, ষ্টেটাছ ক'ড আৰু হেডাৰ-পেয়াৰৰ টাইপ ক্ৰমে `Body`, `Method`, `StatusCode` আৰু `HeaderPair`। `Method` আৰু `StatusCode` `hio_http_base::vocab`-ৰ পৰা আহে আৰু ছাৰ্ভাৰৰ সৈতে একে সংস্কৰণ ভাগ কৰে। কাষ্টম মেথডৰ বাবে `custom_method(name)`-এ RFC 9110-ৰ token ব্যাকৰণ অনুসৰি যাচাই কৰে আৰু মেথড ভেৰিয়েণ্ট তথা মূল token ঘূৰাই দিয়ে; বিল্ডাৰৰ `method(name)`-এ মেথডটো প্ৰত্যক্ষভাৱে প্ৰতিস্থাপন কৰে।

## মিডলৱেৰ

মিডলৱেৰ `AsyncFn`-ৰ ওপৰত: স'ৰ্ভেছ হৈছে যিকোনো `AsyncFn(Request) -> Result<Response>`, মিডলৱেৰ হৈছে `AsyncFn(Request, Next<&S>) -> Result<Response>`। `pipe` দুয়োটা সংযোজিত কৰে, `Middleware`-এ সংযোজন ফলটো আকৌ বক্স কৰে, গোটেই চেইনত ডাইনামিক ডিছপাচ নাথাকে।

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

কনফিগেচ্যন ৰাখিব লগা মিডলৱেৰ `Mid`-এ ৰাখিব পাৰে: ইয়াৰ `run` পদ্ধতিয়ে ভিতৰৰ স'ৰ্ভেছক জেনেৰিক প্যাপাৰেমিটা হিচাপে লয়, সেয়ে সহকাৰী ফাংকশ্যনে সংক্ৰিষ্ট স'ৰ্ভেছ টাইপ নাম দিব নালাগে, তথাপি সম্পূৰ্ণ মন'মৰফাইজড।

- `retry_mid(RetryCfg)`: কেৱল পাৱাৰমেণ্ট মেথডসমূহ পুনৰ চেষ্টা কৰে; ডিফল্টভাৱে দুবাৰ পুনৰ চেষ্টা কৰা হয়। `RetryCfg`-এ `with_max_retry`, `with_delay` আৰু `with_backoff` সমৰ্থন কৰে; অন্তৰ্নিহিত নিৰ্ণয়ে `UnexpectedEof`, সংযোগ পুনৰাৰম্ভ, বন্ধ হোৱা পাইপ আৰু টাইমআউট অতিক্ৰম কৰে। পুনৰ পঠিয়াব নোৱাৰা ৰেছপন্স বডি থকা অনুৰোধ (যেনে খোলা ফাইল) পুনৰ চেষ্টা কৰা নহয়।
- `timeout_mid(Duration)`: একেটা প্ৰত্যাৰ্হৰ মেয়াদ, টাইমআউটত `ReqError::Timeout` ঘূৰাই দিয়ে।
- `header_mid(name, value)`: এই ফিল্ড নাথাকিলে ইনজেক্ট কৰে।
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` ইনজেক্ট কৰে।

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with`-এ প্ৰকৃত `AsyncFn` মিডলৱেৰ সংযোগ কৰে, `Middleware::with_mid`-এ `Mid` ক'ন্ষ্ট্ৰাক্টাৰ সংযোগ কৰে, দুয়োটা পৰিৱৰ্তনে চেইনড সংযোজন কৰিব পাৰি।

## থ্ৰেড-স্থানীয় ডিফ'ল্ট ক্লিয়েন্ট

`install_default_client(client)`-এ এটা সংক্ৰিষ্ট ক্লিয়েন্ট বৰ্তমান থ্ৰেডত ইনষ্টল কৰে, `clear_default_client()`-ই মুছে। তাৰ পিছত প্ৰাস্তাৱলিক ফ্ৰি ফাংকশ্যন কল কৰিব পাৰি, ক্লিয়েন্ট স্বচ্ছভাৱে হেল্ড কৰিব লাগিব না:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

মুক্ত ফাংচনসমূহৰ ভিতৰত `get`, `post`, `put`, `delete`, `head`, `patch`, `options` আৰু `request(method, url)` আছে; এইবোৰে `DefaultRequestBuilder` ঘূৰাই দিয়ে আৰু প্ৰেৰণৰ পিছত `DefaultResponse` পোৱা যায়। ডিফল্ট ষ্লটবোৰ `thread_local! { LazyCell<RefCell<Option<...>>> }`-ৰ জৰিয়তে সংৰক্ষণ কৰা হয়; ব্যৱহাৰ নকৰা অৱস্থাত কোনো আলকটা নহয়।

এই সুবিধা-পথত সংক্ৰিষ্ট ড্ৰাইভাৰ টাইপ মুছুৱাব লাগে, সেয়ে প্ৰতি কলত এটা ঠাইীয় ফিউছাৰ বক্স কৰা হয়; টাইপেড `Client` আৰু গোটেই মিডলৱেৰ পাইপলাইন শূন্য-বক্সিং ৰাখে। ক্লিয়েন্ট ইনষ্টল নকৰাকৈ পঠিয়ালে `ReqError::NoDefaultClient` ঘূৰাই দিয়ে।

## সংযোগ পুনৰ্ব্যৱহাৰ আৰু প্ৰ'ট'কল সাক্ৰমণ

HTTP/1.1 সংযোগবোৰ ছাইট অনুসৰি `ConnPool`-ত ৰখা হয়। ৰেছপন্স বডি সম্পূৰ্ণৰূপে খালী কৰা হৈ `keep-alive` বৈধ থাকিলে, `mark_reusable`-ৰ জৰিয়তে ভাড়াৰ সংযোগটো পুললৈ ঘূৰাই দিয়া হয়। ৰিকুৱেছ্ট হেডাৰত `Connection: close` থাকিলে, ৰেছপন্সে স্থায়ী সংযোগ ঘোষণা কৰিলেও সংযোগটো পুললৈ ঘূৰাই দিয়া নহয়; আগতেই পৰিত্যাগ কৰা, প্ৰ'ট'কল-ত্ৰুটিপূৰ্ণ বা টাইমআউট হোৱা সংযোগ প্ৰত্যক্ষভাৱে বন্ধ কৰা হয়। এক্সিকিউটৰৰ ওপৰত থকা 1 Hz পুনৰুদ্ধাৰ টাইমাৰে পুৰণি নিষ্ক্ৰিয় সংযোগবোৰ আঁতৰায়; `Client::idle_conn_cnt()` আৰু `idle_site_cnt()`-ৰ জৰিয়তে পুলৰ অৱস্থা পৰ্যবেক্ষণ কৰিব পাৰি। `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` আৰু `driver` আন পৰ্যবেক্ষণ এণ্ট্ৰিপইণ্ট।

HTTP/2 কানেকচনসমূহ ছাইট অনুসৰি একক-কোৰ মেপত সংৰক্ষণ কৰা হয়; একেটা কানেকচনৰ বহুতো ৰিকুৱেষ্টে প্ৰত্যেকে স্বতন্ত্ৰ `H2Stream` ধাৰণ কৰে। কানেকচনে `GOAWAY` পোৱা, ট্ৰান্সমিচন বিফল হোৱা বা বন্ধ হোৱাৰ পিছত পৰৱৰ্তী সন্ধানত ইয়াক আঁতৰাই প্ৰয়োজন অনুসৰি নতুন কানেকচন সৃষ্টি কৰা হয়; মেপত ছাইটৰ সৰ্বাধিক সীমা থাকে, সীমা অতিক্ৰম হ’লে প্ৰথমে অৱ্যৱহাৰযোগ্য কানেকচনসমূহ অপসাৰণ কৰা হয়। সমকালীন ষ্ট্ৰীমৰ সংখ্যা RFC 9113 §5.1.2 অনুসৰি নথিভুক্ত সক্ৰিয় ষ্ট্ৰীমৰ ভিত্তিত গণনা কৰা হয়: স্থানীয়ভাৱে ইতিমধ্যে `END_STREAM` পঠিওৱা ষ্ট্ৰীমসমূহকো `half-closed` হিচাপে গণনা কৰা হয় আৰু ৰেছপন্স-দিশেও সমাপ্ত নহোৱালৈকে প্ৰতিপক্ষৰ কোটা দখল কৰি থাকে। `1xx` মধ্যৱৰ্তী ৰেছপন্সসমূহ পেলাই দিয়া হয় আৰু সমকালীন সীমাত অন্তৰ্ভুক্ত কৰা নহয়; `END_STREAM` থকা `1xx` আৰু ৮টাতকৈ অধিক `1xx`—উভয়কে ষ্ট্ৰীম ত্ৰুটি হিচাপে ৰিজেট কৰা হয়; `te` কেৱল মান `trailers` হ’লেহে ফৰৱাৰ্ড কৰা হয়, আন কানেকচন-সম্পৰ্কীয় ফিল্ডসমূহ অনলাইন কৰা নহয়। বন্ধ হোৱা ষ্ট্ৰীমত পলমকৈ অহা `DATA`-ও কানেকচন ৱিণ্ড’ত গণনা কৰা হয়; ইয়াৰ কোটা স্বাভাৱিক গ্ৰহণ-পথৰ দৰেই আধা ৱিণ্ড’ৰ ভিত্তিত গোটেই প্ৰতিৰূপে ঘূৰাই দিয়া হয়, ফ্ৰেম অনুসৰি `WINDOW_UPDATE` বৃদ্ধি কৰা নহয়।

প্ৰ'ট'কল বাছনি কৰিলে:

- প্লেইনেক্স + `H2PriorKnowledge`: প্ৰাস্তাৱলিক `TcpStream` বিচ্ছেদ কৰি HTTP/2 পূৰ্বজ্ঞ পঠিয়াওঁ।
- প্লেইনেক্স + আন নীতি: HTTP/1.1 ব্যৱহাৰ।
- TLS: হেণ্ডশেকৰ পিছত ALPN পঢ়া হয়; `h2` নিৰ্বাচিত হ’লে TLS ষ্ট্ৰীমটো বিভক্ত কৰি HTTP/2-ত প্ৰৱেশ কৰোৱা হয়, `H2PriorKnowledge`-এ `h2` নিৰ্বাচিত নকৰিলে পোনপটীয়াকৈ প্ৰ’ট’ক’ল ত্ৰুটি ঘূৰাই দিয়া হয়, আন কৌশলসমূহে HTTP/1.1-লৈ ৰিটাৰ্ন কৰে।

URL-ৰ হ'ষ্ট IPv4 বা IPv6 লিটাৰেল হ'লে প্ৰাস্তাৱলিক সংযোগ, DNS জৰুৰা নকৰা; আন হ'ষ্ট RFC 8305-ৰ হেপ্পি আইবালাস v2 অনুসৰি প্ৰ'চাৰ কৰা হয়: সমান্তৰাল AAAA আৰু A জৰুৰা, ফেচেলি ইণ্টাৰলিউভড সৰ্টিং, প্ৰতি 250 মিলিছেকেণ্ডত পৰৱৰ্তী সংযোগ আৰম্ভ, প্ৰথম সফলজনে জয় আৰু বাকী চেষ্টা বাতিল। এটা ফেচেলি জৰুৰা ব্যৰ্থ বা খালী হ'লেও আনটো টানি ধৰা নহয়।

ৰিডাইৰেক্ট ডিফ'ল্ট সৰ্বাধিক ৫ হ'প, 301, 302, 303, 307, 308 সমৰ্থিত। 303 আৰু 301/302-ৰ অ-আইডেমপ'টেণ্ট প্ৰাৰ্থনা `GET`-লৈ ৰূপান্তৰ কৰি প্ৰাৰ্থনা বডি বৰ্জন কৰে, একেলগে সেই বডি-বিৱৰ্ণ ফিল্ড মুছে; 307/308-এ মেথ'ড আৰু পুনৰায় পঠিয়াব পৰা প্ৰাৰ্থনা বডি ৰাখে, পুনৰায় পঠিয়াব নোৱাৰাকৈত ৰেসপ'ন্স কঁচা ৰূপত ঘূৰাই দিয়ে। আপেক্ষিক `Location` RFC 3986 অনুসৰি মিলাই, `#fragment`-ৰ দৰে কেৱল ফ্ৰেমেন্টত পোৱা ৰেফাৰেন্স বৰ্তমান পথ আৰু কোৱাৰী টাৰি ৰাখে, ক্ৰ'ছ-ৰ'স হ'পত `authorization`, `cookie`, `proxy-authorization` আৰু পুৰণি `host` ফিল্ড মুছে। হ'প শেষত `ReqError::TooManyRedirect` ঘূৰাই দিয়ে; `with_max_redirect` ০ কৰিলে ফলো নকৰি প্ৰাস্তাৱলিক `3xx` ৰেসপ'ন্স ঘূৰাই দিয়ে।

## ফাইলৰ বিন্যাস

- `src/client/`: ক্লায়েণ্ট, বিল্ডাৰ, অনুৰোধ আৰু প্ৰতিক্ৰিয়া, ডিফল্ট ক্লায়েণ্ট আৰু প্ৰট'ক'ল বণ্টন। কাৰ্য অনুসৰি ইয়াক `mod.rs` (ক্লায়েণ্টৰ মূল অংশ আৰু প্ৰট'ক'ল বণ্টন), `builder.rs` (ক্লায়েণ্টৰ নীতি আৰু TLS কনফিগাৰেচন), `h2_pool.rs` (মাল্টিপ্লেক্সড সংযোগৰ তালিকা আৰু নিষ্ক্ৰিয় সংযোগ পৰিষ্কাৰ), `request.rs` (অনুৰোধ মডেল আৰু বিল্ডাৰ), `response.rs` (প্ৰতিক্ৰিয়াৰ হেডাৰ আৰু স্ট্ৰীমিং প্ৰতিক্ৰিয়া-দেহ), `conn.rs` (স্থানান্তৰ আৰু সংযোগ-লিজ), `redirect.rs` (পুনৰ্নিৰ্দেশ পুনৰ-প্ৰেৰণ), `default.rs` (থ্ৰেড-ল'কেল ডিফল্ট ক্লায়েণ্ট) হিচাপে বিভক্ত কৰা হৈছে।
- `src/mid.rs`: `AsyncFn` মিডলৱেৰ, `Next`, `pipe`, `Middleware` আৰু ৰিট্ৰাই, টাইমআউট, হেডাৰ ইনজেক্স্যন।
- `src/auth.rs`: URL পাৰ্সিং আৰু 24 বাইট ইনলাইন অথ'ৰিটি।
- `src/pool/`: সাইট আৰু মুঠ সংখ্যা অনুসৰি নিয়ন্ত্ৰিত নিষ্ক্ৰিয় সংযোগ পুল আৰু পুনৰুদ্ধাৰ হুক; ইয়াক `mod.rs` (নীতি), `inner.rs` (সাইট-তালিকা আৰু LRU হিপ), `lease.rs` (পুল হেণ্ডল আৰু লিজ), `reclaim.rs` (পুনৰুদ্ধাৰ হুক) হিচাপে বিভক্ত কৰা হৈছে।
- `src/h1/`: HTTP/1.1 হেডাৰ ভিউ, চাংকড পঢ়া আৰু অনুৰোধ এনক'ডিং; ইয়াক `scan.rs`, `head.rs`, `conn.rs`, `encode.rs` হিচাপে বিভক্ত কৰা হৈছে। সাধাৰণ ব্যাকৰণ আৰু পঢ়াৰ উইণ্ড' `hio_http1`ৰ পৰা আহে, আৰু `scan.rs`ত কেৱল HTTP/1.1ৰ বাবে বিশেষীকৃত পাতল আবৰণ ৰখা হৈছে।
- `src/h2/`: HTTP/2 ক্লায়েণ্ট মাল্টিপ্লেক্সিং, দ্বিমুখী ফ্ল' কণ্ট্ৰ'ল, স্ট্ৰীম স্টেট মেচিন আৰু সংযোগ ইণ্ট্ৰি পইণ্ট; ইয়াক `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs` হিচাপে বিভক্ত কৰা হৈছে। ফ্ৰেম এনক'ডিং-ডিক'ডিং আৰু ধ্ৰুৱকবোৰ `hio_h2::frame`ৰ পৰা আহে।
- `src/error.rs`: একীভূত `ReqError`, নিৰ্ভৰশীল ত্ৰুটি স্বচ্ছভাৱে ফৰৱাৰ্ড।
- `tests/client.rs`: HTTP/1.1, HTTP/2, ফাইল আপল'ড, ৰিডাইৰেক্ট, JSON, মিডলৱেৰ, ডিফ'ল্ট ক্লিয়েন্ট আৰু TLS এণ্ড-ত' এণ্ড কেস।
- `tests/read_timeout.rs`: পঢ়াৰ নিষ্ক্ৰিয়তা-টাইমআউট, ধীৰ স্ট্ৰীম ৰিজেট, ডাঙৰ বডি ট্ৰেংকেচন, পুনৰ্নিৰ্দেশৰ উত্তৰাধিকাৰ আৰু HTTP/2 মাল্টিপ্লেক্সিংৰ জম্বি সংযোগ অপসাৰণৰ কেছ।
- `tests/h1.rs`: HTTP/1.1 মেছেজ স্কেনিং আৰু হেডাৰ পাৰ্সিংৰ কেছ।
- `tests/h2.rs`: HPACK এন/ডিক'ডিং, ফ্ৰেম ষ্টেট মেচিন, ট্ৰাফিক নিয়ন্ত্ৰণ, ক্যান্সেল আৰু ৱেক-আপ ৰিগ্ৰেছ্যন কেস।
- `tests/pool.rs`: সংযোগ পুলৰ লিজ, সাইটৰ সৰ্বাধিক সীমা আৰু পুনৰুদ্ধাৰৰ কেছ।
- `tests/miri_mem.rs`: ক্যান্সেল, আধা-পেকেট ৰিট্ৰাই, শ' টা স্ট্ৰীম ক্যান্সেল, ৰিকোৱাৰী শূন্যক্ৰমে আৰু হাজাৰ সংযোগ ঘনত্ব ব'ডিট।

## পৰীক্ষা

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs`-ৰ সিমুলেচন অংশ Miri ৰ ট্ৰি ব'ৰ'উছ আৰু কঠ'ৰ ছ'চ চেকত চলি যায়; প্ৰকৃত লুপবেক অংশ Linux আৰু macOS-ত হাজাৰ কেপ-অলাইৱ সংযোগ গঠন কৰি `ktls_cnt`, `user_tls_size`, `rss_delta_kb` আৰু `kb_per_conn` প্ৰিণ্ট কৰি, ডিছক্ৰি'টৰ সংখ্যা আৰম্ভ-বিন্দুলৈ ঘূৰি আহিল পৰীক্ষা কৰে। Linux-ত `ktls` সক্ৰিয় আৰু কেৰনেলে `tls` ম'ডুল ল'ড কৰা হৈ থাকিলে, `ktls_cnt` 1000 আৰু `user_tls_size` 0 হ'ব লাগে; নহ'লে ইউজাৰ-ষ্টেট TLS-লৈ ঘূৰি, প্ৰতি সংযোগত 2 KB-তকৈ কম প্ৰয়োগ।

## কাৰ্যক্ষমতা মূল্যায়নৰ বিৱৰণী

${ ./bench/detail.md }
