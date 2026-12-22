# hio_req

Thread-local HTTP client for hio.

It places URL and connection pool, HTTP/1.1 messages, HTTP/2 multiplexing, HPACK, DNS, TLS, and JSON in the same layer, yet each component remains independent: every connection belongs to a single core, state is managed by `Rc`, `RefCell`, and `Cell`, and the hot path is free of locks and atomic operations.

Upper layers can write `get`, `post`, and `.await` just like common clients, while the underlying layer still reuses single-core connection pools and multiplexed connections; middleware is composed with Rust 2024's `AsyncFn`, the entire chain is monomorphized at compile time, and no `Box<dyn ...>` is produced.

## Performance Benchmark

${ ./bench.md }

## Core Features

- Single-core lock-free: connection pools, flow tables, and flow windows are all modeled around thread ownership and never shared across cores.
- Connection reuse: idle HTTP/1.1 connections are reclaimed per site and automatically returned to the pool after `keep-alive` responses are drained; HTTP/2 connections persist per site and are reused.
- Automatic protocol negotiation: TLS offers `h2` and `http/1.1` per `AlpnPolicy`, and after the handshake, `alpn_protocol` selects multiplexed or message-based connections; cleartext can use HTTP/2 prior knowledge directly.
- Zero-copy upload: `.body_file(file, offset, len)` uses `send_file` on cleartext or kernel-offloaded connections; on userspace TLS it automatically falls back to encrypted read/write, never bypassing record protection.
- Zero-copy receive: HTTP/2's `chunk_managed` returns pooled frame blocks directly; HTTP/1.1 copies once from the connection read window and immediately returns it.
- Monomorphized middleware: `AsyncFn`, `Next`, `pipe`, and `Middleware` form a zero-boxing pipeline; retry, timeout, and auth headers are all inlined at compile time.
- Strict message hardening: request-smuggling risks such as conflicting `Content-Length`, coexisting `Transfer-Encoding` and `Content-Length`, and obs-fold are all rejected.
- Optional JSON: `sonic-rs` is pulled in only when the `json` feature is enabled; the default build has no JSON dependency.
- Default content negotiation and streaming decompression: when the caller does not explicitly declare `accept-encoding` and does not use `Range`/`HEAD`, `zstd, br, gzip` is sent automatically; the response body is incrementally decoded in `chunk_managed`, `into_buf`, and `json`. `auto_decompress(false)` retains the raw compressed bytes; a decompression failure poisons the connection instead of returning it to the pool. The `compress` feature is enabled by default.

## Usage and Interface

The following example corresponds to `examples/req_basic.rs`, which spins up a keep-alive server on a deterministic simulated backend and demonstrates, in sequence, the retry middleware, auth-header middleware, thread-local `get`/`post`, and `into_buf`.

