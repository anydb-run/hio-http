# hio_srv

The HTTP server for hio. HTTP/1.1 is provided by default, with HTTP/2 and HTTP/3 available via feature flags.

Request headers are parsed in place within the read window; routes and middleware are composed into generic types at compile time; responses support both one-shot buffering and streaming. Each connection stays pinned to the core that accepted it, so route dispatch requires no cross-core locks or boxed futures.

## Core Features

- Zero-copy request header parsing: field names and values are byte spans within the read window, not copied into `String`; SIMD scanning, RFC 9110 token tables, and chunked decoding come from `hio_http1`, sharing the same security kernel as the client.
- Strict request-smuggling prevention: rejects concurrent `Content-Length` and `Transfer-Encoding`, duplicate length values, obs-fold, and control characters; caps request header size and field count.
- Supports empty request bodies, `Content-Length` bodies, and `Transfer-Encoding: chunked` bodies, all decoded into a uniform `LocalBuf`.
- `H1Conn` can read the request body into a `LocalBuf` or yield it chunk by chunk; the `Router` path collects the complete request body before dispatch, so handler functions always receive the full content.
- Responses support one-shot buffering and chunked streaming; the streaming send handle is `ChunkTx`.
- Response compression is enabled by default (`zstd` > `br` > `gzip`). HTTP/1.1, HTTP/2, and HTTP/3 share the same decision logic; encoders are reused per core; `Vary: Accept-Encoding` is added automatically, strong `ETag`s are weakened, and streaming responses are flushed immediately.
- Request bodies with `Content-Encoding` are decoded by default, subject to dual limits of an 8 MiB window and `SrvCfg::max_body_len`; failures return `415`, `413`, or `400` respectively.
- `StreamBody::deferred` and `ChunkTx::write_head` support deferred flushing of response headers; the synchronous `ChunkTx::release_head` is available for `Drop` guards. Together they enable a write-header barrier at the upper layer.
- When a connection write fails, the channel is closed immediately and `ChunkTx` sends fail right away. `ChunkTx::closed` can be awaited to block on a notification that the write end has closed, enabling upstream tasks to be canceled promptly.
- Register stream-end callbacks via `StreamBody::on_done` and `Response::on_stream_done` to receive the final state, bytes written, and a `StreamOutcome` when the stream completes normally, is aborted by the peer, or encounters a write error. Multiple registrations execute sequentially in a chain.
- The server records connection-level handshakes, header-parsing timeouts, and protocol framing errors under the `hio_srv::conn` log target.
- The generic `Router` supports `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, and `layer`.
- Optional `tls` feature: server-side handshakes via `hio_tls`.
- Optional `h2` feature: an HTTP/2 server with HPACK, multiplexed streams, flow control, `PRIORITY` parsing, `PING`, `RST_STREAM`, and `GOAWAY`.
- Optional `h3` feature: an HTTP/3 server built on `hio_quic`, supporting RFC 9114 frames, RFC 9204 QPACK, dual-stack TCP/UDP listening on the same port, and `Alt-Svc` discovery. When this feature is disabled, no HTTP/3 or QUIC code is compiled.
- TLS connections are dispatched by ALPN; plaintext connections first probe for an h2c connection preface, and HTTP/1.1 requests are handed to the HTTP/1.1 parser without waiting for the preface.
- HTTP/2 streaming responses reuse `ChunkTx` and the deferred-header barrier, with flow-control back-pressure; when the peer resets the stream, the business side is aborted immediately.
- Graceful shutdown via the Ctrl+C/SIGTERM latch provided by `hio_signal::ShutdownFlag` and `watch_ctrl_c`, waiting for in-flight connections to drain within the configured window.

## Usage

The example below corresponds to `examples/hello.rs`.

```rust
use hio::{Runtime, rt::current_net_core, signal::ShutdownFlag};
use hio_srv::{Response, Router, Server};

