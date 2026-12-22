# hio_srv

hio 的 HTTP 服务端，默认提供 HTTP/1.1，并可通过特性启用 HTTP/2 与 HTTP/3。

请求头在读取窗口内原地解析，路由与中间件在编译期组合成泛型类型，响应支持一次性缓冲与流式推送。每个连接都留在接受它的核上，路由分发无需跨核锁或装箱 future。

## 核心特点

- 零拷贝请求头解析：字段名与值都是读取窗口内的字节跨度，不复制成 `String`；SIMD 扫描、RFC 9110 token 表与 chunked 解码来自 `hio_http1`，与客户端共用同一份安全内核。
- 严格防请求走私：拒绝 `Content-Length` 与 `Transfer-Encoding` 并存、重复长度、obs-fold、控制字符，并限制请求头大小与字段数量。
- 支持空请求体、`Content-Length` 与 `Transfer-Encoding: chunked` 请求体，统一解码为 `LocalBuf`。
- `H1Conn` 可把请求体读入一个 `LocalBuf`，也可逐块产出；`Router` 路径会在分发前收集完整请求体，处理函数拿到的总是完整内容。
- 响应支持一次性缓冲与分块流式推送，流式发送句柄为 `ChunkTx`。
- 默认开启响应压缩（`zstd` > `br` > `gzip`），HTTP/1.1、HTTP/2 与 HTTP/3 共用同一套决策，按核复用编码器，自动补 `Vary: Accept-Encoding`、弱化强 `ETag`，流式响应即时刷出。
- 默认解码带 `Content-Encoding` 的请求体，按 8 MiB 窗口与 `SrvCfg::max_body_len` 双重限额，失败分别返回 `415`、`413` 或 `400`。
- `StreamBody::deferred` 与 `ChunkTx::write_head` 支持延迟刷出响应头，同步的 `ChunkTx::release_head` 供 `Drop` 守卫使用，两者可在上层实现写头屏障。
- 连接写入失败时立即关闭通道，`ChunkTx` 的发送随即报错，`ChunkTx::closed` 可挂起等待写端关闭通知以便及时取消上游任务。
- 通过 `StreamBody::on_done` 与 `Response::on_stream_done` 注册流结束回调，在流正常完成、对端中止或写入错误时接收最终状态、已写入字节数与 `StreamOutcome`；多次注册时按顺序链式执行。
- 服务端通过 `hio_srv::conn` 日志目标记录连接级握手、头解析超时与协议分帧错误。
- 泛型 `Router` 支持 `route`、`get`、`post`、`put`、`delete`、`patch`、`head`、`nest`、`merge` 与 `layer`。
- 可选 `tls` 特性，基于 `hio_tls` 完成服务端握手。
- 可选 `h2` 特性，提供 HTTP/2 服务端：HPACK、多路复用流、流量控制、`PRIORITY` 解析、`PING`、`RST_STREAM` 与 `GOAWAY`。
- 可选 `h3` 特性，基于 `hio_quic` 提供 HTTP/3 服务端：RFC 9114 帧、RFC 9204 QPACK、同端口 TCP 与 UDP 双栈监听，以及 `Alt-Svc` 发现。关闭该特性时不会编译任何 HTTP/3 或 QUIC 代码。
- TLS 连接按 ALPN 分发；明文连接先探测 h2c 连接前言，HTTP/1.1 请求无需等待前言即可交给 HTTP/1.1 解析器。
- HTTP/2 流式响应沿用 `ChunkTx` 与延迟头屏障，带流量控制背压；对端重置流时立即中止业务侧。
- 通过 `hio_signal::ShutdownFlag` 与 `watch_ctrl_c` 提供的 Ctrl+C/SIGTERM 闩锁优雅停机，等待在途连接在排空窗口内结束。

## 使用

以下示例对应 `examples/hello.rs`。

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

本 crate 只提供显式接收驱动的 `Server::on` 与 `Server::with_listener`。隐式取当前运行时的 `bind` 与 `with_ctrl_c` 由门面 [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md) 提供，避免协议包反向依赖门面。

## 请求主机

`ctx.head().authority()` 返回请求主机及可选端口。例如，`CONNECT [::1]:443` 即使带有 `Host: proxy`，也会返回 `[::1]:443`。

- HTTP/1 的绝对 URL 和 `CONNECT` 优先使用请求目标。普通路径和 `OPTIONS *` 读取 `Host`。只有 `OPTIONS` 可以单独使用 `*` 作为请求目标。
- HTTP/2 与 HTTP/3 构造请求头时会处理 `:authority`。HTTP/2 的 `CONNECT` 直接使用 `:authority`。

## 中间件共享对象

中间件可以用 `ctx.set_shared(Some(Rc::clone(&service)))` 传递当前核上的服务。处理函数通过 `ctx.shared::<T>()` 借用它，返回值为 `Option<&T>`。

- 每种类型保留一个对象，内层可以覆盖，或用 `ctx.set_shared::<T>(None)` 清除。用途不同的同类服务可分别包装为独立类型。
- 克隆请求、调用 `without_state` 或 `into_without_state` 都会保留共享对象。后续对副本的替换和清除仅影响该副本。
- `attr` 和 `attr_li` 只读取具名属性。

