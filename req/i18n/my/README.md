# hio_req

hio ၏ thread-local HTTP ချိတ်ဆက်ကောင်တာ။

URL, connection pool, HTTP/1.1 messages, HTTP/2 multiplexing, HPACK, DNS, TLS နှင့် JSON ကို တစ်ပင်လမ်းမတစ်လမ်းတွင် စုစည်းထားသော်လည်း အပိုင်းအစတစ်ခုစီသည် ပြွေလွတ်ဖြစ်သည်: connection တစ်ခုချင်းစီသည် core တစ်ခုတည်းကို ပိုင်ဆိုင်ပြီး၊ state များကို `Rc`, `RefCell`, `Cell` ဖြင့် စီမံခန့်ခွဲသည်၊ hot path မှာ lock များနှင့် atomic operations မရှိပါ။

Layer အပေါ်တွင် သုံးသော client များကဲ့သို့ `get`, `post` နှင့် `.await` ကို ရေးနိုင်ပြီး၊ အောက်ယူနစ်မှာ single-core connection pool နှင့် multiplexed connections များကို အသုံးပြုလျက်ရှိသည်; middleware သည် Rust 2024 ၏ `AsyncFn` ဖြင့် compose လုပ်ပြီး၊ chain တစ်ခုလုံးကို compile-time တွင် monomorphize လုပ်ကာ `Box<dyn ...>` မဖြစ်စေပါ။

## စွမ်းဆောင်ရည်တိုင်းတာမှု

${ ./bench.md }

## အဓိဂုဏ်သတ္တိများ

- Single-core lock-free: connection pool, stream table, flow window များအားလုံးသည် thread ownership ဖြင့် model လုပ်ထားပြီး core များအကြား share မလုပ်ပါ။
- Connection reuse: HTTP/1.1 idle connection များကို site နှင့်အတူ recycle လုပ်ပြီး၊ `keep-alive` response များကို drain ပြီးနောက် pool သို့ အလိုအလျောက် ပြန်ပို့သည်; HTTP/2 connection များကို site နှင့်အတူ တည်တံ့အသုံးပြုပြီး reuse လုပ်သည်။
- Protocol auto-negotiation: TLS သည် `AlpnPolicy` ဖြင့် `h2` နှင့် `http/1.1` ကို supply လုပ်ပြီး၊ handshake ပြီးနောက် `alpn_protocol` ဖြင့် multiplexing သို့ message connection ကို ရွေးချယ်သည်; plaintext connection တွင် HTTP/2 prior knowledge ကို တိုက်ရိုက်သုံးနိုင်သည်။
- Zero-copy upload: `.body_file(file, offset, len)` သည် plaintext သို့မဟုတ် kernel-offloaded connections တွင် `send_file` ကို သုံးသည်; user-space TLS တွင် အလိုအလျောက် encrypted read/write သို့ ပြန်ကျသွားပြီး၊ record protection ကို အမြဲမဝင်ရောက်ပါ။
- Zero-copy receive: HTTP/2 ၏ `chunk_managed` သည် pooled frame chunks ကို တိုက်ရိုက် return လုပ်သည်; HTTP/1.1 သည် connection read window မှ ခွဲစိတ် copy ပြီး ချက်ချင်းပဲ window ကို ပြန်ပေးသည်။
- Monomorphized middleware: `AsyncFn`, `Next`, `pipe` နှင့် `Middleware` သည် zero-boxing pipeline ဖြစ်စေပြီး၊ retry, timeout နှင့် auth headers များအားလုံးကို compile-time တွင် inline လုပ်သည်။
- Strict message protection: `Content-Length` တုံ့ဆက်မှုများ၊ `Transfer-Encoding` နှင့် `Content-Length` တစ်ပြိုင်နက်ရှိနေမှု၊ obs-fold စသည့် request smuggling ဝန်ရဲများကို အားလုံး reject လုပ်သည်။
- Optional JSON: `json` feature ကို ဖွင့်ထားသည့်အခါ သာမက `sonic-rs` ကို introduce လုပ်ပြီး၊ default build တွင် JSON dependency မရှိပါ။
- အလိုအလျောက် အကြောင်းအရမ်းကိုယ်စားလွယ်ချယ်မှုနှင့် စီးဆင်းကာ ဖိသိပ်မှုဖွင့်ခြင်း: ခေါ်ဆိုသူက `accept-encoding` ကို ထင်ထင်ရှားရှား မဖော်ပြဘဲ `Range`/`HEAD` ကိုလည်း မသုံးပါက `zstd, br, gzip` ကို အလိုအလျောက် ပို့ဆောင်သည်။ တုံ့ပြန်ချက်အကြောင်းအရာကို `chunk_managed`၊ `into_buf` နှင့် `json` တို့တွင် တစ်စိတ်တစ်ပိုင်းစီ ဖော်ဖျက်သည်။ `auto_decompress(false)` သည် မူလဖိသိပ်ထားသော ဘိုက်များကို ထိန်းသိမ်းထားပြီး ဖွင့်ဖျက်မှုအောင်မြင်မှုမရှိပါက ချိတ်ဆက်မှုကို ပျက်စီးစေကာ ပြန်လည်အသုံးပြုရန် ဘဏ်ထဲသို့ မပြန်ပေးပေ။ `compress` လုပ်ဆောင်ချက်သည် မူလကတည်းက ဖွင့်ထားသည်။

