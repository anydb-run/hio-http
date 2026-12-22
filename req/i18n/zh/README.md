# hio_req

hio 的线程局部 HTTP 客户端。

它把 URL 与连接池、HTTP/1.1 报文、HTTP/2 多路复用、HPACK、DNS、TLS 与 JSON 放在同一层，但每个部件彼此独立：每条连接只属于一个核，状态由 `Rc`、`RefCell`、`Cell` 管理，热路径没有锁和原子操作。

上层可以像常见客户端一样写 `get`、`post` 与 `.await`，底层仍然复用单核连接池和多路复用连接；中间件用 Rust 2024 的 `AsyncFn` 组合，整条链在编译期单态化，不产生 `Box<dyn ...>`。

## 性能评测

${ ./bench.md }

## 核心特点

- 单核无锁：连接池、流表、流量窗口都按线程所有权建模，不跨核共享。
- 连接复用：HTTP/1.1 空闲连接按站点回收，`keep-alive` 响应排空后自动回池；HTTP/2 连接按站点常驻并复用。
- 协议自动协商：TLS 按 `AlpnPolicy` 提供 `h2` 与 `http/1.1`，握手后按 `alpn_protocol` 选择多路复用或报文连接；明文可直接使用 HTTP/2 前知识。
- 零拷贝上传：`.body_file(file, offset, len)` 在明文或内核卸载的连接上走 `send_file`；用户态 TLS 上自动退回加密读写，绝不绕过记录保护。
- 零拷贝接收：HTTP/2 的 `chunk_managed` 直接返回池化帧块；HTTP/1.1 从连接读窗口复制一份后立即归还窗口。
- 单态化中间件：`AsyncFn`、`Next`、`pipe` 与 `Middleware` 组成零装箱管道，重试、超时与认证头都在编译期内联。
- 严格报文防护：冲突的 `Content-Length`、`Transfer-Encoding` 与 `Content-Length` 并存、obs-fold 等请求走私风险都会被拒绝。
- 可选 JSON：只在启用 `json` 特性时引入 `sonic-rs`，默认构建没有 JSON 依赖。
- 默认内容协商与流式解压：调用方未显式声明 `accept-encoding` 且未使用 `Range`/`HEAD` 时自动发送 `zstd, br, gzip`，响应体在 `chunk_managed`、`into_buf` 与 `json` 中增量解码；`auto_decompress(false)` 保留原始压缩字节，解压失败会毒化连接而不回池。`compress` 特性默认开启。

## 使用与接口

以下示例对应 `examples/req_basic.rs`，在确定性模拟后端上启动保活服务端，依次演示重试中间件、认证头中间件、线程局部 `get`/`post` 与 `into_buf`。

