[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![英文](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![簡體中文](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio 客戶端與伺服器共用的 HTTP/1.1 位元組層分幀。

兩個方向解析同一套線格式，因此安全敏感的解析核心只保留一份：欄位行切分、預讀視窗、chunked 傳輸解碼與連接/分幀欄位折疊。RFC 9110 token 表與控制位元組掃描來自 [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)，與 HTTP/2、HTTP/3 共用。各協議層只保留自己的起始行、方向策略與錯誤映射。

## 核心特點

- 共用的控制位元組掃描以機器字為單位一次判斷八個位元組，token 表在編譯期生成。
- 欄位名與欄位值都是讀取視窗上的位元組區間，切分欄位時不複製內容。
- 讀取視窗只推進已消費位置，而不搬移位元組；完整標頭直接切分成同一區塊的零拷貝視圖。
- 唯一的增量標頭掃描器持有行游標、CRLF 與空行判定、欄位計數與兩個上限；客戶端與伺服器只提供起始行、方向策略與錯誤構造。
- `Connection`、`Content-Length` 與 `Transfer-Encoding` 的欄位折疊在本 crate 實作一次，兩端只選擇重複長度與未知 coding 的策略。
- chunked 解碼器只保存狀態機，讀取視窗、傳輸與超時由連接提供。
- 單一錯誤類型區分走私、協議、欄位、超限、EOF、超時與傳輸失敗，兩側各自映射到自己的錯誤。
- 只依賴 `hio_buf`、`hio_exec` 與 `hio_trait`，不綁定具體傳輸或事件迴圈。

## 使用

切分一行欄位：

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name 與 field.val 借用輸入位元組。
```

在任意 `AsyncReadRent` 傳輸上讀取標頭，再讀 chunked 正文：

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// 持續填充讀取視窗直到包含完整標頭，再切出標頭。
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // 把位元組交給呼叫方，然後消費。
  body.consume(cnt);
}
```

## 介面

- 文法：`is_tchar`、`is_token`、`field_split`、`trim_ows`、`check_trailer`、`has_bad_ctl`、`has_bad_field_ctl`、`find_byte`、`find_lf`、`find_colon`。
- 區間：`Span`、`HeaderSpan`、`HeaderView`、`Field`、`INLINE_SPAN_CNT`。
- 分幀折疊：`Framing`、`FramingErr`、`ContentLenPolicy`。
- 讀取視窗：`Recv`。
- 標頭掃描：`HeadScan`、`HeadLine`。
- 正文：`BodyMode`、`BodyReader`、`H1Cfg`、`DEFAULT_MAX_HEAD_LEN`。
- 錯誤：`FrameErr`、`TXT_BARE_LF`，以及客戶端與伺服器共用的 `text` 文案。