## အသုံးပြုမှုနှင့် interface များ

ဥပမာသည် `examples/req_basic.rs` နှင့် ကိုက်ညီပြီး၊ deterministic mock backend ပေါ်တွင် keepalive server ကို စတင်ကာ retry middleware, auth header middleware, thread-local `get`/`post` နှင့် `into_buf` တို့ကို အစဉ်လိုက် ပြသသည်။

```rust
//! deterministic mock backend ပေါ်တွင် အလုပ်လုပ်သော HTTP/1.1 demo။
//!
//! အစပိုင်းတွင် process အတွင်း active server တစ်ခုကို စတင်ထားပြီး၊ ပထမဆုံး response ကို တမင်ဖြတ်တောက်ထားသဖြင့် retry middleware တွင် လုပ်စရာရှိလာစေသည်၊
//! ထို့နောက် type-annotated client နှင့် thread-local convenience function များဖြင့် request များကို အသီးသီး ဖြစ်ပေါ်စေသည်။
//! တစ်လျှောက်တိုင်း real socket မထိသင့်သဖြင့်၊ platform မည်သည့်အခါမဆို မြန်မြန်အောင်မြင်စေနိုင်သည်။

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

/// demo server ၏ တစ်ကြိမ်တွင် ဖတ်ရှုနိုင်သော အများဆုံး byte ပမာဏ။
const READ_CHUNK: usize = 4096;

/// connection မှန်ကန်ပြီးနောက် server ၏ ပြန်အပ်သော response body။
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

    // ပထမ request သည် truncated response နှင့် တွေ့ရသည်၊ retry middleware သည် connection အသစ်ဖွင့်ပြီး အောင်မြင်သည်။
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

    // header middleware သည် သာမန် request တွင် field တစ်ခု ထည့်သွင်းသည်။
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // convenience path သည် thread-local default client ကို သုံးသည်။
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

    // middleware constructor သည် သာမန် value တစ်ခုသာဖြစ်ပြီး၊ row မှာ client မပိုင်ဘဲ header auxiliary value ကို ဖြစ်ပေါ်စေနိုင်ကြောင်း သက်သေပြသည်။
    let _mid = header_mid("x-example", "value");
  });
}

/// `buf` သို့ ပိုမိုသော byte များကို ဆက်လက်ဖတ်ရှုပြီး၊ input ပြီးဆုံးလျှင် `false` ကို ပြန်အပ်သည်။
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

/// request header တစ်ခုကို ဖတ်ရှုပြီး ၎င်း၏ length ကို ပြန်အပ်သည်။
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

/// keepalive request များကို serve လုပ်သည်; ပထမ response ကို အဓိပ္ပာယ်ရှိစွာ truncation လုပ်ထားသည်။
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

## Feature gating များ

optional dependency မည်သို့မျှ default တွင် ဖွင့်ထားမှုမရှိပါ။

- `json`: `sonic-rs` encoding/decoding ကို ဖွင့်ပြီး၊ `.json_body()`, `Response::json()` နှင့် `DefaultResponse::json()` တို့ ထပ်လောင်းထည့်သည်။
- `tls`：`hio_tls`၊ `rustls` နှင့် `webpki-roots` တို့ကို enable လုပ်ပြီး HTTPS၊ ပါဝင်သော Mozilla root certificate များ၊ ALPN negotiation၊ `ClientBuilder::with_tls_cfg` နှင့် `with_root_cert` တို့ကို ထည့်သွင်းပေးသည်။

kTLS တွင် သီးခြား `hio_req` feature မရှိပါ။ ၎င်းကို dependency graph အတွင်းရှိ `hio_tls/ktls` က ဆုံးဖြတ်သည်။ `Client::ktls_conn_cnt()` နှင့် `user_tls_size()` တို့က idle connection များ၏ offload အခြေအနေကို ဖော်ပြသည်။

`Cargo.toml` ၏ dependency များတွင် လိုအပ်သည့်အတိုင်း ဖွင့်ပါ၊ ဥပမာ JSON နှင့် TLS ကို တစ်ပြိုင်နက်ဖွင့်ခြင်း: `features = ["json", "tls"]`။

## Client

`ClientBuilder::new(driver)` သည် driver တစ်ခုကို ဝင်ရိုးခံပြီး၊ build ပြီးနောက် cloneable `Client` ကို ရရှိသည်။ clone သည် reference count ကို တစ်ကြိမ်တည်း တိုးပြီး၊ handle အားလုံးသည် connection pool, parser နှင့် TLS configuration များကို share လုပ်သည်။

`Client<D, C = SystemClock>` နှင့် `ClientBuilder<D, C = SystemClock>` တို့၏ clock သည် generic parameter ဖြစ်ပြီး၊ အလိုအလျောက် system clock ကို အသုံးပြုသည်။

သုံးသော configuration များ:

- `with_timeout(Duration)`: request တစ်ခုလုံး၏ default timeout၊ `.timeout()` ကို request တစ်ခုချင်းစီအတွက် override လုပ်နိုင်သည်။
- `with_read_timeout(Duration)`：တစ်ကြိမ်ဖတ်ရှုမှု idle timeout၊ အလိုအလျောက် `None` ဖြစ်သည်။ TLS handshake၊ response header နှင့် response body chunk ဖတ်ရှုမှုများကို ဖုံးကွယ်နိုင်ပြီး၊ data ရရှိတိုင်း အလိုအလျောက် reset လုပ်သည်။ HTTP/2 silent dead link များကို အလိုအလျောက်ပိတ်၍ ဖယ်ရှားပေးသည်။ `.read_timeout()` ဖြင့် request တစ်ခုချင်းစီအတွက် ဖုံးကွယ်နိုင်သည်။
- `with_pool_cfg(PoolCfg)`: site တစ်ခုချင်းနှင့် global အတွက် idle connection အထက်တိုင်ပမာဏ, idle သက်တမ်း။
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` သို့မဟုတ် `H2PriorKnowledge`။
- `with_max_redirect(u32)`: default သည် 5 ဖြစ်ပြီး; 0 အဖြစ် set လျှင် redirect မ follow လုပ်သည်။
- `with_resolver(Resolver)`：အလိုအလျောက် DNS resolver ကို အစားထိုးသည် (အလိုအလျောက် `load_system_cfg` မှတစ်ဆင့် system DNS configuration ကို load လုပ်သည်)။
- `with_clock<C2: Clock + 'static>(Rc<C2>)`：idle timestamp အတွက် အသုံးပြုသည့် clock ကို အစားထိုးပြီး၊ builder ၏ clock parameter ကို `C2` အဖြစ် ပြောင်းလဲသည်။ စမ်းသပ်မှုတွင် mock driver ကို ထည့်သွင်းရန် သတ်မှတ်သည်။
- `with_tls_cfg(ClientConfig)`：caller က တည်ဆောက်ထားသော ပြည့်စုံသည့် rustls configuration ကို အသုံးပြုသည် (ပါဝင်သော root certificate များကို အစားထိုးသည်)။ တည်ဆောက်စဉ်တွင် `alpn_protocols` ကို ဆက်လက်ဖုံးကွယ်ပြီး traffic key extraction ကို enable လုပ်သည်။
- `with_root_cert(der)`：ပါဝင်သော Mozilla root certificate များ (`webpki-roots`) နှင့်အတူ DER trust anchor တစ်ခုကို ထပ်မံထည့်သွင်းသည်။