```rust
//! An HTTP/1.1 demo running on a deterministic simulated backend.
//!
//! The program first starts an in-process keep-alive server, deliberately truncates the first response so the retry middleware has work to do,
//! then sends requests via the typed client and thread-local convenience functions respectively.
//! No real sockets are touched at any point, so it completes instantly on any platform.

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

/// Maximum number of bytes the demo server reads in a single call.
const READ_CHUNK: usize = 4096;

/// Response body returned by the server after a healthy connection.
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

    // The first request encounters a truncated response; the retry middleware opens a new connection and succeeds.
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

    // The header middleware injects a field into ordinary requests.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // The convenience path uses the thread-local default client.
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

    // Middleware constructors are just plain values; this line only shows that header helper values can be constructed without holding a client.
    let _mid = header_mid("x-example", "value");
  });
}

/// Continue reading more bytes into `buf`; returns `false` when input is exhausted.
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

/// Read one request header and return its length.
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

/// Service keep-alive requests; the first response is intentionally truncated.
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

## Feature Gates

No optional dependencies are enabled by default.

- `json`: enables `sonic-rs` codec, adds `.json_body()`, `Response::json()`, and `DefaultResponse::json()`.
- `tls`: Enables `hio_tls`, `rustls`, and `webpki-roots`, adding HTTPS, built-in Mozilla root certificates, ALPN negotiation, `ClientBuilder::with_tls_cfg`, and `with_root_cert`.

kTLS has no standalone `hio_req` feature; it is governed by `hio_tls/ktls` in the dependency graph. `Client::ktls_conn_cnt()` and `user_tls_size()` report the offload status of idle connections.

Enable as needed in the dependency section of `Cargo.toml`, e.g. enabling both JSON and TLS: `features = ["json", "tls"]`.

## Client

`ClientBuilder::new(driver)` takes a driver; building yields a cloneable `Client`. Cloning only increments the reference count once; all handles share the connection pool, resolver, and TLS configuration.

The clock in `Client<D, C = SystemClock>` and `ClientBuilder<D, C = SystemClock>` is a generic parameter that defaults to the system clock.

Common configuration:

- `with_timeout(Duration)`: default deadline for the entire request; `.timeout()` can override per request.
- `with_read_timeout(Duration)`: Per-read idle timeout, default `None`; covers TLS handshake, response headers, and chunked response body reception, automatically resets each time data is received, automatically closes and evicts silently dead HTTP/2 connections, and `.read_timeout()` can override it per request.
- `with_pool_cfg(PoolCfg)`: per-site and global idle connection limits and idle lifetime.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto`, or `H2PriorKnowledge`.
- `with_max_redirect(u32)`: default is 5; set to 0 to not follow redirects.
- `with_resolver(Resolver)`: Replaces the default DNS resolver (by default, system DNS configuration is loaded via `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: replaces the clock used for idle timestamps and changes the builder's clock parameter to `C2`; in deterministic tests, pass a mock driver.
- `with_tls_cfg(ClientConfig)`: Uses the complete rustls configuration built by the caller (replacing the built-in root certificates); during construction, it still overrides `alpn_protocols` and enables traffic key extraction.
- `with_root_cert(der)`: Appends a DER trust anchor on top of the built-in Mozilla root certificates (`webpki-roots`).

Built-in Mozilla root certificates (`webpki-roots`) are enabled by default, so requesting common HTTPS sites directly requires no additional configuration; for self-signed or private CAs, call `.with_root_cert(der)` to append a trust anchor, or use `.with_tls_cfg(cfg)` for fully custom configuration.

```rust
// Use the built-in root certificates to access public HTTPS directly; for private CAs, call .with_root_cert(der) to append a trust anchor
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

`Client` provides `get`, `post`, `put`, `delete`, `head`, `patch`, `options`, and `request(method, url)`. All methods on `RequestBuilder<'a, D, C>` are chainable; URLs and fields borrow caller input via `Cow`:

- `header(name, value)`: appends a field; the name is normalized to lowercase. Both name and value may borrow `&str`, and fields are stored inline when there are no more than 8.
- `body_buf(impl IoBuf)`: copies the visible prefix into an in-memory body.
- `body_local(LocalBuf)`: transfers the in-memory body directly without copying.
- `body_file(file, offset, len)`: uses a file range as the request body.
- `timeout(Duration)`: overrides the deadline for this request.
- `read_timeout(Duration)`: Overrides the read idle timeout for this request.
- `json_body(&T)`: serializes to a JSON body and sets the content type.
- `send()`: sends through the default pipeline.
- `send_with(mid)`: wraps an additional layer of middleware outside `Client::execute`.
- `into_request()`: only parses the URL and returns a `Request`, convenient for custom service composition.

`Response` exposes:

- `status()`: `StatusCode`, readable via `as_u16()` and `reason()`, with `is_success()` / `is_bodyless()` to determine the category.
- `header(name)`: looks up the first field by name, case-insensitive.
- `header_li()`: returns a zero-allocation iterator that walks all fields in wire order.
- `chunk_managed()`: returns the next `LocalBuf` chunk; returns `None` when done.
- `into_buf()`: aggregates the remaining response body into a `LocalBuf`. The default client response already holds the complete body, so its `into_buf()` returns the buffer synchronously without wrapping in a `Result`.
- `json::<T>()`: decodes the remaining response body as JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: Reads or dynamically adjusts the idle timeout for receiving subsequent response bodies.

The types for request body, method, and status code are `Body`, `Method`, `StatusCode`, and `HeaderPair`; `Method` and `StatusCode` come from `hio_http_base::vocab` and are shared with the server. Extended methods are validated against the RFC 9110 token grammar via `custom_method(name)`, returning the method variant and the original token; the builder's `method(name)` directly replaces the method.

## Middleware

Middleware is built on `AsyncFn`: a service is any `AsyncFn(Request) -> Result<Response>`, and middleware is `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` composes the two, and `Middleware` further wraps the composition; the entire chain has no dynamic dispatch.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware that needs to store configuration is implemented with `Mid`: its `run` method takes the inner service as a generic parameter, so helper functions need not name a concrete service type and remain fully monomorphized.

- `retry_mid(RetryCfg)`: retries only idempotent methods; the default is two retries. `RetryCfg` supports `with_max_retry`, `with_delay`, and `with_backoff`; the built-in predicate covers `UnexpectedEof`, connection reset, broken pipe, and timeout. Requests whose response body is not replayable (e.g., an opened file) are not retried.
- `timeout_mid(Duration)`: deadline for a single attempt; returns `ReqError::Timeout` on expiry.
- `header_mid(name, value)`: injects the field when it is missing.
- `bearer_auth_mid(token)`: injects `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` accepts a raw `AsyncFn` middleware; `Middleware::with_mid` accepts a `Mid` constructor; the two can be chained alternately.

## Thread-Local Default Client

`install_default_client(client)` installs a concrete client onto the current thread; `clear_default_client()` removes it. Afterward, free functions can be called directly without explicitly holding a client:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Free functions include `get`, `post`, `put`, `delete`, `head`, `patch`, `options`, and `request(method, url)`, which return a `DefaultRequestBuilder`; after sending, you obtain a `DefaultResponse`. The default slot is stored in `thread_local! { LazyCell<RefCell<Option<...>>> }`, so no allocation occurs until it is first used.

This convenience path must erase the concrete driver type, so each call boxes a local future; the typed `Client` and the entire middleware pipeline remain zero-boxing. Sending without an installed client returns `ReqError::NoDefaultClient`.

## Connection Reuse and Protocol Negotiation

HTTP/1.1 connections are pooled per site in `ConnPool`. When the response body is fully drained and `keep-alive` is in effect, the lease returns to the pool via `mark_reusable`; if the request carries `Connection: close`, the connection is not pooled even when the response declares persistent, and connections that were dropped early, hit a protocol error, or timed out are closed outright. A 1 Hz reclamation hook on the executor sweeps expired idle connections; `Client::idle_conn_cnt()` and `idle_site_cnt()` expose pool state, while `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool`, and `driver` are the remaining observability entry points.

HTTP/2 connections are stored in a per-site, single-core map; multiple requests on the same connection each own an independent `H2Stream`. Once a connection receives `GOAWAY`, encounters a transport failure, or is closed, the next lookup removes it and a new connection is created on demand. The map enforces a per-site cap; when exceeded, unavailable connections are evicted first. The concurrent stream count is tallied per RFC 9113 §5.1.2 by counting in-flight streams: a stream whose local side has already sent `END_STREAM` still counts as half-closed and occupies peer quota until the response direction also closes. `1xx` intermediate responses are dropped and do not count toward the concurrency cap; a `1xx` carrying `END_STREAM` and more than 8 `1xx` responses both trigger a stream-error reset. `te` is forwarded only when its value is `trailers`; all other connection-specific fields are not sent on the wire. Late `DATA` on an already-closed stream still consumes connection-window quota, which is returned in half-window batches just like the normal receive path, rather than amplifying `WINDOW_UPDATE` frame by frame.

The HTTP/2 client validates `Content-Length` when parsing response headers, rejecting empty values, non-decimal values, overflow, and duplicate fields. For responses that permit a body, the client checks the declared length against the `DATA` byte count with padding stripped; flow control still charges the full payload. `HEAD` and `304` may carry a non-zero representing length.

When the body exceeds the declared length or terminates early, the client resets only the offending stream. After the response headers have been consumed, `next_chunk` returns `ReqError::H2`. If the final response headers end the stream directly with a length mismatch, `recv_head` raises an error.

Protocol selection:

- Cleartext with `H2PriorKnowledge`: splits the `TcpStream` directly and sends HTTP/2 prior knowledge.
- Cleartext with other policies: uses HTTP/1.1.
- TLS: After the handshake, read ALPN; if `h2` is negotiated, split the TLS stream into HTTP/2. `H2PriorKnowledge` returns a protocol error immediately when `h2` is not negotiated; other strategies fall back to HTTP/1.1.

When the URL host is an IPv4 or IPv6 literal, connect directly without issuing a DNS query; other hosts are resolved via RFC 8305 Happy Eyeballs v2: query AAAA and A in parallel, interleave by family, initiate the next connection every 250 ms, and the first success wins while cancelling remaining attempts. A failed or empty query in one family does not block the other.

Redirects follow at most 5 hops by default, supporting 301, 302, 303, 307, and 308. Non-idempotent requests on 303 and 301/302 are converted to `GET` with the body discarded, and fields describing that body are removed; 307/308 preserve the method and replayable body, returning the response as-is when replay is not possible. Relative `Location` values are resolved per RFC 3986; fragment-only references like `#fragment` retain the current path and query; cross-origin redirects strip `authorization`, `cookie`, `proxy-authorization`, and the stale `host` field. When the hop count is exhausted, `ReqError::TooManyRedirect` is returned; setting `with_max_redirect` to 0 disables following and returns the `3xx` response directly.

## File Layout

- `src/client/`: client, builder, request and response, default client, and protocol dispatch. Split by responsibility into `mod.rs` (client core and protocol dispatch), `builder.rs` (client policy and TLS configuration), `h2_pool.rs` (multiplexed connection table and idle cleanup), `request.rs` (request model and builder), `response.rs` (response headers and streaming response body), `conn.rs` (transport and connection lease), `redirect.rs` (redirect replay), and `default.rs` (thread-local default client).
- `src/mid.rs`: `AsyncFn` middleware, `Next`, `pipe`, `Middleware`, and retry, timeout, and header injection.
- `src/auth.rs`: URL parsing and 24-byte inline authority.
- `src/pool/`: idle connection pool with per-site and total limits, plus reclamation hooks; split into `mod.rs` (policy), `inner.rs` (site table and LRU heap), `lease.rs` (pool handle and lease), and `reclaim.rs` (reclamation hooks).
- `src/h1/`: HTTP/1.1 header views, chunked reading, and request encoding, split across `scan.rs`, `head.rs`, `conn.rs`, and `encode.rs`; the generic grammar and read window come from `hio_http1`, and `scan.rs` retains only a thin HTTP/1.1-specific wrapper.
- `src/h2/`: HTTP/2 client multiplexing, bidirectional flow control, stream state machine, and connection entry point, split into `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, and `stream.rs`; frame encoding/decoding and constants come from `hio_h2::frame`.
- `src/error.rs`: unified `ReqError` with transparent forwarding of dependency errors.
- `tests/client.rs`: end-to-end cases for HTTP/1.1, HTTP/2, file upload, redirects, JSON, middleware, default client, and TLS.
- `tests/read_timeout.rs`: Test cases for read idle timeout, slow stream reset, large body truncation, redirect inheritance, and HTTP/2 multiplexed zombie connection eviction.
- `tests/h1.rs`: HTTP/1.1 message-scanning and header-parsing test cases.
- `tests/h2.rs`: HPACK codec, frame state machine, flow control, cancellation, and wakeup regression cases.
- `tests/pool.rs`: connection-pool lease, site-limit, and reclamation test cases.
- `tests/miri_mem.rs`: cancellation, partial-packet retry, hundred-stream cancellation, reclaim-to-zero, and thousand-connection density audit.

## Testing

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

The simulated portion of `tests/miri_mem.rs` runs under Miri with Tree Borrows and strict provenance checks; the real loopback portion establishes one thousand keep-alive connections on Linux and macOS, prints `ktls_cnt`, `user_tls_size`, `rss_delta_kb`, and `kb_per_conn`, and verifies that descriptor count returns to the starting point. When Linux has `ktls` enabled and the kernel `tls` module is loaded, `ktls_cnt` should be 1000 and `user_tls_size` should be 0; otherwise it falls back to userspace TLS with per-connection overhead under 2 KB.

## Performance Benchmark Details

${ ./bench/detail.md }
