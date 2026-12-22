# hio_req

hio හි ඊතරු-තාත්වික HTTP ක්ලයන්ටය.

එය URL සහ සම්බන්ධතා පූල්, HTTP/1.1 වාර්තා, HTTP/2 බහු-පරිහරණය, HPACK, DNS, TLS සහ JSON එකම ස්ථරයේ තබයි, නමුත් එකක් එකක් එකිනෙකින් ස්වායත්තයි: සෑම සම්බන්ධතාවක්ම එකම core එකකට ආදායික, state `Rc`, `RefCell`, `Cell` මගින් පරිපාලනය වෙනවා, hot path වල lock හෝ atomic ආයතන් නෑ.

ඉහළ ස්ථරය පොදු client එකක් වගේ `get`, `post` සහ `.await` ලියන්න පුළුවන්, පහළ ස්ථරය තවම single-core සම්බන්ධතා පූල් සහ multiplexed සම්බන්ධතා ප්‍රයෝජනට ගනවා; middleware Rust 2024 හි `AsyncFn` ඓක්‍යයෙන් භාවිතා කරනවා, සම්පූර්ණ දාමය compile-time වල monomorphized, `Box<dyn ...>` නොපානවා.

## කාර්යදර්ශන මිලිමන

${ ./bench.md }

## මූලික ලක්ෂණ

- Single-core, lock-free: සම්බන්ධතා පූල්, stream table, flow window වැනි ඒවා thread ownership අනුව මාද්‍රිකය, core අතර share වෙන නෑ.
- සම්බන්ධතා නැවත භාවිතය: HTTP/1.1 idle සම්බන්ධතා site අනුව ප්‍රතිමානය, `keep-alive` response drain වූ පසු ස්වයංක්‍රීයව පූලයට ආපසු; HTTP/2 සම්බන්ධතා site අනුව දිගටම පවතිනවා සහ නැවත භාවිතා කරනවා.
- protocol ස්වයංක්‍රීය සාම්ප්‍රාප්‍රාප්‍යය: TLS `AlpnPolicy` අනුව `h2` සහ `http/1.1` ලබා දෙනවා, handshake පසු `alpn_protocol` අනුව multiplexed හෝ message-based සම්බන්ධතාව තෝරනවා; plaintext විට HTTP/2 prior knowledge සෘජුව භාවිතා කරන්න පුළුවන්.
- zero-copy upload: `.body_file(file, offset, len)` plaintext හෝ kernel offload සම්බන්ධතාවල `send_file` වෙත යනවා; user-space TLS වල ස්වයංක්‍රීයව encrypted read/write වෙත ආපසු, record protection ඉවත් කරන්න හිටිය නෑ.
- zero-copy receive: HTTP/2 හි `chunk_managed` pooled frame chunk සෘජුව ආපසු; HTTP/1.1 සම්බන්ධතාවෙන් read window එකෙන් copy එකක් කර සැණසුමෙන්ම window ආපසු.
- monomorphized middleware: `AsyncFn`, `Next`, `pipe` සහ `Middleware` zero-boxing pipeline එකක් සාදනවා, retry, timeout සහ auth header සියල්ල compile-time inline.
- දැඩි message ආරක්ෂණය: conflicting `Content-Length`, `Transfer-Encoding` සහ `Content-Length` එකවර පවතින විට, obs-fold වැනි request smuggling අවදානම් සියල්ල ප්‍රතික්ෂේප වෙනවා.
- විකල්ප JSON: `json` feature enable වුණු විට පමණක් `sonic-rs` එකතු වෙනවා, default build වල JSON dependency නෑ.
- පෙරනිමි අන්තර්ගත සාකච්ඡාව සහ ප්‍රවාහාත්මක සම්පීඩන විවෘත කිරීම: කැඳවුම්කරු `accept-encoding` පැහැදිලිව දැක්වී නොමැති අතර `Range`/`HEAD` භාවිතා නොකරන විට `zstd, br, gzip` ස්වයංක්‍රීයව යවයි; ප්‍රතිචාර ශරීරය `chunk_managed`, `into_buf` සහ `json` තුළ ක්‍රමානුකූලව විකේතනය කෙරේ; `auto_decompress(false)` මුල් සම්පීඩිත බයිට් රඳවා ගනී, සම්පීඩන විවෘත කිරීම අසාර්ථක වුවහොත් සම්බන්ධතාව දූෂණය කර සම්බන්ධතා පුළටට නොප්‍රේරණය කරයි. `compress` විශේෂතාවය පෙරනිමියෙන් සක්‍රීයයි.