အလိုအလျောက် ပါဝင်သော Mozilla root certificate များ (`webpki-roots`) ကို enable လုပ်ထားသဖြင့် ယေဘုယျ HTTPS ဆိုက်များကို အပိုဆောင်း configuration မလိုဘဲ တိုက်ရိုက် request လုပ်နိုင်သည်။ self-signed သို့မဟုတ် private CA လိုအပ်ပါက `.with_root_cert(der)` ဖြင့် trust anchor ထပ်မံထည့်သွင်းနိုင်သကဲ့သို့ `.with_tls_cfg(cfg)` ဖြင့် configuration ကို လုံးဝကိုယ်ပိုင်သတ်မှတ်နိုင်သည်။

```rust
// ပါဝင်သော root certificate များကို တိုက်ရိုက်အသုံးပြု၍ public HTTPS ကို access လုပ်သည်။ private CA အတွက် .with_root_cert(der) ဖြင့် trust anchor ထပ်မံထည့်သွင်းနိုင်သည်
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

`Client` တွင် `get`၊ `post`၊ `put`၊ `delete`၊ `head`၊ `patch`၊ `options` နှင့် `request(method, url)` တို့ ပါဝင်သည်။ `RequestBuilder<'a, D, C>` ၏ method များသည် chainable ဖြစ်ပြီး၊ URL နှင့် field များတွင် `Cow` ဖြင့် caller ၏ input ကို borrow လုပ်သည်။

