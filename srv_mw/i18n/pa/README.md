[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ਅੰਗਰੇਜ਼ੀ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![ਸਰਲ ਚੀਨੀ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv) ਦਾ ਯੂਨੀਵਰਸਲ HTTP ਮਿਡਲਵੇਅਰ: ਭਰੋਸੇਯੋਗ ਕਲਾਇੰਟ IP, CORS, ਰਿਕਵੈਸਟ ਬਾਡੀ ਆਕਾਰ ਦੀ ਸੀਮਾ ਅਤੇ ਰਿਕਵੈਸਟ ਦੇ ਨਿਭਣ ਸਮੇਂ ਦੀ ਲੌਗਿੰਗ।

ਮਿਡਲਵੇਅਰ ਸਿਰਫ਼ ਰਿਕਵੇਸਟ ਹੈਡਰ, ਕਨੈਕਸ਼ਨ ਦੇ ਦੂਜੇ ਪਾਸੇ ਅਤੇ ਰਿਕਵੇਸਟ ਐਟ੍ਰਿਬਿਊਟ ਪੜ੍ਹਦਾ ਹੈ; ਇਹ RPC ਫ੍ਰੇਮਿੰਗ, ਡਿਵਾਈਸ Cookie ਅਤੇ ਕੈਪਚਾ ਨੂੰ ਨਹੀਂ ਜਾਣਦਾ, ਇਸ ਲਈ ਸਾਧਾਰਣ ਸਰਵਰ ਐਪਲੀਕੇਸ਼ਨਾਂ ਅਤੇ RPC ਕਰਨਲ ਇੱਕੋ ਲੇਅਰ ਸੈੱਟ ਸਾਂਝਾ ਕਰ ਸਕਦੇ ਹਨ।

## ਵਿਸ਼ੇਸ਼ਤਾਵਾਂ

- `RealIp` ਕ੍ਰਮਵਾਰ `CF-Connecting-IP`, `X-Real-IP`, `X-Forwarded-For` ਦੇ ਅੰਤਿਮ ਆਈਟਮ ਤੋਂ ਕਲਾਇੰਟ ਪਤਾ ਦਾ ਵਿਸ਼ਲੇਸ਼ਣ ਕਰਦਾ ਹੈ, `ip:port` ਅਤੇ `[ipv6]:port` ਦਾ ਸਮਰਥਨ ਕਰਦਾ ਹੈ। ਪ੍ਰਾਕਸੀ ਹੈਡਰ ਸਿਰਫ਼ ਜਦੋਂ ਭਰੋਸਾ ਸਪਸ਼ਟ ਤੌਰ 'ਤੇ ਚਾਲੂ ਕੀਤਾ ਗਿਆ ਹੋਵੇ, ਉਦੋਂ ਹੀ ਪੜ੍ਹੇ ਜਾਂਦੇ ਹਨ; ਇਕ-ਮੁੱਲ ਹੈਡਰ ਬਿਲਕੁਲ ਇੱਕ ਵਾਰ ਪ੍ਰਗਟਾਉਣਾ ਅਤੇ ਪੂਰੇ ਮੁੱਲ ਵਜੋਂ ਵਿਸ਼ਲੇਸ਼ਿਤ ਹੋਣਾ ਲਾਜ਼ਮੀ ਹੈ, ਦੁਹਰਾਵਟ ਜਾਂ ਕੋਮਾ ਹੋਣ 'ਤੇ ਰੱਦ ਕੀਤਾ ਜਾਂਦਾ ਹੈ। ਉਪਰੋਕਤ ਕ੍ਰਮ ਵਿੱਚ ਪਹਿਲਾ ਮੌਜੂਦ ਹੈਡਰ ਵਿਸ਼ਲੇਸ਼ਣ ਲਈ ਸਮੇਲ ਜ਼ਿੰਮੇਵਾਰ ਹੁੰਦਾ ਹੈ; ਕੋਈ ਉਮੀਦਵਾਰ ਹੈਡਰ ਨਾ ਹੋਣ ਜਾਂ ਉਸ ਦਾ ਵਿਸ਼ਲੇਸ਼ਣ ਨਾ ਹੋਣ 'ਤੇ ਕਨੈਕਸ਼ਨ ਦੇ ਦੂਜੇ ਪਾਸੇ 'ਤੇ ਵਾਪਸ ਆ ਜਾਂਦਾ ਹੈ। ਹੈਡਰ ਨੂੰ ਵੱਖਰੇ ਤੌਰ 'ਤੇ ਵਿਸ਼ਲੇਸ਼ਣ ਕਰਨ ਦੀ ਲੋੜ ਹੋਣ 'ਤੇ `RealIp::parse_head` ਕਾਲ ਕਰੋ।
- `set_real_ip` ਪਹਿਲਾਂ ਤੋਂ ਵਿਆਖਤ `IpAddr` ਨੂੰ ਰਿਕਵੈਸਟ ਅਟਰਿਬਿਊਟ ਵਿੱਚ ਲਿਖਦੀ ਹੈ, `real_ip_of` / `real_ip_of_attr` ਇਹਨਾਂ ਨੂੰ ਪੜ੍ਹਦੇ ਅਤੇ ਪੀਅਰ ਤੱਕ ਵਾਪਸੀ ਕਰਦੇ ਹਨ। `Ip` ਪਤੇ ਨੂੰ ਰਿਕਵੈਸਟ ਮੁੱਲ ਵਜੋਂ ਟਿਕੋਵਰ ਕਰਦਾ ਹੈ।
- `Cors` `Access-Control-Request-Method` ਵਾਲੇ ਪ੍ਰੀ-ਚੈੱਕ `OPTIONS` ਨੂੰ `204` ਨਾਲ ਜਵਾਬ ਦਿੰਦੀ ਹੈ ਅਤੇ ਇਜ਼ਾਜ਼ ਕੀਤੇ ਵਿਧੀਆਂ ਅਤੇ ਰਿਕਵੈਸਟ ਹੈੱਡਰ ਪ੍ਰਕਾਸ਼ਿਤ ਕਰਦੀ ਹੈ, ਸਾਧਾਰਣ `OPTIONS` ਨਿਯਮ ਅਨੁਸਾਰ ਰੂਟਿੰਗ ਵਿੱਚ ਦਾਖਲ ਹੁੰਦਾ ਹੈ; `Cors::new` ਡਿਫੌਲਟ ਤੌਰ 'ਤੇ ਕਿਸੇ ਵੀ ਆਰਿਭ ਦਾ ਆਸਰਾ ਨਹੀਂ ਅਤੇ ਕ੍ਰੈਡੈਂਸ਼ੀਅਲ ਤੋਂ ਬਿਨਾਂ, ਜਵਾਬ ਇਸ ਲਈ `*` ਲਿਾਂਦਾ ਹੈ ਅਤੇ ਕੋਈ ਕ੍ਰੈਡੈਂਸ਼ੀਅਲ ਫੀਲਡ ਨਹੀਂ, ਕ੍ਰੈਡੈਂਸ਼ੀਅਲ `with_credential(true)` ਨਾਲ ਸਪਸ਼ਟ ਤੌਰ 'ਤੇ ਚਾਲੂ ਕੀਤਾ ਜਾਂਦਾ ਹੈ, ਇਸਦੇ ਬਾਅਦ ਵਿਆਪਕ ਨੀਤੀ ਰਿਕਵੈਸਟ ਆਰਿਭ ਦੁਹਰਾਉਂਦੀ ਹੈ `*` ਦੀ ਬਜਾਏ। ਰਿਕਵੈਸਟ ਆਰਿਭ ਉੱਤੇ ਨਿਰਭਰ ਨੀਤੀਆਂ ਚਾਹੇ ਰਿਕਵੈਸਟ ਵਿੱਚ ਆਰਿਭ ਨਾ ਹੋਵੇ, ਹਮੇਸ਼ਾ `Vary: Origin` ਭੇਜਦੀਆਂ ਹਨ। ਦੁਹਰਾਏ ਹੋਏ `Origin` ਨੂੰ ਨਕਾਰਿਆ ਜਾਂਦਾ ਹੈ: ਨਾ ਕਿ ਪ੍ਰੀ-ਚੈੱਕ ਵਿੱਚ ਸ਼ਾਮਲ, ਨਾ ਕਿ ਦੁਹਰਾਇਆ ਜਾਂਦਾ ਹੈ। `CorsOrigin` ਕਿਸੇ ਵੀ ਆਰਿਭ, ਦੁਹਰਾਏ ਆਰਿਭ ਅਤੇ ਸਥਿਰ ਸੂਚੀ ਦਾ ਸਮਰਥਨ ਕਰਦੀ ਹੈ। ਡਿਫੌਲਟ ਰਿਕਵੈਸਟ ਹੈੱਡਰ ਸਿਰਫ਼ `content-type` ਇਜ਼ਾਜ਼ ਕਰਦੇ ਹਨ, ਬਾਕੀ ਹੈੱਡਰ `allow_header` ਰਾਹੀਂ ਸਪਸ਼ਟ ਤੌਰ 'ਤੇ ਜੋੜੇ ਜਾਂਦੇ ਹਨ।
- `BodyLimit` ਘੋਸ਼ਿਤ ਲੰਬਾਈ ਜਾਂ ਪ੍ਰਾਪਤ ਰਿਕਵੈਸਟ ਬਾਡੀ ਸੀਮਾ ਤੋਂ ਪਾਰ ਜਾਣ 'ਤੇ `413` ਨਾਲ ਨਕਾਰ ਦਿੰਦੀ ਹੈ।
- `TraceLog` `log` ਰਾਹੀਂ `hio_srv_mw::trace` ਟਾਰਗੇਟ ਉੱਤੇ ਮੈਥਡ, ਪਾਥ, ਅੰਤਿਮ ਸਟੇਟਸ ਕੋਡ, ਵਿਸ਼ਲੇਸ਼ਿਤ ਕਲਾਇੰਟ ਐਡਰੈੱਸ ਅਤੇ ਨਿਭਣ ਸਮਾਂ ਆਉਟਪੁੱਟ ਕਰਦਾ ਹੈ, ਅਤੇ ਸੰਰਚਿਤ kv ਵਿੱਚ ਰਿਸਪਾਂਸ ਬਾਈਟਾਂ ਦੀ ਗਿਣਤੀ `byte` ਤੇ ਅਸਧਾਰਣ ਸਟ੍ਰੀਮ ਅੰਤ `outcome` ਵੀ ਸ਼ਾਮਲ ਕਰਦਾ ਹੈ। ਗੈਰ-ਸਟ੍ਰੀਮਿੰਗ ਬਫ਼ਰਡ ਰਿਸਪਾਂਸਾਂ ਲਈ, ਮਿਡਲਵੇਅਰ ਦੇ ਵਾਪਸ ਆਉਣ ਵੇਲੇ `byte` ਦਾ ਮੁੱਲ `Response::body_len` ਤੋਂ ਲਿਆ ਜਾਂਦਾ ਹੈ; ਇਹ ਸਰਵਰ ਦੇ ਅੰਦਰੂਨੀ ਕੰਪ੍ਰੈਸ਼ਨ ਅਤੇ ਲਿਖਣ ਦੇ ਪੜਾਅ ਵਿੱਚ `CompressLayer::new` / `with_cfg` ਦੁਆਰਾ ਕੀਤੇ ਕੋਡਿੰਗ ਤੋਂ ਪਹਿਲਾਂ ਦਾ ਮੁੱਲ ਹੁੰਦਾ ਹੈ; ਜੇ ਕਸਟਮ ਸਟੈਕ `CompressLayer::with_stack` ਦੀ ਵਰਤੋਂ ਕਰਦੇ ਹੋ ਅਤੇ ਬਫ਼ਰਡ ਰਿਸਪਾਂਸ ਦੇ ਕੋਡਿੰਗ-ਪਿੱਛੋਂ ਦੇ ਆਕਾਰ ਨੂੰ ਵੀ ਗਿਣਨਾ ਚਾਹੁੰਦੇ ਹੋ, ਤਾਂ `CompressLayer::with_stack` ਨੂੰ `TraceLog` ਦੇ ਅੰਦਰੂਨੀ ਪੱਧਰ ਉੱਤੇ ਰੱਖੋ। ਆਮ ਸਟ੍ਰੀਮਿੰਗ ਅਤੇ ਦੇਰੀ ਨਾਲ ਹੈਡਰ ਲਿਖਣ ਵਾਲੇ ਰਿਸਪਾਂਸਾਂ ਲਈ, ਲੌਗ ਸਟ੍ਰੀਮ ਦੇ ਅੰਤ ਜਾਂ ਰੱਦ ਹੋਣ ਤੋਂ ਬਾਅਦ ਜਾਰੀ ਕੀਤਾ ਜਾਂਦਾ ਹੈ; ਨਿਭਣ ਸਮਾਂ, ਸਟੇਟਸ ਕੋਡ ਅਤੇ `byte` ਸਾਰੇ ਕੰਪ੍ਰੈੱਸ ਹੋਏ ਅਸਲ ਲਾਈਨ-ਆਉਟ ਬਾਈਟਾਂ ਦੇ ਅਨੁਸਾਰ ਰਿਕਾਰਡ ਹੁੰਦੇ ਹਨ। ਲੌਗ ਲੈਵਲ ਸਟੇਟਸ ਕੋਡ ਅਤੇ ਸਟ੍ਰੀਮ ਅੰਤ ਦੇ ਆਧਾਰ ਉੱਤੇ ਆਪਣੇ ਆਪ `Info`, `Warn` (4xx ਜਾਂ `aborted`) ਜਾਂ `Error` (5xx ਜਾਂ `io_err`) ਵਿੱਚ ਤੈਅ ਹੁੰਦਾ ਹੈ; ਟਾਰਗੇਟ ਉੱਤੇ `Error` ਲੈਵਲ ਚਾਲੂ ਨਾ ਹੋਵੇ ਤਾਂ ਨਿਭਣ ਸਮਾਂ ਮਾਪਿਆ ਨਹੀਂ ਜਾਂਦਾ।

## ਵਰਤੋਂ

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // ਕ੍ਰੈਡੈਂਸ਼ੀਅਲ ਵਾਲੇ ਆਰਿਭ ਅਤੇ ਕੈਪਚਾ ਹੈੱਡਰ ਲਈ ਸਪਸ਼ਟ ਤੌਰ 'ਤੇ ਇਜ਼ਾਜ਼ਤ ਦੀ ਲੋੜ ਹੈ
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // ਬਾਅਦ ਵਿੱਚ ਰਜਿਸਟਰ ਕੀਤੀਆਂ ਲੇਅਰਾਂ ਬਾਹਰੀ ਪੱਧਰ ਉੱਤੇ ਹੁੰਦੀਆਂ ਹਨ, RealIp ਪਹਿਲਾਂ ਐਡਰੈੱਸ ਵਿਸ਼ਲੇਸ਼ਣ ਕਰਦਾ ਹੈ, ਤਾਂ ਹੀ TraceLog ਅਸਲ ਕਲਾਇੰਟ IP ਰਿਕਾਰਡ ਕਰ ਸਕਦਾ ਹੈ
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

ਇਹਨਾਂ ਲੇਅਰਾਂ ਨੂੰ ਸਿੱਧਾ `hio_srv` ਦੇ ਰਾਊਟਰ 'ਤੇ ਲਗਾਇਆ ਜਾ ਸਕਦਾ ਹੈ।

`Ip` ਐਕਸਟਰੈਕਟਰ ਰਾਹੀਂ RPC ਕੋਰ ਨਾਲ ਜੁੜਦਾ ਹੈ:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## ਇੰਟਰਫੇਸ

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`, `Layer` ਲਾਗੂ ਕਰਦਾ ਹੈ।
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: ਟਾਈਪਿਡ ਲਿਖਣ ਅਤੇ ਪੜ੍ਹਨ ਵਾਲੇ ਫੰਕਸ਼ਨ; ਅਟਰਿਬਿਊਟ ਕੀ ਅੰਦਰੂਨੀ ਕੰਸਟੈਂਟ ਹੈ, ਸਿਰਫ਼ `IpAddr` ਸਟੋਰ ਕੀਤਾ ਜਾ ਸਕਦਾ ਹੈ।
- `Ip`: `get`, ਅਤੇ ਜਨਤਕ ਐਡਰੈੱਸ ਫੀਲਡ; `hix::Extract` ਦੀ ਲਾਗੂਬੰਦੀ ਕਰਦਾ ਹੈ, ਬਿਜ਼ਨਸ ਫੰਕਸ਼ਨ ਇਸਨੂੰ `Ext<Ip>` ਰਾਹੀਂ ਪ੍ਰਾਪਤ ਕਰਦੇ ਹਨ।
- `Cors` ਅਤੇ `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