fn main() -> hio::IoResult<()> {
  let rt = Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { Response::ok("hello") })
      .get("/health", || async { Response::ok("ok") });
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .with_shutdown_flag(ShutdownFlag::new())
      .serve(app)
      .await
  })
}
```

This crate only exposes the explicit, receive-driven `Server::on` and `Server::with_listener`. The implicit, runtime-capturing `bind` and `with_ctrl_c` are provided by the façade [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), avoiding a reverse dependency from the protocol crate to the façade.

## Request Authority

`ctx.head().authority()` returns the request authority and optional port. For example, `CONNECT [::1]:443` returns `[::1]:443` even when a `Host: proxy` header is present.

- HTTP/1 absolute URLs and `CONNECT` prefer the request target. Plain paths and `OPTIONS *` read `Host`. Only `OPTIONS` may use a bare `*` as the request target.
- HTTP/2 and HTTP/3 handle `:authority` when constructing request headers. HTTP/2 `CONNECT` uses `:authority` directly.

## Shared Middleware Objects

Middleware can pass a service on the current core via `ctx.set_shared(Some(Rc::clone(&service)))`. Handlers borrow it through `ctx.shared::<T>()`, which returns `Option<&T>`.

- One object is retained per type; an inner layer can override it or clear it with `ctx.set_shared::<T>(None)`. Same-kind services with different roles can be wrapped as distinct types.
- Cloning the request, calling `without_state` or `into_without_state` all preserve shared objects. Subsequent replacements or clears on a clone affect only that clone.
- `attr` and `attr_li` read only named attributes.

## API

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; the QUIC endpoint and QPACK table parameters for `serve_h3`; connection limits and timeouts are uniformly sourced from `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`; response header list aliases `HeaderLi` and `HeaderPair` share the same inline capacity.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; installed via `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; a route-level compression policy layer that can override the compression configuration for a subtree or attach a static `CodecStack` composed of custom `Codec`s.
- `StreamBody`, `ChunkTx`, and completion callbacks: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`. Before the deferred header is sent, `header`, `set_cookie`, and `set_status` remain callable. At stream end, `StreamDone` and `StreamOutcome` are passed to the callback.
- `Layer` and `Service`: the middleware contract, wrapping the inner service by value.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`, `without_state`, `into_without_state`.
- `SrvCfg`: request header and body limits, persistent connections, per-read timeout, total header budget, drain window, `with_max_stream_limit`, and `with_compress`; `with_head_timeout` sets the `head_timeout` total header budget, constraining TLS handshakes, plaintext HTTP/2 probing, the preface after handshake, and the span from the first header byte to the complete request headers respectively; a single HTTP/3 request header is also subject to the same budget; keep-alive idle waits on established connections remain constrained only by `read_timeout`.
## File Layout

- `src/server.rs`: `Server` binding, listening, graceful shutdown, and protocol dispatch.
- `src/router.rs`, `src/layer.rs`: generic routing, method matching, and middleware layers.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: public types for request context, request body, HTTP version, and so on.
- `src/compress.rs`, `src/compress_layer.rs`: compression decision logic, encoder pools, and route-level policy layers.
- `src/response.rs`, `src/write.rs`: buffered responses, `StreamBody`, `ChunkTx`, and the write-header barrier.
- `src/h1/`: HTTP/1.1 connections and header views; framing grammar, field splitting, and chunked decoding come from `hio_http1`; `scan.rs` retains only the server-side specializations.
- `src/h2/`: HTTP/2 connections and stream tables; `conn/` is split into dispatch, frames, lifecycle, pump, and state.
- `src/h3/`: HTTP/3 header views and write coroutines.

## Compression

The `compress` feature is enabled by default. The server reads all `Accept-Encoding` fields in the order they are received and negotiates one encoding from the preference list `zstd`, `br`, `gzip`. Responses smaller than `min_len`, already encoded, range responses, media types that are already compressed, and responses marked with `no_compress` remain unencoded. As long as a response undergoes content negotiation (not disabled, the preference list is non-empty, it meets `min_len`, and its status and media type are encodable), it will include `Vary: Accept-Encoding` regardless of whether the request declared or matched an encoding supported by the server. Responses smaller than `min_len`, encodable media types, `no_compress`, and `disabled()` do not include this header. When actual compression is applied, strong `ETag`s are weakened.

`CompressLayer` changes the policy for only a given subtree: `CompressCfg::disabled()` disables compression and stops sending `Vary: Accept-Encoding`, while `min_len`, `pref_li`, and encoding parameters override server-side configuration. `with_stack` attaches a custom `CodecStack`; this layer negotiates the corresponding encoding and encodes buffered and streaming responses on its own, weakening strong `ETag`s and marking the response. The write pipeline skips re-compression when it detects existing encoding. If the client does not accept the encoding and the response stays plain, `Vary: Accept-Encoding` is still written. Deferred headers can still have their status and headers modified before release, so custom codecs pass them through untouched: no `Content-Encoding`, no `Vary`, no `ETag` weakening.

