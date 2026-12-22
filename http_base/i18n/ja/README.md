# hio_http_base

HTTP/1.1、HTTP/2、HTTP/3 で共通のバイトレベル文法。

3 つのプロトコルがフィールド名、制御バイト、Huffman 符号化のテーブルとスキャナーを共用し、ここに集約することで、各プロトコル層で別個に実装して次第に分岐するのを防ぎます。

フィールド値の先頭と末尾の空白（OWS）はプロトコル間の差異点です：HTTP/2 と HTTP/3 は RFC 9113 §8.2.1、RFC 9114 §4.1.2 に従い拒否し、HTTP/1.1 のフィールド行では許可してトリミングします。

## 主な特徴

- RFC 9110 の token テーブルはコンパイル時に生成され、制御バイトのスキャンは実行時に最幅 SIMD レベルを選択します。フィールド値の UTF-8 検証もこれと融合し、同一走査で完了します。
- RFC 7541 Appendix B の Huffman テーブル、エンコーダ、上限付きデコーダは各 1 つだけです。
- RFC 7541 §5.1 と RFC 9204 §4.1 の接頭辞整数は、符号化・復号化を 1 つで共用します。
- HTTP/2 フィールド検証と疑似ヘッダスキャンは、クライアントとサーバーの両方を同時にサービスします。
- パディングなし base64url 符号化・復号化と `Method`/`StatusCode` 語彙も、この crate が統一的に提供します。
- `hio_buf` への依存のみで、プロトコルスタックやイベントループは一切導入しません。
- Cookie 値の文法、寿命上限、エラーメッセージは、この crate が統一的に提供し、RPC カーネルとデバイス cookie 層で再利用します。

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

## インターフェース

- 文法：`is_tchar`、`is_token`、`has_bad_ctl`、`has_bad_field_ctl`、`validate_field_value`、`FieldValErr`、`trim_ows`、`is_hop_field`、`H2FieldErr`、`h2_field_err`、`h2_field_str_err`、`h2_response_name_ok`、`h2_response_field_ok`、`h2_trailer_field_ok`、`is_host_byte`、`valid_authority`、`valid_path`、`parse_decimal_u64`、`scheme_prefix_len`、`DEFAULT_MAX_FIELD_CNT`、`is_forbidden_trailer`、`te_trailers`、`h2_request_field_ok`、`parse_status_code`。
- Huffman：`huffman_len`、`huffman_encode`、`huffman_encode_into`、`huffman_decode`、`HuffmanError`。
- 接頭辞整数：`ByteSink`、`encode`、`decode`、`PrefixIntErr`。
- Base64url（`b64`）：`encoded_len`、`encode`、`decode`、`decode_exact`。
- 語彙（`vocab`）：`Method`（`from_bytes`、`as_str`、`is_head`、`is_idempotent`）、`StatusCode`（`from_u16`、`as_u16`、`is_success`、`is_bodyless`、`reason`）。
- 疑似ヘッダ：`Pseudo`、`FieldErr`、`scan_pseudo`、`PseudoReqErr`、`validate_request_pseudo`。
- Cookie（`cookie`）：`MAX_AGE_SEC`、`ERR_NAME`、`ERR_VALUE`、`value_ok`。