```rust
//! 在确定性模拟后端上运行的 HTTP/1.1 演示。
//!
//! 程序先在进程内启动保活服务端，故意截断第一个响应让重试中间件有活可干，
//! 然后分别通过带类型的客户端和线程局部便捷函数发送请求。
//! 全程不触碰真实套接字，因此在任何平台都能立即跑完。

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

/// 演示服务端单次读取的最大字节数。
const READ_CHUNK: usize = 4096;

/// 连接正常后服务端返回的响应体。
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

    // 第一个请求遇到被截断的响应，重试中间件另开一条连接后成功。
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

    // 头部中间件向普通请求注入一个字段。
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // 便捷路径使用线程局部默认客户端。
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

    // 中间件构造函数只是普通值；这一行只演示不持有客户端也能构造头部辅助值。
    let _mid = header_mid("x-example", "value");
  });
}

/// 继续读取更多字节写入 `buf`，输入结束时返回 `false`。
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

/// 读取一个请求头并返回其长度。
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

/// 服务保活请求；第一个响应故意截断。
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

## 特性门控

默认不启用任何可选依赖。

- `json`：启用 `sonic-rs` 编解码，增加 `.json_body()`、`Response::json()` 与 `DefaultResponse::json()`。
- `tls`：启用 `hio_tls`、`rustls` 与 `webpki-roots`，增加 HTTPS、内置 Mozilla 根证书、ALPN 协商、`ClientBuilder::with_tls_cfg` 与 `with_root_cert`。

kTLS 没有独立的 `hio_req` 特性：它由依赖图里的 `hio_tls/ktls` 决定。`Client::ktls_conn_cnt()` 与 `user_tls_size()` 报告空闲连接的卸载情况。

在 `Cargo.toml` 的依赖项里按需打开，例如同时启用 JSON 与 TLS：`features = ["json", "tls"]`。

## 客户端

`ClientBuilder::new(driver)` 接收一个驱动，构建后得到可克隆的 `Client`。克隆只增加一次引用计数，所有句柄共享连接池、解析器与 TLS 配置。

`Client<D, C = SystemClock>` 与 `ClientBuilder<D, C = SystemClock>` 的时钟是泛型参数，默认使用系统时钟。

常用配置：

- `with_timeout(Duration)`：整次请求的默认期限，`.timeout()` 可按请求覆盖。
- `with_read_timeout(Duration)`：单次读取空闲超时，默认 `None`；覆盖 TLS 握手、响应头与响应体分块接收，每次收到数据自动重置，HTTP/2 静默死链自动关闭驱逐，`.read_timeout()` 可按请求覆盖。
- `with_pool_cfg(PoolCfg)`：每个站点与全局的空闲连接上限、空闲存活时间。
- `with_alpn(AlpnPolicy)`：`Http1Only`、`Auto` 或 `H2PriorKnowledge`。
- `with_max_redirect(u32)`：默认 5；设为 0 时不跟随重定向。
- `with_resolver(Resolver)`：替换默认 DNS 解析器（默认通过 `load_system_cfg` 加载系统 DNS 配置）。
- `with_clock<C2: Clock + 'static>(Rc<C2>)`：替换空闲时间戳使用的时钟，并把构建器的时钟参数改为 `C2`；确定测试里传入模拟驱动。
- `with_tls_cfg(ClientConfig)`：使用调用方构建的完整 rustls 配置（替换内置根证书）；构建时仍会覆盖 `alpn_protocols` 并开启流量密钥提取。
- `with_root_cert(der)`：在内置 Mozilla 根证书（`webpki-roots`）之上追加一个 DER 信任锚。

默认启用内置 Mozilla 根证书（`webpki-roots`），直接请求常见 HTTPS 站点无需额外配置；如需自签或私有 CA，可调用 `.with_root_cert(der)` 追加信任锚，或通过 `.with_tls_cfg(cfg)` 完全自定义配置。

```rust
// 直接使用内置根证书访问公网 HTTPS；私有 CA 可再调用 .with_root_cert(der) 追加信任锚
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

`Client` 提供 `get`、`post`、`put`、`delete`、`head`、`patch`、`options` 与 `request(method, url)`。`RequestBuilder<'a, D, C>` 的方法都是链式的，URL 与字段使用 `Cow` 借用调用方输入：

- `header(name, value)`：追加字段，名称统一转为小写；名称与值可借用 `&str`，字段不超过 8 个时内联存放。
- `body_buf(impl IoBuf)`：复制可见前缀为内存体。
- `body_local(LocalBuf)`：直接移交内存体，不再复制。
- `body_file(file, offset, len)`：以文件区间作为请求体。
- `timeout(Duration)`：覆盖本次请求期限。
- `read_timeout(Duration)`：覆盖本次请求的读取空闲超时。
- `json_body(&T)`：序列化为 JSON 体并设置内容类型。
- `send()`：走默认管道发送。
- `send_with(mid)`：在 `Client::execute` 外面再包一层中间件。
- `into_request()`：只解析 URL 并返回 `Request`，便于自定义服务组合。

`Response` 暴露：

- `status()`：`StatusCode`，可读 `as_u16()` 与 `reason()`，并用 `is_success()` / `is_bodyless()` 判定类别。
- `header(name)`：按名称查找第一个字段，大小写不敏感。
- `header_li()`：返回按线序遍历全部字段的零分配迭代器。
- `chunk_managed()`：返回下一个 `LocalBuf` 分片，结束时返回 `None`。
- `into_buf()`：把剩余响应体聚合到一个 `LocalBuf`。默认客户端响应已持有完整响应体，其 `into_buf()` 同步返回缓冲区，不再包裹 `Result`。
- `json::<T>()`：把剩余响应体解码为 JSON。
- `read_timeout()` / `set_read_timeout(Option<Duration>)`：读取或动态调整后续响应体接收的空闲超时。