Buffered responses are compressed as a whole block; if the compressed result is not smaller, the original content is sent instead. For streaming responses, each received chunk is drained from the channel, flushed through the encoder, and written immediately, so small chunks do not need to wait for the internal block buffer to fill. When the sender of a deferred-header stream has fully closed, the stream is merged into a single block and an exact `Content-Length` is written.

Request bodies with `Content-Encoding` are decoded before entering `Ctx::body()`. Up to two layers are accepted, decoded in reverse order, with a declared window not exceeding 8 MiB and decoded output not exceeding `SrvCfg::max_body_len`. Unknown or over-nested encodings return `415`, over-limit expansion returns `413`, and corrupted frames return `400`; on HTTP/1.1, errors close the connection, while HTTP/2 and HTTP/3 reset only the current stream.

## TLS

After enabling the `tls` feature, pass `hio_tls::TlsAcceptor` to `Server::with_tls`. When disabled, no TLS dependencies are introduced.

## HTTP/2

Enables the `h2` feature. The default build still includes only HTTP/1.1; when disabled, no dependencies are added.

TLS connections are dispatched by ALPN: negotiating `h2` enters an HTTP/2 connection, negotiating `http/1.1` or failing to negotiate a protocol enters HTTP/1.1, and other protocols are closed directly. The server declares the supported protocol list using built-in constants:

```rust
// The rustls server configuration lists the ALPN protocols supported by this service.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Plaintext connections probe the HTTP/2 connection preamble, comparing byte by byte and stopping at the first mismatch; therefore, short HTTP/1.1 requests are handed to the HTTP/1.1 parser without waiting for subsequent bytes. Bytes read during probing are replayed unchanged to that parser.

In an HTTP/2 request, the handler reads `Version::Http2` and continues using the same `Ctx`, `Router`, `Response`, `StreamBody`, and `ChunkTx`. Buffered responses are encoded as one `HEADERS` frame and flow-controlled `DATA` frames; before sending headers, streaming responses honor the delayed header barrier, then split each data block according to the peer frame size and the connection- and stream-level send windows. When the peer sends `RST_STREAM`, the stream is aborted immediately, and the next `ChunkTx::send` on the application side returns `StreamClosed`. `SrvCfg::with_max_stream_limit` sets the advertised concurrent stream limit.

On shutdown, the connection sends a `GOAWAY` carrying the first rejected stream number, rejects new streams, and waits for accepted streams to complete; the connection is closed after the stream table is cleared or the drain window expires.

## HTTP/3

Enabling the `h3` feature integrates QUIC transport and the HTTP/3 protocol stack; when disabled, the build contains no HTTP/3 or QUIC code.

`Server::serve_h3` binds a UDP socket on the same address as the TCP listener and drives both transports concurrently. HTTP/1.1 and HTTP/2 connections use TCP, while QUIC connections use UDP and are converted into HTTP/3 request streams. Both transports share the same `Router`, the same shutdown switch, and the same `Ctx`, `Response`, `StreamBody`, and `ChunkTx`: the handler reads `Version::Http3`, and all other behavior is exactly the same as HTTP/1.1 and HTTP/2. Delayed response headers and streaming response bodies use the same header-write barrier and cancellation semantics.

When any loop ends, `serve_h3` stops the remaining transports and returns the error that caused the termination. Graceful shutdown and QUIC drain completion return `Ok`.

The QUIC TLS configuration must list `hio_h3::ALPN_H3`. After learning the endpoint through `Alt-Svc`, the client connects to the same port over UDP.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` and `Response::with_alt_svc` append `Alt-Svc: h3=":PORT"; ma=86400` to HTTP/1.1, HTTP/2, and HTTP/3 responses. If the response already has an `alt-svc` field, its original value is preserved; when the port is 0, it is ignored. If QUIC is terminated by a reverse proxy, pass the proxy's own port.

When the client sends `STOP_SENDING` for a response stream, the HTTP/3 write coroutine is awakened immediately. The write coroutine discards the response body receiver, and the next `ChunkTx::send` on the application side immediately returns `StreamClosed`; streaming RPC generators do not need to wait for a request that will never complete.

During a hot restart, the QUIC endpoint carries the generation and core number in the DCID issued by the server. The eBPF `SK_REUSEPORT` program sends short-header packets from the old generation back to the socket holding their keys, while new Initial packets follow the current generation. After the shutdown switch is triggered, the old endpoint sends a `GOAWAY` with the first rejected stream number, rejects new requests, continues serving all accepted streams, and exits after the endpoint is drained.