- `header(name, value)`：field တစ်ခုကို ထပ်မံထည့်သွင်းသည်။ နာမည်ကို အလိုအလျောက် lowercase အဖြစ် ပြောင်းလဲသည်။ နာမည်နှင့် value တို့ကို `&str` ဖြင့် borrow လုပ်နိုင်ပြီး၊ field ၈ ခုအတွင်းဆိုလျှင် inline အဖြစ် သိမ်းဆည်းထားသည်။
- `body_buf(impl IoBuf)`: visible prefix ကို memory body အဖြစ် copy လုပ်သည်။
- `body_local(LocalBuf)`: memory body ကို တိုက်ရိုက် hand over လုပ်ပြီး၊ copy မလုပ်တော့ပါ။
- `body_file(file, offset, len)`: file range ကို request body အဖြစ် သုံးသည်။
- `timeout(Duration)`: request အသက်တမ်းကို override လုပ်သည်။
- `read_timeout(Duration)`：ယခု request ၏ read idle timeout ကို ဖုံးကွယ်သည်။
- `json_body(&T)`: JSON body အဖြစ် serialize လုပ်ပြီး content type ကို set လုပ်သည်။
- `send()`: default pipeline ဖြင့် ပြန်ပို့သည်။
- `send_with(mid)`: `Client::execute` အပြင် ထပ်တစ်လွှာ middleware ပြန်ထည့်သည်။
- `into_request()`: URL ကို သာမက parse လုပ်၍ `Request` ကို ပြန်အပ်သည်၊ custom service composition အတွက် လွယ်ကူစေသည်။

`Response` သည် မျက်နှာဖော်သည်:

- `status()`：`StatusCode` ဖြစ်ပြီး၊ `as_u16()` နှင့် `reason()` ကို ဖတ်နိုင်သည်။ `is_success()` / `is_bodyless()` ဖြင့် category ကို ဆုံးဖြတ်နိုင်သည်။
- `header(name)`: name အရ field ပထမတစ်ခုကို ရှာဖွေသည်၊ case-insensitive ဖြစ်သည်။
- `header_li()`：field အားလုံးကို wire order အတိုင်း traverse လုပ်သည့် zero-allocation iterator ကို ပြန်ပေးသည်။
- `chunk_managed()`: `LocalBuf` chunk နောက်တစ်ခုကို ပြန်အပ်သည်၊ ပြီးဆုံးလျှင် `None` ပြန်အပ်သည်။
- `into_buf()`：ကျန်ရှိသော response body ကို `LocalBuf` တစ်ခုအတွင်း စုစည်းသည်။ အလိုအလျောက် client response တွင် response body တစ်ခုလုံး ပါဝင်နေသဖြင့် ၎င်း၏ `into_buf()` သည် `Result` ဖြင့် ဖုံးကွယ်မထားဘဲ buffer ကို sync ပြန်ပေးသည်။
- `json::<T>()`: ကျန်ရစ်သော response body ကို JSON အဖြစ် decode လုပ်သည်။
- `read_timeout()` / `set_read_timeout(Option<Duration>)`：နောက်ပိုင်း response body ဖတ်ရှုမှုများ၏ idle timeout ကို ဖတ်ရှုခြင်း သို့မဟုတ် dynamic အဖြစ် ပြောင်းလဲခြင်း။