## භාවිතය සහ අතුරුමුහුණත

පහත උදාහරණය `examples/req_basic.rs` අනුවයි, deterministic simulation backend එකක keepalive server ආරම්භ කර, retry middleware, auth header middleware, thread-local `get`/`post` සහ `into_buf` අනුපිළිවෙලෙන් ප්‍රදර්ශනය කරනවා.

```rust
//! deterministic simulation backend එකක run වෙන HTTP/1.1 demo එකක්.
//!
//! වැඩසිසිම පළමුව in-process keepalive server ආරම්භ කර, පළමු response එක අරමුණුවෙන් truncate කර retry middleware එකට වැඩ තබා දෙයි,
//! ඉන්පසු typed client සහ thread-local convenience functions වලින් වෙන වෙනම request යවයි.
//! සම්පූර්ණ කාලයේම real socket වලට හිටා නෑ, එබැවින් ඕනෑම platform එකක දුන්නකින්ම run වෙනවා.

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

/// demo server එකේ single read එකේ max byte සංඛ්‍යාව.
const READ_CHUNK: usize = 4096;

/// සම්බන්ධතාව normal වුණු පසු server එකෙන් ලැබෙන response body.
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

    // පළමු request truncated response එකකට හමු වෙනවා, retry middleware නව සම්බන්ධතාවක් විවෘත කර ඉමටිකම් කරනවා.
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

    // header middleware සාමාන්‍ය request එකකට field එකක් inject කරනවා.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // convenience path thread-local default client භාවිතා කරනවා.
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

    // middleware constructor සාමාන්‍ය value එකක්; මෙම line client එකක් hold කරන නොම header auxiliary value එකක් construct කරන්න පුළුවන් බව ප්‍රදර්ශනය කරනවා.
    let _mid = header_mid("x-example", "value");
  });
}

/// extra byte වැඩිපුර read කර `buf` වලට ලියයි, input ඉවර වූ විට `false` ආපසු.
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

/// request header එකක් read කර එයේ දිග ආපසු.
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

/// keepalive request handle කරනවා; පළමු response අරමුණුවෙන් truncate වෙනවා.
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

## විශේෂත්ව පාලනය

default විට optional dependency කිසිවක් enable වුණේ නෑ.

- `json`: `sonic-rs` encode/decode enable කරනවා, `.json_body()`, `Response::json()` සහ `DefaultResponse::json()` එකතු වෙනවා.
- `tls`: `hio_tls`, `rustls` සහ `webpki-roots` සක්‍රීය කරයි; HTTPS, ඒ-මතු Mozilla මුල් සහතික, ALPN සමවෘතාගමනය, `ClientBuilder::with_tls_cfg` සහ `with_root_cert` එකතු කරයි.

kTLS ට ස්වාධීන `hio_req` විශේෂත්වයක් නොමැත: එය පරිහරස් ප්‍රස්තාරයේ `hio_tls/ktls` මගින් තීරණය වේ. `Client::ktls_conn_cnt()` සහ `user_tls_size()` නිදි සම්බන්ධිත offload තත්ත්වය වාර්තා කරයි.

`Cargo.toml` වල dependencies වල ප්‍රමාණය අනුව open කරන්න, උදා. JSON සහ TLS එකවර enable කරන්න: `features = ["json", "tls"]`.

## client

`ClientBuilder::new(driver)` driver එකක් ලබා ගනී, build වූ පසු clone-able `Client` ලැබෙනවා. clone එක reference count එකක් වැඩි කරනවා, සියලු handles සම්බන්ධතා පූල්, resolver සහ TLS config share කරනවා.

`Client<D, C = SystemClock>` සහ `ClientBuilder<D, C = SystemClock>` හි වේලාව ජානික පරාමිතියකි; මූලිකව පද්ධති වේලාව භාවිතා කරයි.

බහුලව භාවිතා වෙන config:

- `with_timeout(Duration)`: සම්පූර්ණ request එකකට default deadline, `.timeout()` request එකක් අනුව override කරන්න පුළුවන්.
- `with_read_timeout(Duration)`: තනි අපෑරුම ඉඩවේලා නිරීක්ෂණය, මූලිකය `None`; TLS අත් අඹර්ණය, ප්‍රතිචාර මුහුණු සහ ප්‍රතිචාර ශරීර ඛණ්ඩ ලබාගැනීම ආවරණය කරයි; දත්ත ලැබෙන සෑම විට ස්වයංක්‍රීයව නැවත සකසයි; HTTP/2 නිශ්ශබ්ද මරණ සම්බන්ධිත ස්වයංක්‍රීයව වසා ඉවත් කරයි; `.read_timeout()` මගින් ඉල්ලීමෙන් ආවරණය කළ හැක.
- `with_pool_cfg(PoolCfg)`: site එකක සහ global idle connection ceiling, idle TTL.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` හෝ `H2PriorKnowledge`.
- `with_max_redirect(u32)`: default 5; 0 ලෙස set කළ විට redirect follow කරන්න නෑ.
- `with_resolver(Resolver)`: මූලික DNS විසඳුම්කරු මාරු කරයි (මූලිකව `load_system_cfg` මගින් පද්ධති DNS වින්‍යාසය අරඹාගනී).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: නිදි මුහුණු මොහුම් භාවිතා වන වේලාව මාරු කර නිර්මාපකයේ වේලා පරාමිතිය `C2` ලෙස වෙනස් කරයි; නිර්ණය කිරීමේ පරීක්ෂා සඳහා mock driver එකක් සපයයි.
- `with_tls_cfg(ClientConfig)`: කෝලාකාරකයෙහි ඉදිරිපත් කළ සම්පූර්ණ rustls වින්‍යාසය භාවිතා කරයි (ඒ-මතු මුල් සහතික මාරු කරයි); නිර්මාණයේදී තවදුරටත් `alpn_protocols` ආවරණය කර ද්‍රව්‍යත්ව යතුරු ඉවත් කිරීම සක්‍රීය කරයි.
- `with_root_cert(der)`: ඒ-මතු Mozilla මුල් සහතික (`webpki-roots`) මත DER විශ්වාස අඩවියක් එකතු කරයි.

