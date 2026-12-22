# hio_req

Ang thread-local na HTTP client ng hio.

Ipinaakda nito ang URL at connection pool, HTTP/1.1 na message, HTTP/2 na multiplexing, HPACK, DNS, TLS, at JSON sa iisang antas, ngunit maghiwalay ang bawat komponente: bawat connection ay kinaluwalan lamang ng isang core, ang estado ay pamamahalaan gamit ang `Rc`, `RefCell`, at `Cell`, at walang lock o atomic na operasyon sa hot path.

Maaaring sumulat ang upper layer ng `get`, `post`, at `.await` gaya ng karaniwang client, habang sa baba pa rin ay ginagamit ang single-core connection pool at multiplexed na connection; ang middleware ay pinagsasama gamit ang `AsyncFn` ng Rust 2024, at ang buong chain ay monomorphized sa compile time, walang `Box<dyn ...>` na lumilikha.

## Pagsusuri sa Pagganap

${ ./bench.md }

## Pangunahing Katangian

- Single-core, walang lock: ang connection pool, flow table, at flow window ay modelo batay sa thread ownership, hindi ibabahagi sa ibang core.
- Paglilipat ng connection: ang idle na HTTP/1.1 connection ay nabubura ayon sa site, pagkatapos madrain ang `keep-alive` response ay awtomatikong ibinalik sa pool; ang HTTP/2 connection ay nananatili at ginagamit-ulit ayon sa site.
- Awtomatikong negosyasyon ng protocol: ang TLS ay nag-aalok ng `h2` at `http/1.1` ayon sa `AlpnPolicy`, pagkatapos ng handshake, pumili ng multiplexed o message-based connection ayon sa `alpn_protocol`; sa plaintext, maaaring direktang gumamit ng HTTP/2 prior knowledge.
- Zero-copy upload: ang `.body_file(file, offset, len)` ay gumagamit ng `send_file` sa plaintext o kernel-offloaded na connection; sa user-space TLS, awtomatikong bumabalik sa encrypted read/write, at hindi man lang saan maikakailanlang lalampasin ang record protection.
- Zero-copy reception: ang `chunk_managed` ng HTTP/2 ay direktang nagbabalik ng pooled na frame chunk; ang HTTP/1.1 ay kopya mula sa connection read window at agad na ibinabalik ang window.
- Monomorphized na middleware: ang `AsyncFn`, `Next`, `pipe`, at `Middleware` ay bumubuo ng zero-boxing na pipeline; ang retry, timeout, at authentication header ay inline sa compile time.
- Matalas na proteksyon ng message: ang mga risk ng request smuggling tulad ng magkaibang `Content-Length`, pagkakaugnay ng `Transfer-Encoding` at `Content-Length`, at obs-fold, ay tatanggihan.
- Opsyonal na JSON: pabalak lamang ang `sonic-rs` kapag na-enable ang `json` feature; walang JSON dependency sa default build.
- Default content negotiation at streaming decompression: Kapag hindi hayagang ideklara ng tumatawag ang `accept-encoding` at hindi ginamit ang `Range`/`HEAD`, awtomatikong ipinapadala ang `zstd, br, gzip`; ang response body ay unti-unting dinadecode sa `chunk_managed`, `into_buf`, at `json`; pinapanatili ng `auto_decompress(false)` ang orihinal na compressed bytes, at kapag nabigo ang decompression, in-mark na masira ang koneksyon at hindi ibinabalik sa pool. Aktibo ang `compress` feature sa default.

## Paggamit at Interaksyon

Ang sumusunod na halimbawa ay tumutugma sa `examples/req_basic.rs`, na nagsisimula ng keep-alive server sa deterministic simulated backend, at isinusulong nang may pagkakasunod-sunod ang retry middleware, authentication header middleware, thread-local na `get`/`post`, at `into_buf`.