## 接口

- `Router`：`new`、`with_state`、`route`、`get`、`post`、`put`、`delete`、`patch`、`head`、`nest`、`merge`、`layer`。
- `Server`：`on`、`with_listener`、`cfg`、`with_shutdown_flag`、`with_alt_svc`、`with_tls`、`local_addr`、`serve`、`serve_h3`。
- `H3Cfg`：`new`、`with_qpack`；`serve_h3` 的 QUIC 端点与 QPACK 表参数，连接上限与超时统一取自 `SrvCfg`。
- `Response`：`new`、`ok`、`text`、`from_vec`、`header`、`set_cookie`、`with_alt_svc`、`stream`、`stream_deferred`、`no_compress`、`on_stream_done`；响应头列表别名 `HeaderLi` 与 `HeaderPair` 共用同一内联容量。
- `CompressCfg`：`new`、`disabled`、`with_enabled`、`with_min_len`、`with_pref_li`、`with_stream_batch_max`、`with_req_decompress`、`with_zstd`、`with_br`、`with_gzip`；通过 `SrvCfg::with_compress` 安装。
- `CompressLayer`：`new`、`with_cfg`、`with_stack`；路由级压缩策略层，可覆盖某一子树的压缩配置，也可挂载由自定义 `Codec` 组成的静态 `CodecStack`。
- `StreamBody`、`ChunkTx` 与完成回调：`channel`、`deferred`、`on_done`、`send`、`try_send`、`write_head`、`release_head`、`closed`；延迟发头前仍可调用 `header`、`set_cookie` 与 `set_status`，流结束时向回调传递 `StreamDone` 与 `StreamOutcome`。
- `Layer` 与 `Service`：中间件契约，按值包装内层服务。
- `Ctx`：`peer`、`method`、`path`、`query`、`body`、`header`、`state`、`param`、`attr`、`without_state`、`into_without_state`。
- `SrvCfg` 管理请求大小、并发、超时、长连接、排空窗口与压缩。

## 请求时限与并发

- `with_head_timeout` 限制接收完整请求头的时间。TLS 握手、明文 HTTP/2 探测和握手后的连接前言各自计时。
- `with_read_timeout` 默认允许单次读取等待 30 秒。设为 `None` 只关闭空闲超时。
- `with_body_timeout` 默认给整个请求体 60 秒。收到新数据不会延长时限。超时后 HTTP/1.1 返回 408 并关闭连接，HTTP/2 和 HTTP/3 只重置超时流。大文件上传可单独调高该值。
- `with_max_request` 限制一个服务实例同时处理的请求，默认 4096。TCP 和 QUIC 共用名额，从接收请求头后持续到响应结束或任务取消。超限时 HTTP/1.1 返回 503，HTTP/2 和 HTTP/3 拒绝新流。
- `with_max_stream_limit` 限制每条 HTTP/2 或 HTTP/3 连接的在途请求，默认 128。HTTP/3 还受 QUIC 双向流上限约束。对端重置 HTTP/2 流或停止接收 HTTP/3 响应时，服务取消正在等待的路由任务。任务释放前仍占用名额。

## 文件布局

- `src/server.rs`：`Server` 绑定、监听、优雅停机与协议分派。
- `src/router.rs`、`src/layer.rs`：泛型路由、方法匹配与中间件层。
- `src/ctx.rs`、`src/body.rs`、`src/http.rs`：请求上下文、请求体与 HTTP 版本等公共类型。
- `src/compress.rs`、`src/compress_layer.rs`：压缩决策、编码器池与路由级策略层。
- `src/response.rs`、`src/write.rs`：缓冲响应、`StreamBody`、`ChunkTx` 与写头屏障。
- `src/h1/`：HTTP/1.1 连接与头部视图；分帧文法、字段切分与 chunked 解码来自 `hio_http1`，`scan.rs` 只保留服务端特化。
- `src/h2/`：HTTP/2 连接与流表，`conn/` 按分派、帧、生命周期、泵与状态拆分。
- `src/h3/`：HTTP/3 头部视图与写入协程。

## 压缩

`compress` 特性默认开启。服务端按接收顺序读取全部 `Accept-Encoding` 字段，从偏好列表 `zstd`、`br`、`gzip` 中协商一种编码；小于 `min_len` 的响应、已带编码、范围响应、本身已是压缩格式的媒体类型以及标记 `no_compress` 的响应保持明文。只要响应进入内容协商（未关闭、偏好表非空、达到 `min_len`、状态与媒体类型可编码），无论请求是否声明或命中服务端支持的编码，都带 `Vary: Accept-Encoding`；小于 `min_len`、不可编码媒体类型、`no_compress` 与 `disabled()` 不写该字段。实际压缩时强 `ETag` 会弱化。