request body၊ method နှင့် status code တို့၏ type များမှာ `Body`၊ `Method`၊ `StatusCode` နှင့် `HeaderPair` တို့ဖြစ်သည်။ `Method` နှင့် `StatusCode` တို့သည် `hio_http_base::vocab` မှ ရရှိပြီး server နှင့် တစ်ခုတည်းသော set ကို မျှဝေသည်။ custom method များကို `custom_method(name)` ဖြင့် RFC 9110 ၏ token syntax အတိုင်း validate လုပ်ပြီး၊ method variant နှင့် original token ကို ပြန်ပေးသည်။ builder ၏ `method(name)` က method ကို တိုက်ရိုက်အစားထိုးသည်။

## Middleware

Middleware သည် `AsyncFn` ပေါ်တွင် အခြေခံသည်: service သည် `AsyncFn(Request) -> Result<Response>` မည်သည့်အရာမဆို ဖြစ်ပြီး၊ middleware သည် `AsyncFn(Request, Next<&S>) -> Result<Response>` ဖြစ်သည်။ `pipe` သည် နှစ်ခုကို compose လုပ်ပြီး၊ `Middleware` သည် compose ဖြစ်ခြင်းကို ထပ်လောင်း wrap လုပ်သည်၊ chain အတွင်း dynamic dispatch မရှိပါ။

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Configuration သိမ်းစောင့်ရမည့် middleware များသည် `Mid` ဖြင့် implement လုပ်သည်: ၎င်း၏ `run` method သည် internal service ကို generic parameter အဖြစ် ထည့်သွင်းသဖြင့်၊ auxiliary function များသည် concrete service type ကို naming မလိုတော့ဘဲ၊ တစ်လျှောက် monomorphized ဖြစ်နေသည်။

- `retry_mid(RetryCfg)`：idempotent method များကိုသာ retry လုပ်သည်။ အလိုအလျောက် နှစ်ကြိမ် retry လုပ်သည်။ `RetryCfg` တွင် `with_max_retry`၊ `with_delay` နှင့် `with_backoff` တို့ ပါဝင်သည်။ အတွင်းပိုင်း determination များက `UnexpectedEof`၊ connection reset၊ broken pipe နှင့် timeout တို့ကို ဖုံးကွယ်သည်။ response body ကို replay မလုပ်နိုင်သော request များ (ဖွင့်ထားသော file ကဲ့သို့) ကို retry မလုပ်ပါ။
- `timeout_mid(Duration)`: attempt တစ်ကြိမ်၏ timeout၊ timeout ဖြစ်လျှင် `ReqError::Timeout` ကို ပြန်အပ်သည်။
- `header_mid(name, value)`: field ထိုမျှမရှိလျှင် ထည့်သွင်းသည်။
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` ကို ထည့်သွင်းသည်။

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` သည် raw `AsyncFn` middleware ကို ချိတ်ဆက်ပြီး၊ `Middleware::with_mid` သည် `Mid` constructor ကို ချိတ်ဆက်သည်၊ နှစ်ခုလုံးကို chain ပုံစံဖြင့် compose လုပ်နိုင်သည်။

## thread-local အလိုအလျောက် ချိတ်ဆက်ကောင်တာ

`install_default_client(client)` သည် concrete client တစ်ခုကို current thread တွင် install လုပ်ပြီး၊ `clear_default_client()` ဖြင့် clear လုပ်သည်။ ထို့နောက် free function များကို တိုက်ရိုက် call လုပ်နိုင်ပြီး၊ client ကို explicitly မပိုင်ဆိုင်စရာမလိုပါ:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

free function များတွင် `get`၊ `post`၊ `put`၊ `delete`၊ `head`၊ `patch`၊ `options` နှင့် `request(method, url)` တို့ ပါဝင်ပြီး၊ `DefaultRequestBuilder` ကို ပြန်ပေးသည်။ send လုပ်ပြီးနောက် `DefaultResponse` ကို ရရှိသည်။ default slot ကို `thread_local! { LazyCell<RefCell<Option<...>>> }` ဖြင့် သိမ်းဆည်းထားပြီး၊ အသုံးမပြုသေးလျှင် allocation မလုပ်ပါ။

