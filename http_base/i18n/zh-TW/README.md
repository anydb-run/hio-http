# hio_http_base

HTTP/1.1、HTTP/2 與 HTTP/3 共用的位元組級文法。

三套協議共用欄位名稱、控制位元組與 Huffman 編碼的表格與掃描器，集中在此處，避免各協議層各寫一份後逐漸分岔。

欄位值首尾的空白（OWS）是協議差異所在：HTTP/2 與 HTTP/3 依照 RFC 9113 §8.2.1、RFC 9114 §4.1.2 予以拒絕，HTTP/1.1 的欄位行則允許並進行裁剪。

## 核心特點

- RFC 9110 的 token 表格在編譯期生成，控制位元組掃描在執行階段選擇最寬的 SIMD 級別，欄位值的 UTF-8 驗證與之融合為同一次遍歷。
- RFC 7541 Appendix B 的 Huffman 表格、編碼器與有上限的解碼器各僅有一份。
- RFC 7541 §5.1 與 RFC 9204 §4.1 的前綴整數共用一份編解碼。
- HTTP/2 欄位驗證與偽標頭掃描同時服務客戶端與伺服器端。
- 無填充 base64url 編解碼與 `Method`/`StatusCode` 詞彙表亦由本 crate 統一提供。
- 僅依賴 `hio_buf`，不引入任何協議棧或事件迴圈。
- Cookie 值文法、壽命上限與錯誤文案由本 crate 統一提供，供 RPC 核心與裝置 cookie 層複用。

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

## 介面

- 文法：`is_tchar`、`is_token`、`has_bad_ctl`、`has_bad_field_ctl`、`validate_field_value`、`FieldValErr`、`trim_ows`、`is_hop_field`、`H2FieldErr`、`h2_field_err`、`h2_field_str_err`、`h2_response_name_ok`、`h2_response_field_ok`、`h2_trailer_field_ok`、`is_host_byte`、`valid_authority`、`valid_path`、`parse_decimal_u64`、`scheme_prefix_len`、`DEFAULT_MAX_FIELD_CNT`、`is_forbidden_trailer`、`te_trailers`、`h2_request_field_ok`、`parse_status_code`。
- Huffman：`huffman_len`、`huffman_encode`、`huffman_encode_into`、`huffman_decode`、`HuffmanError`。
- 前綴整數：`ByteSink`、`encode`、`decode`、`PrefixIntErr`。
- Base64url（`b64`）：`encoded_len`、`encode`、`decode`、`decode_exact`。
- 詞彙（`vocab`）：`Method`（`from_bytes`、`as_str`、`is_head`、`is_idempotent`）、`StatusCode`（`from_u16`、`as_u16`、`is_success`、`is_bodyless`、`reason`）。
- 偽標頭：`Pseudo`、`FieldErr`、`scan_pseudo`、`PseudoReqErr`、`validate_request_pseudo`。
- Cookie（`cookie`）：`MAX_AGE_SEC`、`ERR_NAME`、`ERR_VALUE`、`value_ok`。