මූලිකව ඒ-මතු Mozilla මුල් සහතික (`webpki-roots`) සක්‍රීය වේ; සාමාන්‍ය HTTPS ඉතීන්ට සෘජුවම ඉල්ලීම් කිරීමට අතිරේක වින්‍යාසයක් අවශ්‍ය නොවේ. self-signed හෝ පෞද්ගලික CA අවශ්‍ය නම් `.with_root_cert(der)` මගින් විශ්වාස අඩවියක් එකතු කළ හැක, හෝ `.with_tls_cfg(cfg)` මගින් සම්පූර්ණයෙන්ම වින්‍යාසය සකසා ගත හැක.

```rust
// ඒ-මතු මුල් සහතික භාවිතා කර පුබ්ලික් HTTPS ඉතීන්ට සෘජුවම ප්‍රවේශ වේ; පෞද්ගලික CA සඳහා නැවත .with_root_cert(der) භාවිතා කර විශ්වාස අඩවියක් එකතු කළ හැක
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

`Client` එක `get`, `post`, `put`, `delete`, `head`, `patch`, `options` සහ `request(method, url)` සපයයි. `RequestBuilder<'a, D, C>` හි ක්‍රියා සියල්ල ශාඛාකාර (chained) වේ; URL සහ ක්ෂේත්‍ර `Cow` භාවිතයෙන් කෝලාකාරකයාගේ ඉදිරිපත් කළ දත්ත ගෙයාගනී:

- `header(name, value)`: ක්ෂේත්‍රයක් එකතු කරයි; නාමය සියලුම පහත් අකුරු ලෙස පරිවර්තනය කරයි. නාමය සහ අගය `&str` ගෙයාගත හැක; ක්ෂේත්‍ර 8 ට අඩු වන විට inline අඩංගු කරයි.
- `body_buf(impl IoBuf)`: visible prefix එක memory body ලෙස copy කරනවා.
- `body_local(LocalBuf)`: memory body සෘජුව handoff කරයි, නැවත copy කරන්න නෑ.
- `body_file(file, offset, len)`: file range එක request body ලෙස.
- `timeout(Duration)`: මෙම request deadline override කරනවා.
- `read_timeout(Duration)`: මෙම ඉල්ලීමේ අපෑරුම ඉඩවේලා නිරීක්ෂණය ආවරණය කරයි.
- `json_body(&T)`: JSON body ලෙස serialize කර content type set කරනවා.
- `send()`: default pipeline වෙත send කරනවා.
- `send_with(mid)`: `Client::execute` ඉරිතුවට middleware layer එකක් වැඩි කරනවා.
- `into_request()`: URL parse කර `Request` ආපසු, custom service composition සඳහා පහසුවක්.

