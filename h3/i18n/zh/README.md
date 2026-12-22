# hio_h3

基于 [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) 传输层实现的 HTTP/3 与 QPACK。

crate 实现 RFC 9114 的帧、控制流与双向请求流，以及 RFC 9204 QPACK 的静态表和同一条连接内所有请求共享的有界动态表。每个连接只占一条 QUIC 连接，所有流都留在所属核上，请求路径中没有 `Arc`、锁、`dyn` 对象或装箱 future。

## 性能评测

通过 [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) 的双栈服务器做端到端对比。在本机运行，终端中的数值均为实测：

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## 核心特点

- 实现 RFC 9114 的 `DATA`、`HEADERS`、`CANCEL_PUSH`、`SETTINGS`、`PUSH_PROMISE`、`GOAWAY` 与 `MAX_PUSH_ID` 帧。
- 控制流首帧必须为 `SETTINGS`，拒绝重复的关键单向流，并按 `GOAWAY` 中的流编号拒绝新请求。`H3ServerConn::goaway_with` 接收首个拒绝的客户端双向流编号，须为 4 的倍数且不超过 2⁶² − 1。非法编号返回 `H3_ID_ERROR`，可用合法编号重试。
- 客户端从不声明 `MAX_PUSH_ID`，收到 `PUSH_PROMISE` 或推送流以 `H3_ID_ERROR` 关闭连接；服务端收到 `PUSH_PROMISE` 仍以 `H3_FRAME_UNEXPECTED` 拒绝。
- 未知帧类型、GREASE 帧类型与未知设置项安全忽略；HTTP/2 保留的帧编号以 `H3_FRAME_UNEXPECTED` 拒绝。
- QPACK 静态表、前缀整数、通过 [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) 共用的 Huffman 字符串、编码器与解码器单向流、动态表插入、复制、环形淘汰、段确认、流取消与插入计数递增。编码器指令分片到达时，先定位字段名，等字段值收齐后再一次性解码，避免每个分片都复制或解码字段名。非 Huffman 的长字段名与字段值直接引用 HEADERS 帧缓冲，不再逐字段复制。
- 字段段所需的插入计数尚未到达时，等待对端编码器流，条目到达后立即解码，并受已声明的阻塞流上限约束。
- 编码器随段确认推进已接收插入计数，并在该计数加动态表条目窗口用尽后不再插入动态表，Required Insert Count 不会被对端读成回绕值。
- 服务端与客户端连接类型提供请求头、流式请求体、trailer、流式响应与 `GOAWAY`。
- 服务端为每个请求流单独解析请求头，慢请求头不会阻塞之后接受的流。
- 未读完的请求体或响应体被丢弃时，向对端发送 `STOP_SENDING`，释放流与连接流控额度。
- `read_timeout` 只约束单向流握手与请求或响应流的单次读取；已建立的控制流与 QPACK 流可长期静默，因此它不是连接空闲超时。
- `head_timeout` 约束一条完整头部从开始读取（含等待首字节）到字段解码完成的总时长，含 QPACK 阻塞等待，慢速或被阻塞的头部不会长期占住头部任务；直接使用 `H3ConnCfg` 时，请求体按单次读取计时。使用 `hio_srv` 时，`SrvCfg::body_timeout` 还限制请求体总接收时间。
- 响应写入在等待下一块时同时监听对端 `STOP_SENDING`，流被取消时立即唤醒生产者退出。
- 请求头按 RFC 9114 校验：头名必须小写，字段值不得以 SP 或 HTAB 开头或结尾，伪头必须在常规字段之前，伪头不得重复，禁止逐跳字段，并检查 `content-length`。

## 使用

完整可运行示例见 `examples/echo.rs`：它启动自签名 QUIC 端点，处理一个请求并打印响应。

服务端在 QUIC 握手完成后：

```rust
use hio_h3::{H3ConnCfg, H3ServerConn, ResponseHead};

let mut h3 = H3ServerConn::accept(conn, H3ConnCfg::default()).await?;
while let Some(req) = h3.accept_request().await? {
  let (head, mut body, writer) = req.into_part();
  let data = body.read_all(1 << 20).await?;
  writer
    .write_head(ResponseHead::new(200), false)
    .await?;
  writer.write_chunk(&data, true).await?;
}
```

客户端：

```rust
use hio_h3::{H3ClientConn, H3ConnCfg, HeaderField, RequestHead};
use hio_buf::LocalBuf;

let h3 = H3ClientConn::connect(conn, H3ConnCfg::default()).await?;
let resp = h3
  .request(
    RequestHead {
      method: LocalBuf::from_static(b"POST"),
      scheme: Some(LocalBuf::from_static(b"https")),
      authority: Some(LocalBuf::from_static(b"localhost")),
      path: Some(LocalBuf::from_static(b"/echo")),
      field_li: vec![HeaderField::new(b"x-trace".to_vec(), b"demo".to_vec())],
      content_length: None,
    },
    b"hello",
  )
  .await?;
```

QUIC 的 TLS 配置必须在 `alpn_protocols` 中列出 `hio_h3::ALPN_H3`。

## 接口

- `H3ServerConn`：`accept`、`accept_request`、`take_request`、`goaway`、`goaway_with`、`accepted_max`、`stop`、`finish`、`close`、`peer_setting`、`peer_addr`、`fail`。
- `H3ClientConn`：`connect`、`request`、`open_request`、`goaway_id`、`peer_setting`、`conn`。
- `H3Request`：`peer`、`head`、`body`、`send`、`into_part`。
- `RequestBody`：`next_chunk`、`read_all`、`trailer_li`、`content_length`。
- `ResponseWriter`：`write_head`、`write_data`、`write_chunk`、`finish`、`reset`、`stopped`、`fail`。
- `H3ResponseReader`：`recv_head`、`next_chunk`、`read_all`、`cancel`、`trailer_li`。
- `H3Response`：`status`、`header_li`、`body`、`trailer_li`。
- `H3ConnCfg`：`max_head_len`、`max_header_cnt`、`max_body_len`、`read_timeout`、`head_timeout`、`qpack_max_table_capacity`、`qpack_blocked_stream`。
- `H3Setting`：对端 `SETTINGS` 帧中的设置。
- `QpackEncoder` 与 `QpackDecoder`：`new`、`encode`、`decode`、`feed_encoder`、`feed_decoder`、`take_pending`。
- `DynTable`、`STATIC_TABLE` 与 `static_entry`：动态表与 RFC 静态条目。
- `HeaderField`、`RequestHead`、`ResponseHead` 与 `validate_field`：解码后的头部类型与字段语法校验。
- `response_from_field` 与 `trailer_from_field`：解析响应头段与 trailer 段，每个字段只做一遍文法扫描，`content-length` 在同一次扫描中解析。
- `Error`、`Result`、`code` 与 `ALPN_H3`：错误类型与协议常量。
