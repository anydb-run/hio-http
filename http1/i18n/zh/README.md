[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![简体中文](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio 客户端与服务端共用的 HTTP/1.1 字节层分帧。

两个方向解析同一套线格式，因此安全敏感的解析内核只保留一份：字段行切分、预读窗口、chunked 传输解码与连接/分帧字段折叠。RFC 9110 token 表与控制字节扫描来自 [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)，与 HTTP/2、HTTP/3 共用。各协议层只保留自己的起始行、方向策略与错误映射。

## 核心特点

- 共用的控制字节扫描按机器字一次判断八个字节，token 表在编译期生成。
- 字段名与字段值都是读取窗口上的字节区间，切分字段不复制内容。
- 读取窗口只推进已消费位置而不搬移字节，完整头部直接切分成同一块的零拷贝视图。
- 唯一的增量头部扫描器持有行游标、CRLF 与空行判定、字段计数与两个上限，客户端与服务端只提供起始行、方向策略与错误构造。
- `Connection`、`Content-Length` 与 `Transfer-Encoding` 的字段折叠在本 crate 实现一次，两端只选择重复长度与未知 coding 的策略。
- chunked 解码器只保存状态机，读取窗口、传输与超时由连接提供。
- 单一错误类型区分走私、协议、字段、超限、EOF、超时与传输失败，两侧各自映射到自己的错误。
- 只依赖 `hio_buf`、`hio_exec` 与 `hio_trait`，不绑定具体传输或事件循环。

## 使用

切分一行字段：

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name 与 field.val 借用输入字节。
```

在任意 `AsyncReadRent` 传输上读取头部，再读 chunked 正文：

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// 持续填充读取窗口直到包含完整头部，再切出头部。
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // 把字节交给调用方，然后消费。
  body.consume(cnt);
}
```

## 接口

- 文法：`is_tchar`、`is_token`、`field_split`、`trim_ows`、`check_trailer`、`has_bad_ctl`、`has_bad_field_ctl`、`find_byte`、`find_lf`、`find_colon`。
- 区间：`Span`、`HeaderSpan`、`HeaderView`、`Field`、`INLINE_SPAN_CNT`。
- 分帧折叠：`Framing`、`FramingErr`、`ContentLenPolicy`。
- 读取窗口：`Recv`。
- 头部扫描：`HeadScan`、`HeadLine`。
- 正文：`BodyMode`、`BodyReader`、`H1Cfg`、`DEFAULT_MAX_HEAD_LEN`、`parse_chunk_size`。
- 错误：`FrameErr`、`TXT_BARE_LF`，以及客户端与服务端共用的 `text` 文案。