`Response` expose කරනවා:

- `status()`: `StatusCode`; `as_u16()` සහ `reason()` කියවිය හැක, `is_success()` / `is_bodyless()` මගින් ප්‍රභේදය නිර්ණය කරයි.
- `header(name)`: name අනුව පළමු field එක සොයායි, case-insensitive.
- `header_li()`: රේඛා අනුපාතයෙන් සියලුම ක්ෂේත්‍ර පරීක්ෂා කරන zero-allocation ඉතරයකි.
- `chunk_managed()`: ඊළඟ `LocalBuf` chunk ආපසු, ඉවර වූ විට `None`.
- `into_buf()`: ඉතිරි ප්‍රතිචාර ශරීරයක් `LocalBuf` එකකට එකතු කරයි. මූලික ක්ලයන්ටයේ ප්‍රතිචාරය සම්පූර්ණ ප්‍රතිචාර ශරීරය පවතින බැවින්, එහි `into_buf()` සමකාලීනව buffer එක ප්‍රතිලාභයි; තවදුරටත් `Result` වෙතින් මුදල නොමැත.
- `json::<T>()`: ඉතිරි response body decode කර JSON වලට.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: පසුව ප්‍රතිචාර ශරීර ලබාගැනීමේ ඉඩවේලා නිරීක්ෂණය කියවීම හෝ ගතිකව සකසා ගැනීම.

ඉල්ලීම ශරීරය, ක්‍රියාවලිය සහ තත්ත්ව කෝඩ් ප්‍රභේදයලා වෙනිම `Body`, `Method`, `StatusCode` සහ `HeaderPair` ය; `Method` සහ `StatusCode` `hio_http_base::vocab` වලින්, පරිත්‍යාප්තකරුවා සමඟ එකම පිටපතක් බෙදා ගනී. ප්‍රසාරණ ක්‍රියාවලි `custom_method(name)` මගින් RFC 9110 token ව්‍යාකරණයෙන් පරීක්ෂා කර, ක්‍රියාවලි විචල්‍යය සහ මුල් token ප්‍රතිලාභයි; නිර්මාපකයේ `method(name)` සෘජුවම ක්‍රියාවලිය මාරු කරයි.

## middleware

middleware `AsyncFn` මත: service එක ඕනෑම `AsyncFn(Request) -> Result<Response>` එකක්, middleware එක `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` ඉන් දෙක සංයෝජනය කරනවා, `Middleware` එකතු වූ ප්‍රතිඵලය වැඩිදුර wrap කරනවා, සම්පූර්ණ දාම dynamic dispatch නෑ.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

config store කරන්න අවශ්‍ය middleware `Mid` වලින්: එයේ `run` method internal service එක generic parameter ලෙස ගනී, එබැවින් auxiliary function specific service type නම් කරන්න අවශ්‍ය නෑ, තවමත් සම්පූර්ණ monomorphized.

- `retry_mid(RetryCfg)`: අඛන්ඩ (idempotent) ක්‍රියාවලිලට පමණක් නැවත උත්සාහ කරයි; මූලිකව දෙවරක් නැවත උත්සාහ කරයි. `RetryCfg` `with_max_retry`, `with_delay` සහ `with_backoff` සඟරා කරයි; ඒ-මතු නිර්ණය `UnexpectedEof`, සම්බන්ධිත reset, broken pipe සහ ඉඩවේලා ඉකුත් වීම ආවරණය කරයි. ප්‍රතිචාර ශරීරය නැවත තබා නොහැකි ඉල්ලීම් (කෑවූ ගොනු වැනි) නැවත උත්සාහ නොකරයි.
- `timeout_mid(Duration)`: single attempt deadline, timeout වූ විට `ReqError::Timeout` ආපසු.
- `header_mid(name, value)`: field එක නෑ නම් inject කරනවා.
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` inject කරනවා.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` raw `AsyncFn` middleware connect කරනවා, `Middleware::with_mid` `Mid` constructor connect කරනවා, දෙකම chain විදිහට alternate combine කරන්න පුළුවන්.

