[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![简体中文](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio 客户端与服务端共用的 HTTP/2 线格式原语。

它把双方必须保持一致的部分放在一起：RFC 7541 HPACK、RFC 9113 帧编解码，以及单核上的代次广播门。缓冲区统一使用 `hio_buf::LocalBuf`，解码出的字段与帧载荷指向传输读取窗口，不再复制。模块相互独立，调用方只引入需要的部分。

## 核心特点

- HPACK 静态表在编译期生成，常用字段编码只需一次查表匹配，不扫描、不分配。
- Huffman 表来自 `hio_http_base`；解码用 12 位快表一次解出一到两个符号，长码回退到规范逐位解码；填充位、内嵌 EOS 与展开上限都会被校验。
- 动态表把条目字节集中在一个 `LocalBufMut` 里，只为描述符维护环形索引；名称哈希链让精确匹配和仅名称匹配都只需一次遍历。
- 解码器即使超过调用方上限也会消费完整头部块，保证共享动态表与对端同步；超限只让对应流失败。
- 帧读取器复用同一个读取窗口，完整帧直接切分为窗口视图，小帧不增加读取次数，也不单独分配。
- 代次广播门用 `Cell<u64>` 记录代数；等待者先取代数再注册，检查与注册之间发生的状态变化不会丢失唤醒。
- 每次等待持有独立节点，共享同一任务唤醒器的多个等待不会互相唤醒或取消。
- 只依赖 `hio_buf`、`hio_sync` 与 `hio_trait`，不绑定具体传输或事件循环。

## 使用

三个模块可以单独引入。读取一帧：

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx 是任意 AsyncReadRent 传输。
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind、frame.flag、frame.id 与 frame.payload
}
```

解码请求头块：

```rust
use hio_h2::hpack::HpackDecoder;

// raw 是完整的头部块 LocalBuf。
let mut dec = HpackDecoder::new();
// max_list_size 即 RFC 9113 6.5.2 的 header list size。
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name 与 field.val 是 LocalBuf 视图。
  }
}
```

编码一个字段：

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

等待共享状态变化：

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## 接口

- `frame`：`Frame` 与 `FrameReader`，`read_frame`、`read_frame_bounded`、`body_range`、`read_u32`、`frame_buf`、`head_buf`、`data_head`、`goaway_payload`、`setting_frame`，以及帧类型、标志、错误码、设置标识与尺寸常量。
- `head`：`PendingHead`、`HeadFragErr` 与 `MAX_EMPTY_FRAG`，按字节上限与空帧预算增量拼接跨 `CONTINUATION` 头部块。
- `hpack`：`HpackEncoder`、`HpackDecoder`、`DecodedBlock`、`HpackField`、`HpackError`、`MAX_DYNAMIC_TABLE_SIZE` 与 `ENTRY_OVERHEAD`，拖尾段校验 `trailer_ok`，Huffman 编解码由 `hio_http_base` 重导出：`huffman_encode`、`huffman_encode_into`、`huffman_len`、`huffman_decode`。
- `gate`：`Gate::new`、`ver`、`bump` 与 `wait`。
- `mux`：客户端与服务端共用的连接多路复用状态机（`conn::{Conn, Slot, Role, Fail}`）、接收窗口与信用计量（`flow::{ConnFlow, StreamFlow}`）、流标识空间（`id::StreamId`）、出站帧队列（`out::{Out, MAX_PENDING_CTRL}`）、批量写出任务（`pump::{Writer, write_pump, COALESCE_MAX_BYTES}`，单缓冲直写、小帧合并连续缓冲直写、大载荷走 `write_vec_all`）与流控正文发送（`send::{Env, SendSlot, SendEnd, send_body}`）。