Convenience path ဤသည် concrete driver type ကို erase လုပ်ရသဖြင့်၊ call တစ်ကြိမ်တိုင်း local future တစ်ခုကို box လုပ်သည်; type-annotated `Client` နှင့် middleware pipeline တစ်ခုလုံးသည် zero-boxing ဖြစ်နေသည်။ Client မ install ခဲ့လျှင် send သည် `ReqError::NoDefaultClient` ကို ပြန်အပ်သည်။

## Connection reuse နှင့် protocol negotiation

HTTP/1.1 connection များကို site အလိုက် `ConnPool` အတွင်း ထည့်သွင်းထားသည်။ response body ကို လုံးဝ drain ပြီးဖြစ်ပြီး `keep-alive` အသက်ရှိနေပါက lease ကို `mark_reusable` ဖြင့် pool သို့ ပြန်လည်ထည့်သွင်းသည်။ request header တွင် `Connection: close` ပါဝင်ပါက response က persistent connection ဟု ကြေညာထားသော်လည်း pool သို့ ပြန်မထည့်ဘဲ အစောပိုင်းတွင် discard လုပ်သည်။ protocol error သို့မဟုတ် timeout ဖြစ်သော connection များကို တိုက်ရိုက်ပိတ်သည်။ executor ပေါ်ရှိ 1 Hz recycle hook က expired idle connection များကို သန့်စင်ပေးသည်။ `Client::idle_conn_cnt()`၊ `idle_site_cnt()` တို့ဖြင့် pool ၏ အခြေအနေကို လေ့လာနိုင်သည်။ `h2_conn_cnt`၊ `buf_live_block_cnt`၊ `buf_pool` နှင့် `driver` တို့သည် ကျန် observation entry များဖြစ်သည်။

HTTP/2 ချိတ်ဆက်မှုများကို ဆိုက်အလိုက် ကိုယ်တစ်ခုစီ၏ မက်ပ်တွင် သိမ်းဆည်းထားပြီး ချိတ်ဆက်မှုတစ်ခုတည်းပေါ်ရှိ တောင်းဆိုမှုများစွာသည် ကိုယ်စီ `H2Stream` ကို ပိုင်ဆိုင်ထားသည်။ ချိတ်ဆက်မှုတွင် `GOAWAY` ရရှိခြင်း၊ ပို့ဆောင်မှုအောင်မြင်မှုမရှိခြင်း သို့မဟုတ် ပိတ်ခြင်းတို့ဖြစ်ပေါ်ပြီးနောက် နောက်တစ်ကြိမ် ရှာဖွေသည့်အခါ ယင်းကို ဖယ်ရှားကာ လိုအပ်သလို အသစ်တည်ဆောက်မည်။ မက်ပ်တွင် ဆိုက်အရေအတွက် အမြင့်ဆုံးကန့်သတ်ချက်ရှိပြီး ယင်းကို ကျော်လွန်ပါက အသုံးမပြုနိုင်သော ချိတ်ဆက်မှုများကို အရင်ဖယ်ရှားမည်။ တစ်ပြိုင်နက်စီးဆင်းမှုအရေအတွက်ကို RFC 9113 §5.1.2 အရ စာရင်းသွင်းထားသော စီးဆင်းမှုများအရ တွက်ချက်သည်။ ဒေသတွင်းမှ `END_STREAM` ပို့ပြီးသား စီးဆင်းမှုများသည် half-closed အဖြစ် ဆက်လက်ရှိနေပြီး တုံ့ပြန်ချက်ဘက်မှလည်း ပြီးဆုံးသည်အထိ တစ်ဖက်ချိတ်ဆက်မှု၏ နေရာယူမှုကို ဆက်လက်ထားရှိသည်။ `1xx` အလယ်အလတ်တုံ့ပြန်ချက်များကို ဖယ်ရှားထားပြီး တစ်ပြိုင်နက်ကန့်သတ်ချက်ထဲသို့ မရေတွက်ပေ။ `END_STREAM` ပါရှိသော `1xx` များနှင့် `1xx` ၈ ခုထက်ပိုသော များကို စီးဆင်းမှုအမှားအဖြစ် သတ်မှတ်ကာ ပြန်လည်စတင်မည်။ `te` ကိုတော့ တန်ဖိုးက `trailers` ဖြစ်သည့်အခါသာ ရွှေ့ပြောင်းပေးပြီး ချိတ်ဆက်မှုနှင့်သက်ဆိုင်သော အခြားဖီးလ်များကို အွန်လိုင်းမတင်ပေ။ ပိတ်ပြီးသား စီးဆင်းမှုပေါ်သို့ နောက်ကျစွာရောက်လာသော `DATA` များသည်လည်း ချိတ်ဆက်မှုဝင်ဘောင်ထဲသို့ ရေတွက်ခံရပြီး ၎င်းတို့၏ အကန့်အသတ်ကို ပုံမှန်လက်ခံမှုလမ်းကြောင်းအတိုင်း ဝင်ဘောင်တစ်ဝက်အလိုက် အစုလိုက်ပြန်လည်ပေးအပ်သဖြင့် `WINDOW_UPDATE` ကို ဖရိမ်တစ်ခုချင်းစီဖြင့် မမြှင့်တင်ပေ။

