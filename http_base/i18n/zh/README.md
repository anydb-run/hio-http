# hio_http_base

HTTP/1.1、HTTP/2 与 HTTP/3 共用的字节级文法。

三套协议共用字段名、控制字节与 Huffman 编码的表和扫描器，集中在这里，避免各协议层各写一份后逐渐分叉。

字段值首尾的空白（OWS）是协议差异所在：HTTP/2 与 HTTP/3 按 RFC 9113 §8.2.1、RFC 9114 §4.1.2 拒绝，HTTP/1.1 的字段行允许并裁剪。

## 核心特点

- RFC 9110 的 token 表在编译期生成，控制字节扫描在运行时选择最宽的 SIMD 级别，字段值的 UTF-8 校验与它融合为同一次遍历。
- RFC 7541 Appendix B 的 Huffman 表、编码器与有上限的解码器各只有一份。
- RFC 7541 §5.1 与 RFC 9204 §4.1 的前缀整数共用一份编解码。
- HTTP/2 字段校验与伪头扫描同时服务客户端与服务端。
- 无填充 base64url 编解码与 `Method`/`StatusCode` 词汇表也由本 crate 统一提供。
- 只依赖 `hio_buf`，不引入任何协议栈或事件循环。
- Cookie 值文法、寿命上限与错误文案由本 crate 统一提供，供 RPC 内核与设备 cookie 层复用。

## 使用

```rust
use hio_http_base::grammar::{h2_field_err, parse_decimal_u64, trim_ows};
use hio_http_base::huffman::{huffman_decode, huffman_encode};

let len = parse_decimal_u64(b"123");
assert_eq!(len, Some(123));
assert!(h2_field_err(b"content-type", b"text/plain").is_none());
assert_eq!(trim_ows(b" x "), b"x");

let coded = huffman_encode(b"www.example.com");
let plain = huffman_decode(&coded, 64)?;
assert_eq!(plain.as_slice(), b"www.example.com");
```

## 主机与端口

`grammar::split_port` 从请求主机或客户端地址中拆出主机和可选端口。返回的 `HostPort` 借用输入字符串，保留 IPv6 方括号。显式端口必须是 1 至 65535 的十进制数字，格式错误返回 `PortErr`。调用方按域名或 IP 地址规则继续校验主机。

## 接口

- 文法：`is_tchar`、`is_token`、`has_bad_ctl`、`has_bad_field_ctl`、`validate_field_value`、`FieldValErr`、`trim_ows`、`is_hop_field`、`H2FieldErr`、`h2_field_err`、`h2_field_str_err`、`h2_response_name_ok`、`h2_response_field_ok`、`h2_trailer_field_ok`、`is_host_byte`、`valid_authority`、`valid_path`、`parse_decimal_u64`、`scheme_prefix_len`、`DEFAULT_MAX_FIELD_CNT`、`is_forbidden_trailer`、`te_trailers`、`h2_request_field_ok`、`parse_status_code`。
- Huffman：`huffman_len`、`huffman_encode`、`huffman_encode_into`、`huffman_decode`、`HuffmanError`。
- 前缀整数：`ByteSink`、`encode`、`decode`、`PrefixIntErr`。
- `b64::encode_into` 将一段无填充 base64url 追加到现有字符串。每段独立编码，适合拼接固定宽度的字段。另有 `encoded_len`、`encode`、`decode` 和 `decode_exact`。
- 词汇（`vocab`）：`Method`（`from_bytes`、`as_str`、`is_head`、`is_idempotent`）、`StatusCode`（`from_u16`、`as_u16`、`is_success`、`is_bodyless`、`reason`）。
- 伪头：`Pseudo`、`FieldErr`、`scan_pseudo`、`PseudoReqErr`、`validate_request_pseudo`。
- Cookie（`cookie`）：`MAX_AGE_SEC`、`ERR_NAME`、`ERR_VALUE`、`value_ok`。
