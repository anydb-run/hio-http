[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![简体中文](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Generic HTTP middleware for [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): trusted client IP, CORS, body limit and request timing.

The middleware reads only the request head, the connected peer and the request attributes. It knows nothing about RPC framing, device cookies or captcha tokens, so a plain server application and an RPC kernel share the same layers.

- [Features](#features)
- [Usage](#usage)
- [Interfaces](#interfaces)

## Features

- `RealIp` resolves the client address from `CF-Connecting-IP`, `X-Real-IP` and the last `X-Forwarded-For` entry, including `ip:port` and `[ipv6]:port`. Proxy headers are trusted only when the layer asks for it; a single-value header must appear exactly once and is parsed whole, so a duplicate or a comma list is rejected. The first header present is the only one parsed, so without the layer, or when that header is missing or unparseable, the connected peer wins. `RealIp::parse_head` exposes header parsing when it is explicitly wanted.
- `set_real_ip` stores a parsed `IpAddr` as the request attribute, and `real_ip_of` / `real_ip_of_attr` read it back, falling back to the peer. `Ip` wraps the address as a request value.
- `Cors` answers a preflight `OPTIONS`, one that carries `Access-Control-Request-Method`, with `204` and advertises the allowed methods and headers; a plain `OPTIONS` reaches the router. `Cors::new` allows any origin without credentials, so responses carry `*` and no credentials field; `with_credential(true)` opts in explicitly, after which a wildcard policy reflects the request origin instead of `*`. A policy that depends on the request origin always sends `Vary: Origin`. A duplicate `Origin` is rejected: it neither answers a preflight nor is echoed. `CorsOrigin` selects any origin, an echoed origin or a fixed list. The default request headers allow only `content-type`; call `allow_header` for anything else.
- `BodyLimit` rejects a request whose declared length or collected body exceeds the limit with `413`.
- `TraceLog` writes method, path, final status, resolved client IP and elapsed time through the `log` crate on the `hio_srv_mw::trace` target, with the response byte count `byte` and any non-normal stream `outcome` as structured key-values. For buffered responses, `byte` records `Response::body_len` as returned by the inner service before built-in response compression or `CompressLayer::new` / `with_cfg` encoding at write time; when using a custom `CompressLayer::with_stack`, place it inside `TraceLog` so `byte` reflects the encoded buffered length. For streaming and deferred-head responses the record is deferred until the stream ends or aborts, so elapsed time, status and `byte` cover the actual wire payload bytes written after compression. The level follows the status and stream outcome: `Info`, `Warn` for 4xx or `aborted`, `Error` for 5xx or `io_err`; when the target does not enable `Error`, nothing is measured.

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
      // A credentialed origin and a captcha header need explicit opt-in.
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Later layers sit outside, so RealIp resolves the IP before TraceLog runs.
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

The layers also mount directly on a `hio_srv` router.

`Ip` composes with the RPC kernel through its extractor:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Interfaces

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; it implements `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: the typed writer and readers. The attribute key is internal, so only an `IpAddr` can be stored.
- `Ip`: `get`, plus the public address field; it implements `hix::Extract`, so a business function takes `Ext<Ip>`.
- `Cors` and `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