请求体、方法与状态码类型分别是 `Body`、`Method`、`StatusCode` 与 `HeaderPair`；`Method` 与 `StatusCode` 来自 `hio_http_base::vocab`，与服务端共用一份。扩展方法用 `custom_method(name)` 按 RFC 9110 的 token 语法校验，返回方法变体与原始 token；构建器的 `method(name)` 直接替换方法。

## 中间件

中间件基于 `AsyncFn`：服务是任意 `AsyncFn(Request) -> Result<Response>`，中间件是 `AsyncFn(Request, Next<&S>) -> Result<Response>`。`pipe` 组合两者，`Middleware` 把组合结果继续包装，整条链没有动态分发。

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

需要保存配置的中间件用 `Mid` 实现：它的 `run` 方法把内部服务作为泛型参数，因此辅助函数不必命名具体服务类型，仍然完全单态化。

- `retry_mid(RetryCfg)`：只重试幂等方法；默认重试两次。`RetryCfg` 支持 `with_max_retry`、`with_delay` 与 `with_backoff`，内置判定覆盖 `UnexpectedEof`、连接重置、断管与超时。响应体不可重放的请求（如打开的文件）不会重试。
- `timeout_mid(Duration)`：单次尝试的期限，超时返回 `ReqError::Timeout`。
- `header_mid(name, value)`：缺少该字段时注入。
- `bearer_auth_mid(token)`：注入 `authorization: Bearer <token>`。

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` 接入原始 `AsyncFn` 中间件，`Middleware::with_mid` 接入 `Mid` 构造函数，两者可以交替链式组合。

## 线程局部默认客户端

`install_default_client(client)` 把一个具体客户端安装到当前线程，`clear_default_client()` 清除。之后可以直接调用自由函数，不必显式持有客户端：

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

自由函数包括 `get`、`post`、`put`、`delete`、`head`、`patch`、`options` 与 `request(method, url)`，返回 `DefaultRequestBuilder`，发送后得到 `DefaultResponse`。默认槽位用 `thread_local! { LazyCell<RefCell<Option<...>>> }` 保存，未使用时不分配。

这条便捷路径需要擦除具体驱动类型，因此每次调用装箱一个本地 future；带类型的 `Client` 与整个中间件管道保持零装箱。未安装客户端时发送返回 `ReqError::NoDefaultClient`。

## 连接复用与协议协商

HTTP/1.1 连接按站点放入 `ConnPool`。响应体完全排空且 `keep-alive` 有效时，租约用 `mark_reusable` 回池；请求头带 `Connection: close` 时即使响应声明持久连接也不回池，提前丢弃、协议错误或超时的连接直接关闭。执行器上的 1 Hz 回收钩子会清理过期空闲连接，`Client::idle_conn_cnt()`、`idle_site_cnt()` 可以观察池状态；`h2_conn_cnt`、`buf_live_block_cnt`、`buf_pool` 与 `driver` 是其余观测入口。

HTTP/2 连接按站点保存在单核映射里，同一连接上的多个请求各自持有独立的 `H2Stream`。连接收到 `GOAWAY`、传输失败或关闭后，下一次查找会将其移除并按需新建；映射设有站点上限，超过时先淘汰不可用连接。并发流数按 RFC 9113 §5.1.2 统计在册流：本地已发 `END_STREAM` 的流仍算 half-closed，占用对端名额直到响应方向也结束。`1xx` 中间响应被丢弃且不计入并发上限，带 `END_STREAM` 的 `1xx` 与超过 8 个的 `1xx` 都按流错误重置；`te` 仅在值为 `trailers` 时转发，其余连接相关字段不上线。已关闭流上迟到的 `DATA` 仍计入连接窗口，其额度与正常接收路径一样按半窗口批量归还，不会逐帧放大 `WINDOW_UPDATE`。

HTTP/2 客户端在解析响应头时检查 `Content-Length`，拒绝空值、非十进制值、溢出与重复字段。对允许正文的响应，客户端按去掉填充的 `DATA` 字节数核对声明长度，流控仍按完整载荷计费。`HEAD` 与 `304` 可携带非零表示长度。

正文超长或提前结束时，客户端只重置出错的流。响应头已取走时，`next_chunk` 返回 `ReqError::H2`。若最终响应头直接结束且长度不符，`recv_head` 就会报错。

选择协议时：

- 明文加 `H2PriorKnowledge`：直接拆分 `TcpStream`，发送 HTTP/2 前知识。
- 明文加其他策略：使用 HTTP/1.1。
- TLS：握手后读取 ALPN；协商出 `h2` 就拆分 TLS 流进入 HTTP/2，`H2PriorKnowledge` 未协商出 `h2` 时直接返回协议错误，其他策略回退 HTTP/1.1。

URL 主机是 IPv4 或 IPv6 字面量时直接连接，不发起 DNS 查询；其他主机按 RFC 8305 的 Happy Eyeballs v2 处理：并行查询 AAAA 与 A，按族交错排序，每隔 250 毫秒发起下一个连接，首个成功者胜出并取消其余尝试。某一族查询失败或为空都不会拖住另一族。

重定向默认最多 5 跳，支持 301、302、303、307、308。303 与 301/302 的非幂等请求会转为 `GET` 并丢弃请求体，同时删掉描述该请求体的字段；307/308 保留方法与可重放的请求体，无法重放时原样返回响应。相对 `Location` 按 RFC 3986 合并，`#fragment` 这类仅片段引用保留当前路径与查询串，跨源跳转会删除 `authorization`、`cookie`、`proxy-authorization` 与旧 `host` 字段。跳数用尽时返回 `ReqError::TooManyRedirect`；把 `with_max_redirect` 设为 0 则不跟随，直接返回 `3xx` 响应。

