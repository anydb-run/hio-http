# hio_h3

基於 [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) 傳輸層實作的 HTTP/3 與 QPACK。

crate 實作 RFC 9114 的幀、控制流與雙向請求流，以及 RFC 9204 QPACK 的靜態表與同一條連接內所有請求共享的有界動態表。每條連接只佔一條 QUIC 連接，所有流都留在所屬核心上，請求路徑中沒有 `Arc`、鎖、`dyn` 物件或裝箱 future。

## 效能評測

透過 [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) 的雙堆疊伺服器進行端到端對比。在本機執行，終端中的數值均為實測：

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## 核心特點

- 實作 RFC 9114 的 `DATA`、`HEADERS`、`CANCEL_PUSH`、`SETTINGS`、`PUSH_PROMISE`、`GOAWAY` 與 `MAX_PUSH_ID` 幀。
- 控制流首幀必須為 `SETTINGS`，拒絕重複的關鍵單向流，並按 `GOAWAY` 中的流編號拒絕新請求。
- 客戶端從不宣告 `MAX_PUSH_ID`，收到 `PUSH_PROMISE` 或推送流時以 `H3_ID_ERROR` 關閉連接；伺服器端收到 `PUSH_PROMISE` 仍以 `H3_FRAME_UNEXPECTED` 拒絕。
- 未知幀類型、GREASE 幀類型與未知設定項目均安全忽略；HTTP/2 保留的幀編號以 `H3_FRAME_UNEXPECTED` 拒絕。
- QPACK 靜態表、前綴整數、透過 [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) 共用的 Huffman 字串、編碼器與解碼器單向流、動態表插入、複製、環形淘汰、段確認、流取消與插入計數遞增。非 Huffman 的長欄位名稱與欄位值直接引用 HEADERS 幀緩衝，不再逐欄位複製。
- 欄位段所需的插入計數尚未到達時，等待對端編碼器流；條目到達後立即解碼，並受已宣告的阻塞流上限約束。
- 編碼器會隨區塊確認推進已接收的插入計數，當該計數加上動態表條目視窗用盡後，便不再插入動態表，Required Insert Count 不會被對端讀取為迴繞值。
- 伺服器端與客戶端連接類型提供請求標頭、串流請求主體、trailer、串流回應與 `GOAWAY`。
- 伺服器端為每個請求流單獨解析請求標頭，慢速請求標頭不會阻塞之後接受的流。
- 未讀完的請求主體或回應主體被丟棄時，向對端發送 `STOP_SENDING`，釋放流與連接流控額度。
- `read_timeout` 僅約束單向流握手與請求或回應流的單次讀取；已建立的控制流與 QPACK 流可長期靜默，因此它不是連接閒置超時。
- `head_timeout` 約束一條完整標頭從開始讀取（含等待首位元組）到欄位解碼完成的總時長，含 QPACK 阻塞等待；慢速或被阻塞的標頭不會長期佔住標頭任務；body 讀取仍僅受 `read_timeout` 約束。
- 回應寫入在等待下一塊時同時監聽對端 `STOP_SENDING`；流被取消時立即喚醒生產者退出。
- 請求標頭按 RFC 9114 校驗：標頭名稱必須小寫，欄位值不得以 SP 或 HTAB 開頭或結尾，偽標頭必須在常規欄位之前，偽標頭不得重複，禁止逐跳欄位，並檢查 `content-length`。

## 使用

完整可執行範例見 `examples/echo.rs`：它啟動自簽名 QUIC 端點，處理一個請求並列印回應。

伺服器端在 QUIC 握手完成後：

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

客戶端：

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

QUIC 的 TLS 設定必須在 `alpn_protocols` 中列出 `hio_h3::ALPN_H3`。

## 介面

- `H3ServerConn`：`accept`、`accept_request`、`take_request`、`goaway`、`goaway_with`、`accepted_max`、`stop`、`finish`、`close`、`peer_setting`、`peer_addr`、`fail`。
- `H3ClientConn`：`connect`、`request`、`open_request`、`goaway_id`、`peer_setting`、`conn`。
- `H3Request`：`peer`、`head`、`body`、`send`、`into_part`。
- `RequestBody`：`next_chunk`、`read_all`、`trailer_li`、`content_length`。
- `ResponseWriter`：`write_head`、`write_data`、`write_chunk`、`finish`、`reset`、`stopped`、`fail`。
- `H3ResponseReader`：`recv_head`、`next_chunk`、`read_all`、`cancel`、`trailer_li`。
- `H3Response`：`status`、`header_li`、`body`、`trailer_li`。
- `H3ConnCfg`：`max_head_len`、`max_header_cnt`、`max_body_len`、`read_timeout`、`head_timeout`、`qpack_max_table_capacity`、`qpack_blocked_stream`。
- `H3Setting`：對端 `SETTINGS` 幀中的設定。
- `QpackEncoder` 與 `QpackDecoder`：`new`、`encode`、`decode`、`feed_encoder`、`feed_decoder`、`take_pending`。
- `DynTable`、`STATIC_TABLE` 與 `static_entry`：動態表與 RFC 靜態條目。
- `HeaderField`、`RequestHead`、`ResponseHead` 與 `validate_field`：解碼後的標頭類型與欄位語法校驗。
- `response_from_field` 與 `trailer_from_field`：解析回應標頭區塊與 trailer 區塊，每個欄位只進行一次語法掃描，`content-length` 在同一趟掃描中解析。
- `Error`、`Result`、`code` 與 `ALPN_H3`：錯誤類型與協定常數。