## ඊතරු-තාත්වික මූලික ක්ලයන්ටය

`install_default_client(client)` specific client එකක් current thread එකට install කරනවා, `clear_default_client()` clear කරනවා. ඉන්පසු free function සෘජුව call කරන්න පුළුවන්, client එකක් explicit hold කරන්න අවශ්‍ය නෑ:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

ස්වාධීන ක්‍රියා සලලුලට `get`, `post`, `put`, `delete`, `head`, `patch`, `options` සහ `request(method, url)` ඇතුළත් වන අතර, `DefaultRequestBuilder` ප්‍රතිලාභයි; යවපු පසු `DefaultResponse` ලැබේ. මූලික තැන් `thread_local! { LazyCell<RefCell<Option<...>>> }` මගින් සුරකින අතර, භාවිතා නොකරන විට භාරගැනීමක් සිදු නොවේ.

මෙම convenience path specific driver type erase කරන්න අවශ්‍ය, එබැවින් call එකට local future එකක් box වෙනවා; typed `Client` සහ සම්පූර්ණ middleware pipeline zero-boxing තබා ගනී. client install වුණේ නෑ නම් send `ReqError::NoDefaultClient` ආපසු.

## සම්බන්ධතා නැවත භාවිතය සහ protocol negotiation

HTTP/1.1 සම්බන්ධිත ඉතිය මත `ConnPool` එකට තබයි. ප්‍රතිචාර ශරීරය සම්පූර්ණයෙන්ම හෙමන වූ විට සහ `keep-alive` වලංගු විට, පුටුකය `mark_reusable` මගින් පුළුවන් වෙයි; ඉල්ලීම මුහුණුවල `Connection: close` ඇති විට ප්‍රතිචාරය දිර්ඝෝෂණ පවතිත සම්බන්ධිතක හැකි නමුත් පුළුවන් වෙයි; ඉඟි වැඩි කළ දැඩි, ප්‍රතිපත්ති දෝෂ හෝ ඉඩවේලා ඉකුත් වීම් සම්බන්ධිත සෘජුවම වසයි. ද්‍රව්‍යකරුවා මත 1 Hz පුරෝකථන hook එක ඔවුන් නිදි සම්බන්ධිත ඔවුන් පිරවයි; `Client::idle_conn_cnt()`, `idle_site_cnt()` මගින් පුළුවන් තත්ත්වය නිරීක්ෂණය කළ හැක; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` සහ `driver` ඉතිරි නිරීක්ෂණ ඇතුල්පතලා ය.

HTTP/2 සම්බන්ධතා ස්ථානය අනුව ඒක-කෝර් මැපින් තුළ සුරැකේ; එකම සම්බන්ධතාවයක ඇති බොහෝ ඉල්ලීම් තම තමාගේ ස්වාධීන `H2Stream` රඳවා ගනී. සම්බන්ධතාවයට `GOAWAY` ලැබීම, සම්ප්‍රේෂණ දෝෂයක් හෝ වසා දැමීමෙන් පසු, ඊළඟ සොයුම එය ඉවත් කර අවශ්‍ය පරිදි නවයක් සෑදේ; මැපින්ට ස්ථානයකට ඉහළ සීමාවක් ඇති අතර, එය ඉක්මවූ විට අහැකි සම්බන්ධතා පළමුව ඉවත් කෙරේ. සමකාලීන ප්‍රවාහ සංඛ්‍යාව RFC 9113 §5.1.2 අනුව ලියවියිලිගත ප්‍රවාහ සඳහා සංඥානය කෙරේ: දේශීය පාර්ශ්වය `END_STREAM` යවා ඇති ප්‍රවාහය තවදුරටත් half-closed ලෙස සැලකෙන අතර, ප්‍රතිචාර දිශාව ද අවසන් වන තුරු පුරා ව්‍යාපාරී ස්ථානය ගනී. `1xx` මධ්‍යවර්තී ප්‍රතිචාර ප්‍රතික්ෂේපණය කර සමකාලීන ඉහළ සීමාවට නොගනී; `END_STREAM` සහිත `1xx` සහ 8 ඉක්මවූ `1xx` දෙකම ප්‍රවාහ දෝෂයක් ලෙස ප්‍රතිසංස්කරණය කෙරේ; `te` අගය `trailers` වන විට පමණක් ප්‍රවර්ධනය කෙරෙන අතර, අනෙකුත් සම්බන්ධතා-අදාළ ශීර්ෂක කැඳුම මත නොයවයි. වසා දැමුණු ප්‍රවාහයක ප්‍රමාදව ලැබෙන `DATA` තවමත් සම්බන්ධතා කවුළුවට ගණනය කෙරේ; එහි ස්කන්ධය සාමාන්‍ය පිළිගැනීමේ මාර්ගය මෙන් අර්ධ-කවුළු කාණ්ඩ ආකාරයෙන් ආපසු ලැබෙන අතර, රාමුවෙන් රාමුවට `WINDOW_UPDATE` වඩා හැර නොකෙරේ.

protocol තෝරන විට:

- plaintext + `H2PriorKnowledge`: `TcpStream` සෘජුව split කර HTTP/2 prior knowledge යවයි.
- plaintext + අනෙක් policy: HTTP/1.1 භාවිතා කරනවා.
- TLS: හැන්ඩ්ෂේක් අවසන් වූ පසු ALPN කියවයි; `h2` සම්මත වියහොත් TLS ප්‍රවාහය බෙදා HTTP/2 වෙත ඇතුළු වේ; `H2PriorKnowledge` මඟින් `h2` සම්මත නොවුණොත් කෙළින්ම ප්‍රොටෝකෝල දෝෂයක් ආපසු ලබා දෙන අතර, අනෙකුත් උපායමාර්ග HTTP/1.1 වෙත පසුබසියි.

URL host IPv4 හෝ IPv6 literal නම් සෘජුව connect කරයි, DNS query නොලැබෙනවා; අනෙක් host RFC 8305 Happy Eyeballs v2 අනුව process කරනවා: AAAA සහ A parallel query, family අනුව interleave, 250ms අතරින් ඊළඟ connect, පළමු successful එක win කර අනෙක් attempts cancel කරයි. family එකක් query fail හෝ empty වුණා නොත් අනෙක් family එක block වෙන්න නෑ.

redirect default වාර 5 පමණ, 301, 302, 303, 307, 308 support කරනවා. 303 සහ 301/302 non-idempotent request `GET` වෙත convert කර request body drop කරනවා, එම request body විස්තර කරන field ඉවත් කරනවා; 307/308 method සහ replay-able request body රඳවා ගනී, replay කරන්න බැරි නම් response original ලෙස ආපසු. relative `Location` RFC 3986 අනුව resolve කරයි, `#fragment` වැනි fragment-only reference current path සහ query string රඳවා ගනී, cross-origin hop වල `authorization`, `cookie`, `proxy-authorization` සහ old `host` field ඉවත් කරනවා. hops ගෙවුණු විට `ReqError::TooManyRedirect` ආපසු; `with_max_redirect` 0 ලෙස set කළ විට follow කරන්න නෑ, සෘජුවම `3xx` response ආපසු.