## 文件布局

- `src/client/`：客户端、构建器、请求与响应、默认客户端与协议分派。按职责拆为 `mod.rs`（客户端核心与协议分派）、`builder.rs`（客户端策略与 TLS 配置）、`h2_pool.rs`（多路复用连接表与空闲清理）、`request.rs`（请求模型与构建器）、`response.rs`（响应头与流式响应体）、`conn.rs`（传输与连接租约）、`redirect.rs`（重定向重放）、`default.rs`（线程本地默认客户端）。
- `src/mid.rs`：`AsyncFn` 中间件、`Next`、`pipe`、`Middleware` 与重试、超时、头部注入。
- `src/auth.rs`：URL 解析与 24 字节内联 authority。
- `src/pool/`：按站点和总量控制的空闲连接池与回收钩子，分为 `mod.rs`（策略）、`inner.rs`（站点表与 LRU 堆）、`lease.rs`（池句柄与租约）、`reclaim.rs`（回收钩子）。
- `src/h1/`：HTTP/1.1 头部视图、分块读取与请求编码，分为 `scan.rs`、`head.rs`、`conn.rs`、`encode.rs`；通用文法与读窗口来自 `hio_http1`，`scan.rs` 只保留 HTTP/1.1 特化的薄封装。
- `src/h2/`：HTTP/2 客户端多路复用、双向流量控制、流状态机与连接入口，分为 `head.rs`、`state.rs`、`proto.rs`、`pump.rs`、`conn.rs`、`stream.rs`；帧编解码与常量来自 `hio_h2::frame`。
- `src/error.rs`：统一的 `ReqError`，依赖错误透明转发。
- `tests/client.rs`：HTTP/1.1、HTTP/2、文件上传、重定向、JSON、中间件、默认客户端与 TLS 端到端用例。
- `tests/read_timeout.rs`：读取空闲超时、慢流重置、大包体截断、重定向继承与 HTTP/2 多路复用僵尸连接驱逐用例。
- `tests/h1.rs`：HTTP/1.1 报文扫描与头部解析用例。
- `tests/h2.rs`：HPACK 编解码、帧状态机、流量控制、取消与唤醒回归用例。
- `tests/pool.rs`：连接池租约、站点上限与回收用例。
- `tests/miri_mem.rs`：取消、半包重试、百流取消、回收归零与千连接密度审计。

## 测试

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` 的模拟部分在 Miri 的 Tree Borrows 与严格来源检查下运行；真实回环部分在 Linux 与 macOS 上建立一千条保活连接，打印 `ktls_cnt`、`user_tls_size`、`rss_delta_kb` 与 `kb_per_conn`，并校验描述符数量回到起点。Linux 启用 `ktls` 且内核已加载 `tls` 模块时，`ktls_cnt` 应为 1000、`user_tls_size` 应为 0；否则退回用户态 TLS，每连接占用低于 2 KB。

## 性能评测明细

${ ./bench/detail.md }
