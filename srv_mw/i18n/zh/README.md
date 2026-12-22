[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![简体中文](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv) 的通用 HTTP 中间件：可信客户端 IP、CORS、请求体大小限制与请求耗时日志。

中间件只读取请求头、连接对端与请求属性，不认识 RPC 分帧、设备 Cookie 与验证码，因此普通服务端应用与 RPC 内核可以共用同一套层。

## 特性

- `RealIp` 依次从 `CF-Connecting-IP`、`X-Real-IP`、`X-Forwarded-For` 末项解析客户端地址，支持 `ip:port` 与 `[ipv6]:port`。只有显式开启信任时才读取代理头；单值头必须恰好出现一次并整值解析，重复或含逗号即被拒绝。按上述顺序第一个存在的头独占解析，没有候选头或它不可解析时回落到连接对端。需要单独解析头时调用 `RealIp::parse_head`。
- `set_real_ip` 把已解析的 `IpAddr` 写入请求属性，`real_ip_of` / `real_ip_of_attr` 读取并回落到对端。`Ip` 把地址包装成请求值。
- `Cors` 仅在 `OPTIONS` 包含唯一且非空的 `Origin`，并且 `Access-Control-Request-Method` 恰好出现一次且为合法方法名时，以 `204` 应答预检。空值、方法列表或重复字段会让请求进入普通路由。`Cors::new` 默认允许任意来源且不带凭据，响应因此携带 `*` 且没有凭据字段，凭据由 `with_credential(true)` 显式开启，此后通配策略会回显请求来源而不是 `*`。依赖请求来源的策略即使请求不带来源也始终发送 `Vary: Origin`。重复的 `Origin` 会被拒绝：既不参与预检，也不回显。`CorsOrigin` 支持任意来源、回显来源与固定列表。默认请求头只允许 `content-type`，其他头通过 `allow_header` 显式追加。
- `BodyLimit` 在声明长度或已收请求体超过限制时以 `413` 拒绝。
- `TraceLog` 通过 `log` 在 `hio_srv_mw::trace` 目标上输出方法、路径、最终状态码、解析后的客户端地址与耗时，并以结构化 kv 附带响应字节数 `byte` 及非正常流结局 `outcome`。对非流式缓冲响应，`byte` 在中间件返回时取 `Response::body_len`，早于服务端内建压缩及 `CompressLayer::new` / `with_cfg` 在写出阶段的编码；若使用自定义栈 `CompressLayer::with_stack` 并希望计入缓冲响应编码后的长度，应将 `CompressLayer::with_stack` 置于 `TraceLog` 内层。对普通流式与延迟写头响应，日志延后到流结束或中止后发出，耗时、状态码与 `byte` 均按压缩后的实际线上写出字节记录；日志级别按状态码与流结局自动取 `Info`、`Warn`（4xx 或 `aborted`）或 `Error`（5xx 或 `io_err`），目标未开启 `Error` 时不测量耗时。

## 使用

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // 带凭据的来源与验证码头需要显式放行
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // 后注册的层位于外层，RealIp 先解析地址，TraceLog 才能记录真实客户端 IP
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

这些层也可以直接挂到 `hio_srv` 的路由器上。

`Ip` 通过提取器接入 RPC 内核：

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## 接口

- `RealIp`：`new`、`trusted`、`with_trusted`、`parse_head`，实现 `Layer`。
- `set_real_ip`、`real_ip_of`、`real_ip_of_attr`：类型化写入与读取函数；属性键为内部常量，只能存入 `IpAddr`。
- `Ip`：`get`，以及公开的地址字段；实现 `hix::Extract`，业务函数以 `Ext<Ip>` 接收。
- `Cors` 与 `CorsOrigin`：`new`、`with_origin`、`allow_method`、`allow_header`、`with_credential`、`with_max_age`。
- `BodyLimit`：`new`。
- `TraceLog`：`new`；`DurFmt` 提供简洁耗时格式化（`us` / `ms` / `s`）。
