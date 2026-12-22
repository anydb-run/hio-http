# hio_srv

hio 的 HTTP 伺服器，預設提供 HTTP/1.1，並可透過特性啟用 HTTP/2 與 HTTP/3。

請求標頭在讀取視窗內原地解析，路由與中間件在編譯期組合成泛型類型，回應支援一次性緩衝與串流推送。每個連線都留在接受它的核心上，請求路徑中沒有 `Arc`、鎖、`dyn` 物件或装箱 future。

## 核心特點

- 零複製請求標頭解析：欄位名稱與值都是讀取視窗內的位元組範圍，不複製成 `String`；SIMD 掃描、RFC 9110 token 表與 chunked 解碼來自 `hio_http1`，與客戶端共用同一份安全核心。
- 嚴格防請求走私：拒絕 `Content-Length` 與 `Transfer-Encoding` 並存、重複長度、obs-fold、控制字元，並限制請求標頭大小與欄位數量。
- 支援空請求體、`Content-Length` 與 `Transfer-Encoding: chunked` 請求體，統一解碼為 `LocalBuf`。
- `H1Conn` 可把請求體讀入一個 `LocalBuf`，也可逐區塊產出；`Router` 路徑會在分發前收集完整請求體，處理函數拿到的總是完整內容。
- 回應支援一次性緩衝與分塊串流推送，串流發送句柄為 `ChunkTx`。
- 預設啟用回應壓縮（`zstd` > `br` > `gzip`），HTTP/1.1、HTTP/2 與 HTTP/3 共用同一套決策，按核複用編碼器，自動補上 `Vary: Accept-Encoding`、弱化強 `ETag`，串流回應即時刷出。
- 預設解碼帶有 `Content-Encoding` 的請求主體，依 8 MiB 視窗與 `SrvCfg::max_body_len` 雙重限制，失敗時分別回傳 `415`、`413` 或 `400`。
- `StreamBody::deferred` 與 `ChunkTx::write_head` 支援延遲刷出回應標頭，同步的 `ChunkTx::release_head` 供 `Drop` 守護程式使用，兩者可在上層實作寫入標頭屏障。
- 連線寫入失敗時立即關閉通道，`ChunkTx` 的傳送隨即報錯，`ChunkTx::closed` 可掛起並等待寫端關閉通知，以便及時取消上游任務。
- 透過 `StreamBody::on_done` 與 `Response::on_stream_done` 註冊串流結束回調，在串流正常完成、對端中止或寫入錯誤時接收最終狀態、已寫入位元組數與 `StreamOutcome`；多次註冊時依序鏈式執行。
- 伺服器透過 `hio_srv::conn` 日誌目標記錄連線級握手、標頭解析超時與協定分幀錯誤。
- 泛型 `Router` 支援 `route`、`get`、`post`、`put`、`delete`、`patch`、`head`、`nest`、`merge` 與 `layer`。
- 可選 `tls` 特性，基於 `hio_tls` 完成伺服器端握手。
- 可選 `h2` 特性，提供 HTTP/2 伺服器端：HPACK、多路複用流、流量控制、`PRIORITY` 解析、`PING`、`RST_STREAM` 與 `GOAWAY`。
- 可選 `h3` 特性，基於 `hio_quic` 提供 HTTP/3 伺服器端：RFC 9114 框架、RFC 9204 QPACK、同埠 TCP 與 UDP 雙棧監聽，以及 `Alt-Svc` 發現。關閉該特性時不會編譯任何 HTTP/3 或 QUIC 程式碼。
- TLS 連線依 ALPN 分發；明文連線先探測 h2c 連線前言，HTTP/1.1 請求無需等待前言即可交由 HTTP/1.1 解析器處理。
- HTTP/2 串流回應沿用 `ChunkTx` 與延遲標頭屏障，帶有流量控制背壓；對端重置流時立即中止業務側。
- 透過 `hio_signal::ShutdownFlag` 與 `watch_ctrl_c` 提供的 Ctrl+C/SIGTERM 閂鎖優雅停機，等待在途連線在排空視窗內結束。

## 使用

以下範例對應 `examples/hello.rs`。

```rust
use hio::{Runtime, rt::current_net_core, signal::ShutdownFlag};
use hio_srv::{Response, Router, Server};

fn main() -> hio::IoResult<()> {
  let rt = Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { Response::ok("hello") })
      .get("/health", || async { Response::ok("ok") });
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .with_shutdown_flag(ShutdownFlag::new())
      .serve(app)
      .await
  })
}
```

本 crate 只提供顯式接收驅動的 `Server::on` 與 `Server::with_listener`。隱式取當前運行時的 `bind` 與 `with_ctrl_c` 由門面 [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md) 提供，避免協議套件反向依賴門面。

## 介面