Protocol ရွေးချယ်သည့်အခါ:

- Plaintext နှင့် `H2PriorKnowledge`: `TcpStream` ကို တိုက်ရိုက် split လုပ်ပြီး HTTP/2 prior knowledge ကို ပြန်ပို့သည်။
- Plaintext နှင့် policy အခြားများ: HTTP/1.1 ကို သုံးသည်။
- TLS: လက်တွဲချုပ်ဆိုပြီးနောက် ALPN ကို ဖတ်ရှုသည်။ `h2` ကို သဘောတူညီရရှိပါက TLS စီးဆင်းမှုကို ခွဲခြား၍ HTTP/2 သို့ ဝင်ရောက်သည်။ `H2PriorKnowledge` မှ `h2` ကို သဘောတူညီရရှိမှုမရှိပါက ပရိုတိုကောအမှားကို တိုက်ရိုက်ပြန်ပေးပြီး အခြားမူဝါဒများမှာ HTTP/1.1 သို့ ပြန်လည်ဆုတ်ယူသည်။

URL ၏ host သည် IPv4 သို့မဟုတ် IPv6 literal ဖြစ်လျှင် တိုက်ရိုက် connect လုပ်ပြီး DNS query မလုပ်ပါ; အခြား host များကို RFC 8305 ၏ Happy Eyeballs v2 အရ process လုပ်သည်: AAAA နှင့် A ကို parallel ဖြင့် query လုပ်ပြီး၊ family အလိုက် interleave sort လုပ်ကာ၊ 250 ms တိုင်း connection နောက်တစ်ခုကို စတင်သည်၊ ပထမအောင်မြင်သူ အနိုင်ရပြီး ကျန်လုပ်ဆောင်မှုများကို cancel လုပ်သည်။ Family တစ်ခု၏ query မအောင်မြင်သို့မဟုတ် လွတ်လပ်လျှင် family အခြားကို မဆက်ဆွဲပါ။

Redirect default တွင် အများဆုံး 5 hops၊ 301, 302, 303, 307, 308 ကို support လုပ်သည်။ 303 နှင့် 301/302 ၏ non-idempotent request များကို `GET` သို့ ပြောင်းပြီး request body ကို ဖယ်ရှားသည်၊ ထို request body ကို ဖော်ပြသော field များကိုလည်း ဖျက်သည်; 307/308 သည် method နှင့် replayable request body ကို ထိန်းသိမ်းပြီး၊ replay မလုပ်နိုင်သည့်အခါ response ကို မပြောင်းလဲဘဲ ပြန်အပ်သည်။ Relative `Location` ကို RFC 3986 အရ merge လုပ်ပြီး၊ `#fragment` အသုံးအနှာပြင်သော fragment-only reference သည် current path နှင့် query string ကို ထိန်းသိမ်းသည်၊ cross-origin redirect တွင် `authorization`, `cookie`, `proxy-authorization` နှင့် ရှေး `host` field များကို ဖျက်သည်။ Hops ကုန်သွားလျှင် `ReqError::TooManyRedirect` ကို ပြန်အပ်သည်; `with_max_redirect` ကို 0 အဖြစ် set လျှင် follow မလုပ်ဘဲ `3xx` response ကို တိုက်ရိုက် ပြန်အပ်သည်။

