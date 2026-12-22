[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Simplified Chinese](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

General-purpose HTTP middleware for [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): trusted client IP, CORS, request body size limits, and request latency logging.

The middleware only reads request headers, the connection peer, and request attributes. It is unaware of RPC frame segmentation, device cookies, and verification codes, so regular server-side applications and the RPC kernel can share the same layer stack.

## Features

- `RealIp` parses the client address in sequence from `CF-Connecting-IP`, `X-Real-IP`, and the last entry in `X-Forwarded-For`, supporting `ip:port` and `[ipv6]:port`. Proxy headers are read only when trust is explicitly enabled; a single-value header must appear exactly once and be parsed as a whole value—duplicates or commas cause rejection. The first existing header in the above order is exclusively used for parsing; if no candidate headers exist or the applicable one is unparseable, it falls back to the connection peer. Call `RealIp::parse_head` when a header needs to be parsed in isolation.
- `set_real_ip` writes the parsed `IpAddr` into the request attributes, while `real_ip_of` / `real_ip_of_attr` read it and fall back to the peer. `Ip` wraps the address into a request value.
- `Cors` responds to a preflight with `204` only when the `OPTIONS` request contains a single, non-empty `Origin`, and `Access-Control-Request-Method` appears exactly once with a valid method name. Empty values, method lists, or duplicate fields cause the request to fall through to normal routing. `Cors::new` allows any origin by default and does not include credentials, so the response carries `*` and no credential fields. Credentials are explicitly enabled with `with_credential(true)`, after which the wildcard policy echoes the request's origin instead of `*`. Policies that depend on the request origin always send `Vary: Origin`, even when the request has no origin. Duplicate `Origin` headers are rejected: they are neither included in the preflight nor echoed back. `CorsOrigin` supports any origin, echoing the origin, and a fixed list. By default, only the `content-type` header is allowed; other headers must be explicitly added with `allow_header`.
- `BodyLimit` rejects requests with `413` when the declared length or the received body exceeds the limit.
- `TraceLog` emits, via `log`, to the `hio_srv_mw::trace` target the method, path, final status code, resolved client address, and elapsed time, with structured kv fields for response byte count `byte` and abnormal stream outcome `outcome`. For non-streaming buffered responses, `byte` is read from `Response::body_len` at middleware return, ahead of the server's built-in compression and `CompressLayer::new` / `with_cfg` encoding at the write-out stage; if you use the custom-stack `CompressLayer::with_stack` and want to account for the post-encoding length of buffered responses, place `CompressLayer::with_stack` on the inner side of `TraceLog`. For ordinary streaming and late-header-write responses, the log is deferred until the stream ends or is aborted; duration, status code, and `byte` are all recorded as the actual on-the-wire bytes after compression. The log level is automatically set to `Info`, `Warn` (4xx or `aborted`), or `Error` (5xx or `io_err`) based on status code and stream outcome; when the target has not enabled `Error`, duration is not measured.

## Usage

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Origins with credentials and verification code headers must be explicitly allowed
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Layers registered later sit on the outside; RealIp resolves the address first so TraceLog can record the actual client IP.
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

These layers can also be mounted directly on the `hio_srv` router.

`Ip` hooks into the RPC kernel via an extractor:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Interfaces

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; implements `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: typed write and read functions; the attribute key is an internal constant and can only hold an `IpAddr`.
- `Ip`: `get`, and public address fields; implements `hix::Extract`, so business functions receive it as `Ext<Ip>`.
- `Cors` and `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`; `DurFmt` provides concise duration formatting (`us` / `ms` / `s`).