- `Router`：`new`、`with_state`、`route`、`get`、`post`、`put`、`delete`、`patch`、`head`、`nest`、`merge`、`layer`。
- `Server`：`on`、`with_listener`、`cfg`、`with_shutdown_flag`、`with_alt_svc`、`with_tls`、`local_addr`、`serve`、`serve_h3`。
- `H3Cfg`：`new`、`with_qpack`；`serve_h3` 的 QUIC 端點與 QPACK 表參數，連線上限與逾時統一取自 `SrvCfg`。
- `Response`：`new`、`ok`、`text`、`from_vec`、`header`、`set_cookie`、`with_alt_svc`、`stream`、`stream_deferred`、`no_compress`、`on_stream_done`。
- `CompressCfg`：`new`、`disabled`、`with_enabled`、`with_min_len`、`with_pref_li`、`with_stream_batch_max`、`with_req_decompress`、`with_zstd`、`with_br`、`with_gzip`；透過 `SrvCfg::with_compress` 安裝。
- `CompressLayer`：`new`、`with_cfg`、`with_stack`；路由級壓縮策略層，可覆蓋某一子樹的壓縮設定，也可掛載由自訂 `Codec` 組成的靜態 `CodecStack`。
- `StreamBody`、`ChunkTx` 與完成回調：`channel`、`deferred`、`on_done`、`send`、`try_send`、`write_head`、`release_head`、`closed`；延遲發標頭前仍可呼叫 `header`、`set_cookie` 與 `set_status`，串流結束時向回調傳遞 `StreamDone` 與 `StreamOutcome`。
- `Layer` 與 `Service`：中間件合約，按值包裝內層服務。
- `Ctx`：`peer`、`method`、`path`、`query`、`body`、`header`、`state`、`param`、`attr`。
- `SrvCfg`：請求標頭與請求主體上限、長連線、單次讀取超時、完整標頭總預算、排空視窗、`with_max_stream_limit` 與 `with_compress`；`with_head_timeout` 設定 `head_timeout` 完整標頭總預算，分別約束 TLS 握手、純文字 HTTP/2 探測、握手後的 preface，以及從首個標頭位元組到完整請求標頭；HTTP/3 的一條請求標頭也受同一預算約束；已建立連線上的 keep-alive 閒置等待仍只受 `read_timeout` 約束。
## 檔案佈局

- `src/server.rs`：`Server` 綁定、監聽、優雅停機與協議分派。
- `src/router.rs`、`src/layer.rs`：泛型路由、方法比對與中間件層。
- `src/ctx.rs`、`src/body.rs`、`src/http.rs`：請求上下文、請求主體與 HTTP 版本等共用類型。
- `src/compress.rs`、`src/compress_layer.rs`：壓縮決策、編碼器池與路由級策略層。
- `src/response.rs`、`src/write.rs`：緩衝回應、`StreamBody`、`ChunkTx` 與寫入標頭屏障。
- `src/h1/`：HTTP/1.1 連線與標頭檢視；分幀語法、欄位切分與 chunked 解碼來自 `hio_http1`，`scan.rs` 只保留服務端專用部分。
- `src/h2/`：HTTP/2 連線與流表，`conn/` 按分派、幀、生命週期、泵與狀態拆分。
- `src/h3/`：HTTP/3 標頭檢視與寫入協程。

## 壓縮

`compress` 特性預設啟用。每個回應依 `Accept-Encoding` 在伺服器偏好 `zstd`、`br`、`gzip` 中協商一種編碼；小於 `min_len` 的回應、已帶編碼、範圍回應、本身已是壓縮格式的媒體類型以及標記 `no_compress` 的回應維持純文字。只要回應進入內容協商（未關閉、偏好表非空、達到 `min_len`、狀態與媒體類型可編碼），無論請求是否有聲明或命中伺服器支援的編碼，都會附上 `Vary: Accept-Encoding`；小於 `min_len`、無法編碼的媒體類型、`no_compress` 與 `disabled()` 則不寫入該欄位。實際壓縮時強 `ETag` 會被弱化。

`CompressLayer` 只改變某一子樹的策略：`CompressCfg::disabled()` 關閉壓縮且不再傳送 `Vary: Accept-Encoding`，`min_len`、`pref_li` 與編碼參數覆蓋伺服器設定。`with_stack` 掛載自訂 `CodecStack`，由該層協商對應編碼並自行編碼緩衝與串流回應，同時弱化強 `ETag` 並標記回應；寫出管線見到已有編碼即跳過，不會二次壓縮；客戶端不接受該編碼而維持純文字時，仍寫入 `Vary: Accept-Encoding`。延遲標頭在釋放前仍可修改狀態與標頭，因此自訂編碼對其原樣透傳：不寫 `Content-Encoding`、不寫 `Vary`、不弱化 `ETag`。