## ဖိုင်ဖွဲ့စည်းပုံ

- `src/client/`：client၊ builder၊ request နှင့် response၊ default client နှင့် protocol dispatcher တို့ပါဝင်သည်။ တာဝန်အလိုက် `mod.rs`（client core နှင့် protocol dispatcher）、`builder.rs`（client policy နှင့် TLS configuration）、`h2_pool.rs`（multiplexed connection table နှင့် idle cleanup）、`request.rs`（request model နှင့် builder）、`response.rs`（response header နှင့် streaming response body）、`conn.rs`（transport နှင့် connection lease）、`redirect.rs`（redirect replay）、`default.rs`（thread-local default client）ဟု ခွဲထားသည်။
- `src/mid.rs`: `AsyncFn` middleware, `Next`, `pipe`, `Middleware` နှင့် retry, timeout, header injection။
- `src/auth.rs`: URL parsing နှင့် 24-byte inline authority။
- `src/pool/`：ဆိုက်အလိုက်နှင့်စုစုပေါင်းအရေအတွက်ဖြင့်ထိန်းချုပ်သော idle connection pool နှင့် reclaim hook များပါဝင်ပြီး `mod.rs`（policy）、`inner.rs`（site table နှင့် LRU heap）、`lease.rs`（pool handle နှင့် lease）、`reclaim.rs`（reclaim hook）ဟု ခွဲထားသည်။
- `src/h1/`：HTTP/1.1 header view、chunked reading နှင့် request encoding တို့ပါဝင်ပြီး `scan.rs`、`head.rs`、`conn.rs`、`encode.rs` ဟု ခွဲထားသည်။ ယေဘုယျ grammar နှင့် read window ကို `hio_http1` မှရရှိပြီး `scan.rs` တွင် HTTP/1.1 အတွက်သီးသန့် thin wrapper ကိုသာထိန်းသိမ်းထားသည်။
- `src/h2/`：HTTP/2 client multiplexing、bidirectional flow control、stream state machine နှင့် connection entry တို့ပါဝင်ပြီး `head.rs`、`state.rs`、`proto.rs`、`pump.rs`、`conn.rs`、`stream.rs` ဟု ခွဲထားသည်။ frame encoding/decoding နှင့် constants များကို `hio_h2::frame` မှရရှိသည်။
- `src/error.rs`: Unified `ReqError`၊ dependency error များကို transparent forwarding လုပ်သည်။
- `tests/client.rs`: HTTP/1.1, HTTP/2, file upload, redirect, JSON, middleware, default client နှင့် TLS end-to-end test cases။
- `tests/read_timeout.rs`：read idle timeout、slow stream reset、large body truncation、redirect inheritance နှင့် HTTP/2 multiplexing zombie connection eviction test cases။
- `tests/h1.rs`：HTTP/1.1 message scanning နှင့် header parsing test cases။
- `tests/h2.rs`: HPACK encoding/decoding, frame state machine, flow control, cancellation နှင့် wakeup regression cases။
- `tests/pool.rs`：connection pool lease、site limit နှင့် reclaim test cases။
- `tests/miri_mem.rs`: Cancellation, half-packet retry, 100-stream cancellation, recycle-to-zero နှင့် 1000-connection density audit။

## Tests

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` ၏ simulation portion သည် Miri ၏ Tree Borrows နှင့် strict provenance check အောက်တွင် run လုပ်သည်; real loopback portion သည် Linux နှင့် macOS ပေါ်တွင် keepalive connection 1000 ခုကို build လုပ်ပြီး `ktls_cnt`, `user_tls_size`, `rss_delta_kb` နှင့် `kb_per_conn` တို့ကို print လုပ်ကာ，descriptor ပမာဏ မူလသို့ ပြန်သွားကြောင်း verify လုပ်သည်။ Linux တွင် `ktls` ကို ဖွင့်ထားပြီး kernel တွင် `tls` module ကို load ခဲ့လျှင် `ktls_cnt` သည် 1000 ဖြစ်သင့်ပြီး `user_tls_size` သည် 0 ဖြစ်သင့်သည်; အခြား user-space TLS သို့ ပြန်သွားပြီး connection တစ်ခုအတွက် 2 KB ထက် နည်းသင့်သည်။

## စွမ်းဆောင်ရည်အကဲဖြတ်မှုအသေးစိတ်

${ ./bench/detail.md }