## ගොනු සැකැස්ම

- `src/client/`: ක්ලයන්ට්, නිර්මාණකරු, ඉල්ලීම් සහ ප්‍රතිචාර, ඩිෆෝල්ට් ක්ලයන්ට් සහ ප්‍රොටෝකෝල ව්‍යාප්තය. කාර්යභාර අනුව `mod.rs` (ක්ලයන්ට් මූලික කොටස සහ ප්‍රොටෝකෝල ව්‍යාප්තය), `builder.rs` (ක්ලයන්ට් උපාය සහ TLS සැකසුම), `h2_pool.rs` (බහු-පාරිභෝගික සම්බන්ධතා වගු සහ නිෂ්ක්‍රිය පිරිසිදු කිරීම), `request.rs` (ඉල්ලීම් ආකෘතිය සහ නිර්මාණකරු), `response.rs` (ප්‍රතිචාර හිම හා ප්‍රවාහාකාර ප්‍රතිචාර භාණ්ඩය), `conn.rs` (සම්ප්‍රේෂණය සහ සම්බන්ධතා කුලිය), `redirect.rs` (නැවත යොමු නැවත ආදේශනය), `default.rs` (ට්‍රේඩ්-ස්ථානීය ඩිෆෝල්ට් ක්ලයන්ට්) ලෙස වෙන් කර ඇත.
- `src/mid.rs`: `AsyncFn` middleware, `Next`, `pipe`, `Middleware` සහ retry, timeout, header injection.
- `src/auth.rs`: URL parse සහ 24-byte inline authority.
- `src/pool/`: වෙබ් අඩවි සහ සමස්ත ප්‍රමාණය අනුව පාලනය කරන නිෂ්ක්‍රිය සම්බන්ධතා පුල් සහ ප්‍රතිචක්‍රීකරණ හුක්; `mod.rs` (උපාය), `inner.rs` (වෙබ් අඩවි වගු සහ LRU ගොදුර), `lease.rs` (පුල් හැන්ඩ්ල් සහ කුලිය), `reclaim.rs` (ප්‍රතිචක්‍රීකරණ හුක්) ලෙස වෙන් කර ඇත.
- `src/h1/`: HTTP/1.1 හිම දෘශ්‍ය, ඛණ්ඩිත කියවීම සහ ඉල්ලීම් කේතනය; `scan.rs`, `head.rs`, `conn.rs`, `encode.rs` ලෙස වෙන් කර ඇත. සාමාන්‍ය ව්‍යාකරණය සහ කියවීමේ ජනේලය `hio_http1` වෙතින් ලැබෙන අතර, `scan.rs` තුළ HTTP/1.1 සඳහා විශේෂිත සිහින් වැස්ම පමණක් රඳවා තබා ඇත.
- `src/h2/`: HTTP/2 ක්ලයන්ට් බහු-පාරිභෝගික, ද්වි-දිශානුක්ත ප්‍රවාහ පාලනය, ප්‍රවාහ තත්ත්ව යන්ත්‍රය සහ සම්බන්ධතා ප්‍රවේශය; `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs` ලෙස වෙන් කර ඇත. ෆ්‍රේම් කේතනය/විකේතනය සහ නියත අගයන් `hio_h2::frame` වෙතින් ලැබේ.
- `src/error.rs`: ඒකාබද්ධ `ReqError`; රැලි වල්පාතය පාරදෘශ්‍ය ප්‍රතිප්‍රේෂණය.
- `tests/client.rs`: HTTP/1.1, HTTP/2, file upload, redirect, JSON, middleware, default client සහ TLS end-to-end use cases.
- `tests/read_timeout.rs`: කියවීමේ නිෂ්ක්‍රිය කාලසීමාව, මන්දගාමී ප්‍රවාහ ප්‍රතිසංස්ථාපනය, විශාල භාණ්ඩ කපා දැමීම, නැවත යොමු උරුම වීම සහ HTTP/2 බහු-පාරිභෝගික මරණීය සම්බන්ධතා ඉවත් කිරීමේ පරීක්ෂණ.
- `tests/h1.rs`: HTTP/1.1 පණිවිඩ ස්කෑන් කිරීම සහ හිම විශ්ලේෂණ පරීක්ෂණ.
- `tests/h2.rs`: HPACK encode/decode, frame state machine, flow control, cancel සහ wake regression use cases.
- `tests/pool.rs`: සම්බන්ධතා පුල් කුලිය, වෙබ් අඩවි සීමාව සහ ප්‍රතිචක්‍රීකරණ පරීක්ෂණ.
- `tests/miri_mem.rs`: cancel, half-packet retry, 100-stream cancel, recycle-to-zero සහ 1000-connection density audit.

## tests

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` simulation portion Miri Tree Borrows සහ strict provenance check සමඟ run වෙනවා; real loopback portion Linux සහ macOS වල 1000 keepalive සම්බන්ධතා සාදයි, `ktls_cnt`, `user_tls_size`, `rss_delta_kb` සහ `kb_per_conn` print කරයි, descriptor count initial value වෙත ආපසු verify කරනවා. Linux වල `ktls` enable කර kernel එක `tls` module load කර ඇත්නම්, `ktls_cnt` 1000 විය යුතුයි, `user_tls_size` 0 විය යුතුයි; නැත්නම් user-space TLS වෙත ආපසු, සෑම සම්බන්ධතාවකටම 2 KB ට අඩු memory.

## කාර්යසාධන ඇගයීම් විස්තර

${ ./bench/detail.md }