```rust
//! HTTP/1.1 na demo na gumagana sa deterministic simulated backend.
//!
//! Unang pinapagana ng programa ang keep-alive server sa loob ng proseso, napilitang ginigupit ang unang response upang may gawain ang retry middleware,
//! pagkatapos ay nagpapadala ng request sa pamamagitan ng typed client at thread-local na convenience function.
//! Walang tinuntunan na tunay na socket sa buong proseso, kaya agad na matatapos sa anumang platform.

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

/// Maximum na byte na maaasahan sa isang read ng demo server.
const READ_CHUNK: usize = 4096;

/// Response body na ibinabalik ng server pagkatapos ng normal na connection.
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

    // Ang unang request ay nakadating ginupit na response, ang retry middleware ay buksan ng ibang connection bago matagumpay.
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

    // Ang header middleware ay inii-inject ang isang field sa ordinaryong request.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Ang convenience path ay gumagamit ng thread-local default client.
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

    // Ang middleware constructor ay ordinaryong value lamang; ang linyang ito ay nagpapakita na maaaring lumikha ng header helper value nang walang client na hawak.
    let _mid = header_mid("x-example", "value");
  });
}

/// Magpatuloy sa pagbabasa ng dagdag na byte at isulat sa `buf`, bumalik ng `false` kapag tapos ang input.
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

/// Basahin ang isang request header at ibalik ang haba nito.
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

/// Serbisyo ng keep-alive request; ang unang response ay napilitang ginupit.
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

## Pagkontrol sa mga Feature

Walang na-enable na optional dependency sa default.

- `json`: Na-eenable ang `sonic-rs` encoding/decoding, dagdag ang `.json_body()`, `Response::json()`, at `DefaultResponse::json()`.
- `tls`: ina-activate ang `hio_tls`, `rustls`, at `webpki-roots`; idinadagdag ang HTTPS, built-in na Mozilla root certificates, ALPN negotiation, `ClientBuilder::with_tls_cfg`, at `with_root_cert`.

Walang sariwang `hio_req` feature ang kTLS: ito ay tinutukoy ng `hio_tls/ktls` sa dependency graph. Iniuulat ng `Client::ktls_conn_cnt()` at `user_tls_size()` ang offloading status ng mga idle na koneksyon.

Buksan nang kinakailangan sa dependencies ng `Cargo.toml`, halimbawa pagpapatupad ng JSON at TLS sa sabay: `features = ["json", "tls"]`.

## Client

Ang `ClientBuilder::new(driver)` ay tumatanggap ng isang driver, pagka-build ay nakakakuha ng clonable na `Client`. Ang clone ay nagdadagdag lamang ng isang reference count, at lahat ng handle ay nagbabahagi ng connection pool, resolver, at TLS configuration.

Ang clock ng `Client<D, C = SystemClock>` at `ClientBuilder<D, C = SystemClock>` ay isang generic parameter; system clock ang default na ginagamit.

Karaniwang configuration:

- `with_timeout(Duration)`: Default na deadline para sa buong request, maaaring i-override ng `.timeout()` bawat request.
- `with_read_timeout(Duration)`: idle timeout para sa isang read operation; default ay `None`. Sinasaklaw nito ang TLS handshake, pagtanggap ng response headers, at chunked na pagtanggap ng response body; awtomatikong nire-reset sa bawat pagtanggap ng data; awtomatikong isinasara at inaalis ng HTTP/2 ang mga silent dead link; maaaring i-overwrite per request gamit ang `.read_timeout()`.
- `with_pool_cfg(PoolCfg)`: Limit ng idle connection bawat site at sa global, at idle na buhay-hangga.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto`, o `H2PriorKnowledge`.
- `with_max_redirect(u32)`: Default ay 5; kapag 0, hindi susunod ang redirect.
- `with_resolver(Resolver)`: pinapalitan ang default na DNS resolver (ang default ay naglo-load ng system DNS configuration gamit ang `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: pinapalitan ang clock na ginagamit sa idle timestamps at binabago ang clock parameter ng builder sa `C2`; sa deterministic na test, ipinapasa ang mock driver.
- `with_tls_cfg(ClientConfig)`: gumagamit ng kumpletong rustls configuration na binuo ng caller (pinapalitan ang built-in na mga root certificate); sa build time, ia-overwrite pa rin ang `alpn_protocols` at i-e-enable ang traffic key extraction.
- `with_root_cert(der)`: nagdaragdag ng isang DER trust anchor sa built-in na mga Mozilla root certificate (`webpki-roots`).

Default na naka-enable ang built-in na mga Mozilla root certificate (`webpki-roots`), kaya maaaring direktang i-request ang mga karaniwang HTTPS site nang walang karagdagang configuration. Kung kailangan ng self-signed o pribadong CA, tawagin ang `.with_root_cert(der)` para magdagdag ng trust anchor, o `.with_tls_cfg(cfg)` para sa ganap na custom na configuration.

```rust
// Direktang gumamit ng built-in na mga root certificate para sa pampublikong HTTPS; para sa pribadong CA, tawagin ang .with_root_cert(der) para magdagdag ng trust anchor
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

Nag-aal

- `header(name, value)`: Magdadagdag ng field; ang pangalan ay ipapalit sa lowercase; ang pangalan at halaga ay maaaring i-borrow mula sa `&str`, at kung hindi higit sa 8 ang mga field, pipilian ay inlined.
- `body_buf(impl IoBuf)`: Kopyahin ang visible prefix bilang in-memory body.
- `body_local(LocalBuf)`: Direkso ipasa ang in-memory body, walang kopya.
- `body_file(file, offset, len)`: Gamitin ang file range bilang request body.
- `timeout(Duration)`: I-override ang deadline ng kasalukuyang request.
- `read_timeout(Duration)`: Nagpapalit sa read idle timeout ng kasalukuyang request.
- `json_body(&T)`: I-serialize bilang JSON body at i-set ang content type.
- `send()`: Ipadala sa default pipeline.
- `send_with(mid)`: Imbaher ng karagdagang middleware layer sa labas ng `Client::execute`.
- `into_request()`: Paghahati ng URL lamang at ibabalik ang `Request`, para sa custom na service composition.

Makukuha sa `Response`:

- `status()`: `StatusCode`, maaawitin ang `as_u16()` at `reason()`, gamit ang `is_success()` / `is_bodyless()` upang tukuyin ang kategorya.
- `header(name)`: Hanapin ang unang field ayon sa pangalan, case-insensitive.
- `header_li()`: Nagbabalik ng zero-allocation iterator na tinatalnang sa wire order ang lahat ng field.
- `chunk_managed()`: Ibalik ang susunod na `LocalBuf` chunk, bumalik ng `None` kapag tapos.
- `into_buf()`: Pinagsasama ang natitirang response body sa isang `LocalBuf`. Ang default na client response ay may hawak na buong response body, ang kanyang `into_buf()` ay synchronous na nagbabalik ng buffer, hindi na pinapalibutan ng `Result`.
- `json::<T>()`: I-decode ang natitirang response body bilang JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: Binabasa o dinadynamikong ayos ang idle timeout para sa pagtanggap ng sunod-sunod na response body.

Ang mga uri ng request body, method, at status code ay `Body`, `Method`, `StatusCode`, at `HeaderPair`; ang `Method` at `StatusCode` ay galing sa `hio_http_base::vocab`, iisang kopya na ginagamit rin ng server. Ang pagpapalawak ng method ay gumagamit ng `custom_method(name)` na ini-validate gamit ang token syntax ng RFC 9110, nagbabalik ng method variant at orihinal na token; ang `method(name)` ng builder ay direktang pinapalit ang method.

## Middleware

Ang middleware ay nakabase sa `AsyncFn`: ang service ay anumang `AsyncFn(Request) -> Result<Response>`, ang middleware ay `AsyncFn(Request, Next<&S>) -> Result<Response>`. Ang `pipe` ang pinagsasama ng dalawa, ang `Middleware` ang nagbabalot pa ng combined result, at walang dynamic dispatch sa buong chain.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Kung ang middleware ay may kinakailangang i-save na configuration, gamitin ang `Mid`: ang `run` method nito ay nagdudulot ng internal service bilang generic parameter, kaya't hindi kailangang pangunutan ang specific service type ng helper function, at mananatili pa rin itong fully monomorphized.

- `retry_mid(RetryCfg)`: Lapat lamang sa idempotent na methods; default ay dalawang pag-retry. Ang `RetryCfg` ay suporta sa `with_max_retry`, `with_delay`, at `with_backoff`, ang built-in na mga pagsusuri ay saklaw ng `UnexpectedEof`, connection reset, broken pipe, at timeout. Ang mga request na may hindi maaaring i-replay na response body (hal. bukas na file) ay hindi pipiitulin.
- `timeout_mid(Duration)`: Deadline ng isang attempt; kapag lampas, ibabalik ang `ReqError::Timeout`.
- `header_mid(name, value)`: I-inject kapag wala ang field.
- `bearer_auth_mid(token)`: I-inject ang `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

Ang `Middleware::with` ay nakakonekta ng raw `AsyncFn` middleware, ang `Middleware::with_mid` ay nakakonekta ng `Mid` constructor, at maaari silang mag-interchange na chain combination.

## Thread-Local Default Client

Ang `install_default_client(client)` ay nagpapa-install ng specific client sa kasalukuyang thread, ang `clear_default_client()` ay pinapapatalsik. Pagkatapos ay maaaring tawagin ang free function nang walang kailangang hawak na client:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Kasama sa mga free function ang `get`, `post`, `put`, `delete`, `head`, `patch`, `options`, at `request(method, url)`, nagbabalik ng `DefaultRequestBuilder`, pagkatapos i-send ay nakukuha ang `DefaultResponse`. Ang default na slot ay iniaalam gamit ang `thread_local! { LazyCell<RefCell<Option<...>>> }`, walang allocation kapag hindi ginagamit.

Ang convenience path na ito ay kinakailangang ma-wipe ang specific driver type, kaya't bawat tawag ay naglalaan ng isang local future; ang typed na `Client` at ang buong middleware pipeline ay mananatiling zero-boxing. Kapag walang na-install na client, ibabalik ng pagpapadala ang `ReqError::NoDefaultClient`.

## Connection Reuse at Protocol Negotiation

Ang mga HTTP/1.1 na connection ay inilalagay sa `ConnPool` ayon sa site. Kapag ganap na naka-drain ang response body at boses ang `keep-alive`, ang lease ay bumabalik sa pool gamit ang `mark_reusable`; kapag may `Connection: close` sa request headers, kahit naka-declare ang persistent connection sa response, hindi babalik sa pool; ang mga na-early discard, may protocol error, o naka-timeout na connection ay diriktit na isasara. Ang 1 Hz reclamation hook sa executor ay linalisin ang mga na-expire na idle connection; maaawitin ang katayuan ng pool sa pamamagitan ng `Client::idle_conn_cnt()` at `idle_site_cnt()`; ang `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool`, at `driver` ay mga ibang entry point para sa obserbasyon.

Ang mga HTTP/2 connection ay iniimbak bawat site sa isang single-core mapping; ang bawat request sa iisang connection ay may sariling `H2Stream`. Pagkatanggap ng `GOAWAY`, pagkabigo ng transmission, o pagkakaroon ng closure, alisin ito sa susunod na lookup at gagawan ng bago kung kinakailangan; may site limit ang mapping, at kapag nalampasan, uunahing i-evict ang mga hindi magagamit na connection. Ang bilang ng concurrent streams ay binibilang ayon sa RFC 9113 §5.1.2 para sa mga registered streams: ang stream na nagpadala na ng `END_STREAM` sa lokal na panig ay itinuturing pa ring half-closed at kumakain ng slot sa kabilang panig hanggang sa matapos din ang response direction. Ang mga `1xx` intermediate response ay itinatapon at hindi isinasama sa concurrent limit; ang `1xx` na may `END_STREAM` at ang higit sa 8 na `1xx` ay parehong nagdudulot ng stream error reset; ipinapasa lamang ang `te` kapag ang value nito ay `trailers`, ang ibang connection-related fields ay hindi isinasama. Ang mga huling dumating na `DATA` sa isang saradong stream ay kasama pa rin sa connection window; ang quota nito ay ibinabalik nang paunti-unti ayon sa kalahating window, tulad ng sa normal na receive path, at hindi nagpapalaki ng `WINDOW_UPDATE` sa bawat frame.

Pagpili ng protocol:

- Platinum na `H2PriorKnowledge`: Direktang hiwain ang `TcpStream`, ipadala ang HTTP/2 prior knowledge.
- Platinum na ibang policy: Gamitin ang HTTP/1.1.
- TLS: Pagkatapos ng handshake, binabasa ang ALPN; kung napagkasunduan ang `h2`, hahatiin ang TLS stream at papasok sa HTTP/2. Kung hindi napagkasunduan ang `h2` sa ilalim ng `H2PriorKnowledge`, direktang ibabalik ang protocol error; para sa ibang policy, babalik sa HTTP/1.1.

Kapag ang host ng URL ay IPv4 o IPv6 literal, direktang kumonektang hindi naglilinis ng DNS query; ang ibang host ay sinusundan ang Happy Eyeballs v2 ng RFC 8305: parallel na query ng AAAA at A, interleave ayon sa family, bawat 250 millisecond ang susunod na connection, ang unang tagumpay ang mananalo at kanselahin ang iba pang subok. Ang pagkabigo o kahit walang result ng isang family ay hindi pagpapatagal ng kabilang family.

Ang redirect ay default na hanggang 5 hops, suporta ang 301, 302, 303, 307, 308. Ang 303 at 301/302 na hindi idempotent na request ay papalitan sa `GET` at tatanggalin ang request body, kasama ang mga field na naglalarawan nito; ang 307/308 ay pananatili ang method at replayable na request body, kapag hindi ma-replay, ibabalik ang response nang wala pagbabago. Ang relative na `Location` ay pinagsasama ayon sa RFC 3986, ang fragment-only reference na `#fragment` ay pananatili ang kasalukuyang path at query string; ang cross-origin redirect ay tatanggalin ang `authorization`, `cookie`, `proxy-authorization`, at lumang `host` field. Kapag naubos ang hops, ibabalik ang `ReqError::TooManyRedirect`; kapag `with_max_redirect` ay 0, hindi susunod, direktang ibabalik ang `3xx` response.

## Layout ng file

- `src/client/`: client, builder, request at response, default client, at protocol dispatch. Hinati ayon sa responsibilidad: `mod.rs` (pangunahing core ng client at protocol dispatch), `builder.rs` (mga patakaran ng client at TLS configuration), `h2_pool.rs` (multiplexed connection table at idle cleanup), `request.rs` (request model at builder), `response.rs` (response headers at streaming response body), `conn.rs` (transport at connection lease), `redirect.rs` (redirect replay), `default.rs` (thread-local default client).
- `src/mid.rs`: `AsyncFn` middleware, `Next`, `pipe`, `Middleware`, at retry, timeout, header injection.
- `src/auth.rs`: URL parsing at 24-byte inline authority.
- `src/pool/`: idle connection pool na kinokontrol ayon sa site at kabuuang bilang, kasama ang mga reclaim hook; nahahati sa `mod.rs` (mga patakaran), `inner.rs` (site table at LRU heap), `lease.rs` (pool handle at lease), at `reclaim.rs` (reclaim hooks).
- `src/h1/`: HTTP/1.1 header view, chunked reading, at request encoding; nahahati sa `scan.rs`, `head.rs`, `conn.rs`, at `encode.rs`; ang pangkalahatang grammar at read window ay mula sa `hio_http1`, habang ang `scan.rs` ay nagpapanatili lamang ng manipis na wrapper na partikular sa HTTP/1.1.
- `src/h2/`: HTTP/2 client multiplexing, bidirectional flow control, stream state machine, at connection entry point; nahahati sa `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, at `stream.rs`; ang frame encoding/decoding at mga constants ay mula sa `hio_h2::frame`.
- `src/error.rs`: Unified na `ReqError`, transparent forwarding ng dependency errors.
- `tests/client.rs`: HTTP/1.1, HTTP/2, file upload, redirect, JSON, middleware, default client, at TLS end-to-end na use cases.
- `tests/read_timeout.rs`: mga test case para sa read idle timeout, pag-reset ng mabagal na stream, pag-truncate ng malaking body, pag-inherit ng redirect, at pag-evict ng zombie connections mula sa HTTP/2 multiplexing.
- `tests/h1.rs`: mga test case para sa pag-scan ng HTTP/1.1 message at pag-parse ng headers.
- `tests/h2.rs`: HPACK coding/decoding, frame state machine, flow control, cancellation at wakeup regression test cases.
- `tests/pool.rs`: mga test case para sa connection pool lease, site limit, at reclaim.
- `tests/miri_mem.rs`: Cancellation, half-packet retry, hundred-stream cancellation, reclamation to zero, at thousand-connection density audit.

## Pagsusulit

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Ang simulated na bahagi ng `tests/miri_mem.rs` ay gumagana sa Tree Borrows at strict source checking ng Miri; ang tunay na loopback na bahagi ay naglililikha ng isang libuung keep-alive connection sa Linux at macOS, ipinapaliwanag ang `ktls_cnt`, `user_tls_size`, `rss_delta_kb`, at `kb_per_conn`, at inu-verify na bumabalik ang bilang ng descriptor sa simula. Kapag ang Linux ay may na-enable na `ktls` at na-load na `tls` module sa kernel, ang `ktls_cnt` ay dapat 1000 at `user_tls_size` ay dapat 0; kung hindi, bumabalik sa user-space TLS, at bawat connection ay less than 2 KB.

## Detalye ng performance evaluation

${ ./bench/detail.md }