緩衝回應整塊壓縮，壓縮後未變小則回退原文。串流回應每收到一塊就抽空通道、刷出編碼器並立即寫出，小區塊無需等待內部區塊緩衝填滿；延遲標頭串流在發送端已全部關閉時合併為整塊，並寫出精確的 `Content-Length`。

帶有 `Content-Encoding` 的請求主體，在進入 `Ctx::body()` 前解碼。最多接受兩層，依逆序解碼，聲明視窗不超過 8 MiB，解碼輸出不超過 `SrvCfg::max_body_len`。未知或巢狀過多的編碼回傳 `415`，展開超限回傳 `413`，損壞的幀回傳 `400`；HTTP/1.1 出錯後關閉連線，HTTP/2 與 HTTP/3 只重設目前串流。

## TLS

啟用 `tls` 功能後，將 `hio_tls::TlsAcceptor` 傳給 `Server::with_tls`。未啟用時不引入 TLS 依賴。

## HTTP/2

啟用 `h2` 功能。預設構建仍只包含 HTTP/1.1，未啟用時不增加任何依賴。

TLS 連線按 ALPN 分發：協商 `h2` 時進入 HTTP/2 連線，協商 `http/1.1` 或未協商協議時進入 HTTP/1.1，其他協議則直接關閉。服務端以內置常數宣告支援的協議清單：

```rust
// rustls 服務端配置列出本服務支援的 ALPN 協議。
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

純文字連線會偵測 HTTP/2 連線前言，逐位元組比對並在第一個不匹配處停止，因此簡短的 HTTP/1.1 請求無需等待後續位元組即可交由 HTTP/1.1 解析器處理；偵測期間讀取的位元組會原封不動地回傳給該解析器。

處理函式在 HTTP/2 請求中讀到 `Version::Http2`，繼續使用同一套 `Ctx`、`Router`、`Response`、`StreamBody` 與 `ChunkTx`。緩衝回應編碼為一個 `HEADERS` 幀與受流量控制約束的 `DATA` 幀；串流回應在送出標頭前遵守延遲標頭屏障，隨後按對端幀大小與連線、流兩層發送視窗切分每個資料區塊，對端送出 `RST_STREAM` 時立即中止該流，業務側下一次 `ChunkTx::send` 回傳 `StreamClosed`。`SrvCfg::with_max_stream_limit` 設定對外公布的並發流上限。

關閉時連線會送出包含第一個拒絕流編號的 `GOAWAY`，拒絕新流並等待已接受的流完成；流表清空或視窗排空逾時後關閉連線。

## HTTP/3

啟用 `h3` 功能即可接入 QUIC 傳輸與 HTTP/3 協定棧；未啟用時構建結果不包含任何 HTTP/3 或 QUIC 程式碼。

`Server::serve_h3` 會在與 TCP 監聽相同的位址上綁定 UDP 套接字，同時驅動兩種傳輸。HTTP/1.1 與 HTTP/2 連線使用 TCP，QUIC 連線使用 UDP，並轉換為 HTTP/3 請求流。兩種傳輸共用同一個 `Router`、同一個關閉開關，以及同一套 `Ctx`、`Response`、`StreamBody` 與 `ChunkTx`：處理函式讀到 `Version::Http3`，其餘行為與 HTTP/1.1、HTTP/2 完全一致。延遲回應標頭與串流回應主體沿用相同的寫入標頭屏障與取消語義。

任一循環結束時，`serve_h3` 會停止其餘傳輸並回傳導致結束的錯誤。正常關閉與 QUIC 排空完成時回傳 `Ok`。

QUIC 的 TLS 配置必須列出 `hio_h3::ALPN_H3`。客戶端透過 `Alt-Svc` 得知端點後，使用 UDP 連線至相同埠。

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` 與 `Response::with_alt_svc` 會為 HTTP/1.1、HTTP/2 與 HTTP/3 回應追加 `Alt-Svc: h3=":PORT"; ma=86400`。回應已帶有 `alt-svc` 欄位時維持原值，埠為 0 時忽略。若由反向代理終止 QUIC，傳入代理自身的埠即可。

當客戶端對回應流送出 `STOP_SENDING` 時，HTTP/3 寫入協程會立即被喚醒。寫入協程會捨棄回應主體的接收端，業務側下一次 `ChunkTx::send` 隨即回傳 `StreamClosed`，串流 RPC 產生器無需等待一個永遠不會完成的請求。

熱重啟期間，QUIC 端點會將世代與核心編號載入服務端下发的 DCID 中。eBPF `SK_REUSEPORT` 程序會將舊世代的短標頭封包送回持有其金鑰的套接字，而新的 Initial 封包則會遵循當前世代。關閉開關觸發後，舊端點會以第一個拒絕流編號送出 `GOAWAY`，拒絕新請求，並繼續服務所有已接受的流，待端點排空後退出。
