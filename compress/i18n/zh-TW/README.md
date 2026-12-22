[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![英文](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![簡體中文](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio 客戶端與伺服器共用的 HTTP 內容編碼規範。

本套件只負責三件每個 HTTP 端點都需要、但純線協定套件不該承擔的事：RFC 9110 編碼 token、`Accept-Encoding` 協商器，以及零 `dyn` 的編解碼 Trait 與 Zstandard、Brotli、gzip 實作。它位於純語法套件之上、`hio_srv` 與 `hio_req` 之下，因此只解析欄位的切片不會被迫引入幀編解碼或執行期。

## 核心特色

- `Encoding` 表示 `identity`、`zstd`、`br`、`gzip` 以及任意 `Custom(&'static str)` token。自訂 token 的相等性會依照 HTTP token 大小寫不敏感方式比較，但不會與內建變體相等。
- `parse_content_encoding_buf` 以單次遍歷將 `Content-Encoding` 清單解析到呼叫方自有的緩衝區（放在堆疊上即可，零分配），並拒絕非 token、未知編碼與超過剩餘容量的層數；`parse_content_encoding_li` 則是將結果追加到 `Vec` 的相同入口。
- `negotiate_accept_encoding` 實作 RFC 9110 §12.5.3，所有狀態都保留在堆疊上。精確編碼會覆蓋 `*`，`q=0` 明確拒絕，無效 `q` 跳過該項目，相同權重則由伺服器端 `pref_li` 順序決定勝負；`*` 只賦予權重，結果始終是偏好清單中的元素。
- `Codec`、`OneShotEncoder`、`StreamEncoder` 與 `StreamDecoder` 全部採用靜態分派。`CodecChain` 以 `NoCodec` 作為終止單元組合任意層數，不需要 `Box<dyn ...>`。
- `DecodeLimit` 在不受信任的位元組進入編解碼器之前，限制滑動視窗、累計輸出與嵌套層數。
- Zstandard 使用 `mzstd`，明確設定 `window_log <= 23`（RFC 9659 的 8 MiB 上限，Chrome 123+ 與 Firefox 126+ 強制要求），並以 `ZSTD_e_flush` 驅動同步刷新。
- Brotli 使用 `brotli`，quality 範圍 `0..=11`、`lgwin <= 22`；gzip 與 RFC 1950 zlib（`deflate`）共用 `flate2` 的純 Rust `zlib-rs` 後端，編解碼直接寫入目標容量以避免多餘拷貝，其中 gzip 支援多成員並讓所有成員共用同一輸出預算。
- `default-features = false` 不連結任何壓縮後端。`zstd` 與 `br` 可在無 `std` 下建置；`gzip` 與 `deflate` 隱含 `std`，因為 `flate2` 沒有 `no_std` 模式。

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

## 介面

- 編碼 token：`Encoding`（`as_token`、`from_token`、`is_compress`、`priority`）、`is_token`、`is_tchar`、`trim_ows`、`parse_content_encoding_buf`、`parse_content_encoding_field_li`（將重複出現的每個標頭值依序合併到同一個緩衝區）。
- 協商：`negotiate_accept_encoding`、`negotiate_accept_encoding_owned`、`NEGOTIATE_MAX_PREF`。
- 編解碼 Trait：`Codec`、`OneShotEncoder`、`StreamEncoder`、`StreamDecoder`、`DecodeStep`。
- 靜態組合：`CodecStack`、`CodecChain`、`NoCodec`、`ChainEncoder`、`ChainDecoder`、`PassEncoder`、`PassDecoder`。
- 限制：`DecodeLimit`、`DEFAULT_MAX_WINDOW_BYTE`、`DEFAULT_MAX_OUTPUT_BYTE`、`DEFAULT_MAX_LAYER_CNT`。
- 內建演算法（依特性開關）：`BuiltinCodec`、`BuiltinOneShot`、`BuiltinStream`、`BuiltinDecoder`、`DEFAULT_PREF_LI`、`zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`、`br::{BrCfg, BrCodec}`、`gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`、`deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}`（需啟用 `deflate` 特性，不加入預設協商清單）。
- 錯誤：`CompressError`。
