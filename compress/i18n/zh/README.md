[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![简体中文](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio 客户端与服务端共用的 HTTP 内容编码契约。

本包只负责三件每个 HTTP 端点都需要、但纯线协议包不该承载的事：RFC 9110 编码 token、`Accept-Encoding` 协商器，以及零 `dyn` 的编解码 Trait 与 Zstandard、Brotli、gzip 实现。它位于纯文法包之上、`hio_srv` 与 `hio_req` 之下，因此只解析字段的切片不会被迫引入帧编解码或运行时。

## 核心特点

- `Encoding` 表示 `identity`、`zstd`、`br`、`gzip` 以及任意 `Custom(&'static str)` token。自定义 token 的相等性按 HTTP token 大小写不敏感比较，但不会与内置变体相等。
- `parse_content_encoding_buf` 单次遍历解析 `Content-Encoding` 列表到调用方自有缓冲（栈上即可，零分配），拒绝非 token、未知编码与超过剩余容量的层数；`parse_content_encoding_li` 是追加到 `Vec` 的同款入口。
- `negotiate_accept_encoding` 实现 RFC 9110 §12.5.3，状态全部在栈上。精确编码覆盖 `*`，`q=0` 显式拒绝，非法 `q` 跳过该项，同权重按服务端 `pref_li` 顺序胜出；`*` 只赋权，结果始终是偏好列表中的元素。
- `Codec`、`OneShotEncoder`、`StreamEncoder` 与 `StreamDecoder` 全部静态分派。`CodecChain` 以 `NoCodec` 为终止单元组合任意层，无需 `Box<dyn ...>`。
- `DecodeLimit` 在不可信字节进入编解码器之前限制滑动窗口、累计输出与嵌套层数。
- Zstandard 使用 `mzstd`，显式写入 `window_log <= 23`（RFC 9659 的 8 MiB 上限，Chrome 123+ 与 Firefox 126+ 强制），并以 `ZSTD_e_flush` 驱动同步刷新。
- Brotli 使用 `brotli`，quality 范围 `0..=11`、`lgwin <= 22`；gzip 与 RFC 1950 zlib（`deflate`）共用 `flate2` 的纯 Rust `zlib-rs` 后端，编解码直接写入目标容量避免多余拷贝，其中 gzip 支持多成员并让所有成员共享同一输出预算。
- `default-features = false` 不链接任何压缩后端。`zstd` 与 `br` 可在无 `std` 下构建；`gzip` 与 `deflate` 蕴含 `std`，因为 `flate2` 没有 `no_std` 模式。

## 使用

```rust
use hio_compress::{
  BuiltinCodec, Codec, DecodeLimit, DEFAULT_PREF_LI, Encoding, OneShotEncoder,
  StreamDecoder, negotiate_accept_encoding,
};

let chosen = negotiate_accept_encoding(&[b"gzip, br, zstd"], DEFAULT_PREF_LI)
  .unwrap_or(Encoding::Identity);
assert_eq!(chosen, Encoding::Zstd);

let codec = BuiltinCodec::for_encoding(chosen).unwrap();
let mut enc = codec.one_shot().unwrap();
let mut coded = Vec::new();
enc.compress_into(b"hello", &mut coded).unwrap();

let mut dec = codec.decoder(DecodeLimit::new()).unwrap();
let mut plain = Vec::new();
dec.push(&coded, &mut plain).unwrap();
dec.finish(&mut plain).unwrap();
assert_eq!(plain, b"hello");
```

## 接口

- 编码 token：`Encoding`（`as_token`、`from_token`、`is_compress`、`priority`）、`is_token`、`is_tchar`、`trim_ows`、`parse_content_encoding_buf`、`parse_content_encoding_field_li`（把重复出现的每个字头值依次合并到同一缓冲）。
- 协商：`negotiate_accept_encoding`、`negotiate_accept_encoding_owned`、`NEGOTIATE_MAX_PREF`。已有字段迭代器时，可按接收顺序将各行的字节切片直接传给 `hio_compress::negotiate::negotiate_iter`，无需先收集成数组。
- 编解码 Trait：`Codec`、`OneShotEncoder`、`StreamEncoder`、`StreamDecoder`、`DecodeStep`。
- 静态组合：`CodecStack`、`CodecChain`、`NoCodec`、`ChainEncoder`、`ChainDecoder`、`PassEncoder`、`PassDecoder`。
- 限制：`DecodeLimit`、`DEFAULT_MAX_WINDOW_BYTE`、`DEFAULT_MAX_OUTPUT_BYTE`、`DEFAULT_MAX_LAYER_CNT`。
- 内置算法（按特性开关）：`BuiltinCodec`、`BuiltinOneShot`、`BuiltinStream`、`BuiltinDecoder`、`DEFAULT_PREF_LI`、`zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`、`br::{BrCfg, BrCodec}`、`gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`、`deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}`（需启用 `deflate` 特性，不加入默认协商列表）。
- 错误：`CompressError`。