`CompressLayer` 只改变某一子树的策略：`CompressCfg::disabled()` 关闭压缩且不再发送 `Vary: Accept-Encoding`，`min_len`、`pref_li` 与编码参数覆盖服务端配置。`with_stack` 挂载自定义 `CodecStack`，由该层协商对应编码并自行编码缓冲与流式响应，同时弱化强 `ETag` 并标记响应，写出管线见到已有编码即跳过，不会二次压缩；客户端不接受该编码而保持明文时，仍写 `Vary: Accept-Encoding`。延迟头在释放前仍可修改状态与头部，因此自定义编码对其原样透传：不写 `Content-Encoding`、不写 `Vary`、不弱化 `ETag`。

缓冲响应整块压缩，压缩后不更小则回退原文。流式响应每收到一块就抽干通道、刷出编码器并立即写出，小分块无需等待内部块缓冲填满；延迟头流在发送端已全部关闭时合并为整块，并写出精确的 `Content-Length`。

带 `Content-Encoding` 的请求体在进入 `Ctx::body()` 前解码。最多接受两层，按逆序解码，声明窗口不超过 8 MiB，解码输出不超过 `SrvCfg::max_body_len`。未知或嵌套过多的编码返回 `415`，超限展开返回 `413`，损坏帧返回 `400`；HTTP/1.1 出错后关闭连接，HTTP/2 与 HTTP/3 只重置当前流。

## TLS

启用 `tls` 特性后，把 `hio_tls::TlsAcceptor` 传给 `Server::with_tls`。未启用时不引入 TLS 依赖。

## HTTP/2

启用 `h2` 特性。默认构建仍只包含 HTTP/1.1，未启用时不增加任何依赖。

TLS 连接按 ALPN 分发：协商 `h2` 进入 HTTP/2 连接，协商 `http/1.1` 或未协商协议进入 HTTP/1.1，其他协议直接关闭。服务端用内置常量声明支持的协议列表：

```rust
// rustls 服务端配置列出本服务支持的 ALPN 协议。
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

明文连接会探测 HTTP/2 连接前言，逐字节比较并在首个不匹配处停止，因此短小的 HTTP/1.1 请求无需等待后续字节即交给 HTTP/1.1 解析器；探测期间读到的字节会原样回放给该解析器。

处理函数在 HTTP/2 请求中读到 `Version::Http2`，继续使用同一套 `Ctx`、`Router`、`Response`、`StreamBody` 与 `ChunkTx`。缓冲响应编码为一个 `HEADERS` 帧与受流控约束的 `DATA` 帧；流式响应在发头前遵守延迟头屏障，随后按对端帧大小与连接、流两级发送窗口切分每个数据块，对端发送 `RST_STREAM` 时立即中止该流，业务侧下一次 `ChunkTx::send` 返回 `StreamClosed`。`SrvCfg::with_max_stream_limit` 设置对外公布的并发流上限。

停机时连接发送携带首个拒绝流号的 `GOAWAY`，拒绝新流，等待已接受流完成；流表清空或排空窗口到期后关闭连接。

## HTTP/3

启用 `h3` 特性即可接入 QUIC 传输与 HTTP/3 协议栈；不启用时构建中不包含任何 HTTP/3 或 QUIC 代码。

`Server::serve_h3` 在与 TCP 监听相同地址上绑定 UDP 套接字，并同时驱动两种传输。HTTP/1.1 与 HTTP/2 连接走 TCP，QUIC 连接走 UDP，并转换为 HTTP/3 请求流。两种传输共享同一个 `Router`、同一个停机开关，以及同一套 `Ctx`、`Response`、`StreamBody` 与 `ChunkTx`：处理函数读到 `Version::Http3`，其余行为与 HTTP/1.1、HTTP/2 完全一致。延迟响应头与流式响应体沿用相同的写头屏障与取消语义。

任一循环结束时，`serve_h3` 会停止其余传输并返回导致结束的错误。正常停机与 QUIC 排空完成返回 `Ok`。

QUIC 的 TLS 配置必须列出 `hio_h3::ALPN_H3`。客户端通过 `Alt-Svc` 得知端点后，用 UDP 连接同一端口。

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` 与 `Response::with_alt_svc` 会为 HTTP/1.1、HTTP/2 与 HTTP/3 响应追加 `Alt-Svc: h3=":PORT"; ma=86400`。响应已带 `alt-svc` 字段时保持原值，端口为 0 时忽略。若由反向代理终止 QUIC，传入代理自己的端口即可。

客户端对响应流发送 `STOP_SENDING` 时，HTTP/3 写入协程立即被唤醒。写入协程丢弃响应体接收端，业务侧下一次 `ChunkTx::send` 随即返回 `StreamClosed`，流式 RPC 生成器无需等待一个永远不会完成的请求。

热重启期间，QUIC 端点在服务端下发的 DCID 中携带世代与核编号。eBPF `SK_REUSEPORT` 程序把旧世代的短头数据包送回持有其密钥的套接字，新 Initial 包则跟随当前世代。停机开关触发后，旧端点以首个拒绝流号发送 `GOAWAY`，拒绝新请求，继续服务所有已接受的流，待端点排空后退出。
