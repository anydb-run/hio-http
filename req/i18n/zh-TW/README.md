# hio_req

hio 的線程本機 HTTP 客戶端。

它把 URL 與連線池、HTTP/1.1 報文、HTTP/2 多路複用、HPACK、DNS、TLS 與 JSON 放在同一層，但每個部件彼此獨立：每條連線只屬於一個核，狀態由 `Rc`、`RefCell`、`Cell` 管理，熱路徑沒有鎖和原子操作。

上層可以像常見客戶端一樣寫 `get`、`post` 與 `.await`，底層仍然複用單核連線池和多路複用連線；中介軟體用 Rust 2024 的 `AsyncFn` 組合，整條鏈在編譯期單態化，不產生 `Box<dyn ...>`。

## 效能評測

${ ./bench.md }

## 核心特點

- 單核無鎖：連線池、流表、流量視窗都依執行緒所有權建模，不跨核共享。
- 連線複用：HTTP/1.1 閒置連線依站點回收，`keep-alive` 回應排空後自動回池；HTTP/2 連線依站點常駐並複用。
- 協議自動協商：TLS 依 `AlpnPolicy` 提供 `h2` 與 `http/1.1`，握手後依 `alpn_protocol` 選擇多路複用或報文連線；明文可直接使用 HTTP/2 前置知識。
- 零複製上傳：`.body_file(file, offset, len)` 在明文或核心轉卸的連線上走 `send_file`；使用者態 TLS 上自動退回加密讀寫，絕不繞過記錄保護。
- 零複製接收：HTTP/2 的 `chunk_managed` 直接回傳池化框架區塊；HTTP/1.1 從連線讀取視窗複製一份後立即歸還視窗。
- 單態化中介軟體：`AsyncFn`、`Next`、`pipe` 與 `Middleware` 組成零裝箱管線，重試、逾時與驗證標頭都在編譯期內聯。
- 嚴格報文防護：衝突的 `Content-Length`、`Transfer-Encoding` 與 `Content-Length` 並存、obs-fold 等請求走私風險都會被拒絕。
- 可選 JSON：只在啟用 `json` 特性時引入 `sonic-rs`，預設建置沒有 JSON 相依。
- 預設內容協商與串流解壓縮：呼叫方未明確宣告 `accept-encoding` 且未使用 `Range`/`HEAD` 時自動發送 `zstd, br, gzip`，回應主體在 `chunk_managed`、`into_buf` 與 `json` 中增量解碼；`auto_decompress(false)` 保留原始壓縮位元組，解壓縮失敗會污染連線而不再放回連線池。`compress` 特性預設開啟。

## 使用與介面

以下範例對應 `examples/req_basic.rs`，在確定性模擬後端上啟動保活伺服器端，依序演示重試中介軟體、驗證標頭中介軟體、執行緒局部 `get`/`post` 與 `into_buf`。

```rust
//! 在確定性模擬後端上運行的 HTTP/1.1 演示。
//!
//! 程式先在程序內啟動保活伺服器端，故意截斷第一個回應讓重試中介軟體有活可幹，
//! 然後分別透過帶型別的客戶端和執行緒局部便捷函數傳送請求。
//! 全程不觸碰真實通訊端，因此在任何平台都能立即跑完。

use std::{
  cell::Cell,
  io::{Error as IoError, ErrorKind, Result as IoResult},
  net::Ipv4Addr,
  rc::Rc,
  time::Duration,
};

use hio_buf::{LocalBuf, LocalBufMut, WriteRentExt};
use hio_exec::{Executor, spawn_local};
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_req::mid::{RetryCfg, bearer_auth_mid, header_mid, retry_mid};
use hio_req::{ClientBuilder, get, install_default_client, post};
use hio_tcp::TcpListener;
use hio_trait::{AsyncReadRent, AsyncWriteRent, Clock, DriverCfg};

/// 演示伺服器端單次讀取的最大位元組數。
const READ_CHUNK: usize = 4096;

/// 連線正常後伺服器端回傳的回應體。
const BODY: &[u8] = b"hello from hio_req";

fn main() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("listener address");
    let first = Rc::new(Cell::new(true));
    let _server = spawn_local(async move {
      loop {
        let Ok((stream, _peer)) = listener.accept().await else {
          return;
        };
        let flag = Rc::clone(&first);
        drop(spawn_local(serve(stream, flag)));
      }
    });

    let client = ClientBuilder::new(Rc::clone(&driver))
      .with_clock(Rc::clone(&driver))
      .build()
      .expect("client");
    let url = format!("http://127.0.0.1:{}/demo", addr.port());

    // 第一個請求遇到被截斷的回應，重試中介軟體另開一條連線後成功。
    let resp = client
      .get(url.clone())
      .send_with(retry_mid(
        RetryCfg::new().with_delay(Duration::from_millis(1)),
      ))
      .await
      .expect("retried request");
    println!("retry status: {}", resp.status());
    let body = resp.into_buf().await.expect("retry body");
    println!("retry body: {}", String::from_utf8_lossy(body.as_slice()));

    // 標頭中介軟體向一般請求注入一個欄位。
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // 便捷路徑使用執行緒局部預設客戶端。
    install_default_client(client);
    let body = get(url.clone())
      .header("x-demo", "convenience")
      .send()
      .await
      .expect("default get")
      .into_buf();
    println!("default get: {}", String::from_utf8_lossy(body.as_slice()));

    let body = post(url)
      .body_buf(b"payload".as_slice())
      .send()
      .await
      .expect("default post")
      .into_buf();
    println!("default post: {}", String::from_utf8_lossy(body.as_slice()));

    // 中介軟體建構函式只是普通值；這一行只演示不持有客戶端也能建構標頭輔助值。
    let _mid = header_mid("x-example", "value");
  });
}

/// 繼續讀取更多位元組寫入 `buf`，輸入結束時回傳 `false`。
async fn fill<S: AsyncReadRent>(stream: &mut S, buf: &mut Vec<u8>) -> bool {
  let chunk = LocalBufMut::with_cap(READ_CHUNK);
  let (res, chunk) = stream.read(chunk).await;
  match res {
    Ok(0) => false,
    Ok(cnt) => {
      buf.extend_from_slice(&chunk.as_slice()[..cnt]);
      true
    }
    Err(_) => false,
  }
}

/// 讀取一個請求標頭並回傳其長度。
async fn read_head<S: AsyncReadRent>(stream: &mut S, buf: &mut Vec<u8>) -> IoResult<usize> {
  loop {
    if let Some(pos) = buf.windows(4).position(|win| win == b"\r\n\r\n") {
      return Ok(pos + 4);
    }
    if !fill(stream, buf).await {
      return Err(IoError::from(ErrorKind::UnexpectedEof));
    }
  }
}

/// 服務保活請求；第一個回應故意截斷。
async fn serve<S: AsyncReadRent + AsyncWriteRent>(mut stream: S, first: Rc<Cell<bool>>) {
  let mut buf = Vec::new();
  loop {
    let Ok(head_end) = read_head(&mut stream, &mut buf).await else {
      return;
    };
    buf.drain(..head_end);
    if first.replace(false) {
      let _ = stream
        .write_all(LocalBuf::from_static(b"HTTP/1.1 200 OK\r\nContent-Len"))
        .await;
      return;
    }
    let mut out = format!(
      "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nX-Demo: yes\r\n\r\n",
      BODY.len()
    )
    .into_bytes();
    out.extend_from_slice(BODY);
    if stream
      .write_all(LocalBuf::copy_from_slice(&out))
      .await
      .0
      .is_err()
    {
      return;
    }
    let _ = stream.flush().await;
  }
}
```

## 特性閘控

預設不啟用任何可選相依。

- `json`：啟用 `sonic-rs` 編解碼，增加 `.json_body()`、`Response::json()` 與 `DefaultResponse::json()`。
- `tls`：啟用 `hio_tls`、`rustls` 與 `webpki-roots`，新增 HTTPS、內建 Mozilla 根憑證、ALPN 協商、`ClientBuilder::with_tls_cfg` 與 `with_root_cert`。

kTLS 沒有獨立的 `hio_req` 特性：它由依賴圖中的 `hio_tls/ktls` 決定。`Client::ktls_conn_cnt()` 與 `user_tls_size()` 回報閒置連線的卸載狀況。

在 `Cargo.toml` 的相依項裡依需求開啟，例如同時啟用 JSON 與 TLS：`features = ["json", "tls"]`。

## 客戶端

`ClientBuilder::new(driver)` 接收一個驅動，建置後得到可複製的 `Client`。複製只增加一次引用計數，所有句柄共享連線池、解析器與 TLS 設定。

`Client<D, C = SystemClock>` 與 `ClientBuilder<D, C = SystemClock>` 的時鐘是泛型參數，預設使用系統時鐘。

常用設定：

- `with_timeout(Duration)`：整次請求的預定期限，`.timeout()` 可依請求覆蓋。
- `with_read_timeout(Duration)`：單次讀取閒置超時，預設為 `None`；會覆蓋 TLS 握手、回應標頭與回應主體的分塊接收，每次收到資料時自動重設，HTTP/2 靜默死鎖連線會自動關閉並移除，`.read_timeout()` 可針對個別請求進行覆蓋。
- `with_pool_cfg(PoolCfg)`：每個站點與全域的閒置連線上限、閒置存活時間。
- `with_alpn(AlpnPolicy)`：`Http1Only`、`Auto` 或 `H2PriorKnowledge`。
- `with_max_redirect(u32)`：預設 5；設為 0 時不跟隨重定向。
- `with_resolver(Resolver)`：取代預設 DNS 解析器（預設透過 `load_system_cfg` 載入系統 DNS 設定）。
- `with_clock<C2: Clock + 'static>(Rc<C2>)`：取代用於閒置時間戳記的時鐘，並將建構器的時鐘參數改為 `C2`；確定測試中會傳入模擬驅動。
- `with_tls_cfg(ClientConfig)`：使用呼叫方自行組建的完整 rustls 設定（取代內建根憑證）；組建時仍會覆蓋 `alpn_protocols` 並啟用流量金鑰擷取。
- `with_root_cert(der)`：在內建的 Mozilla 根憑證（`webpki-roots`）基礎上新增一個 DER 信任錨。

預設會啟用內建的 Mozilla 根憑證（`webpki-roots`），直接請求常見的 HTTPS 網站無需額外設定；如需使用自簽或私有 CA，可呼叫 `.with_root_cert(der)` 新增信任錨，或透過 `.with_tls_cfg(cfg)` 完全自訂設定。

```rust
// 直接使用內建根憑證存取網際網路 HTTPS；如需私有 CA，可再呼叫 .with_root_cert(der) 新增信任錨
let client = hio_req::ClientBuilder::new(driver.clone())
  .with_timeout(std::time::Duration::from_secs(30))
  .build()?;

let resp = client
  .post("https://example.com/api")
  .header("accept", "application/json")
  .body_buf(b"payload".as_slice())
  .send()
  .await?;
```

`Client` 提供 `get`、`post`、`put`、`delete`、`head`、`patch`、`options` 與 `request(method, url)`。`RequestBuilder<'a, D, C>` 的所有方法皆為鏈式，URL 與欄位使用 `Cow` 借用呼叫方的輸入：

- `header(name, value)`：新增欄位，名稱統一轉為小寫；名稱與值可借用 `&str`，欄位不超過 8 個時會以內聯方式儲存。
- `body_buf(impl IoBuf)`：複製可見前綴為記憶體體。
- `body_local(LocalBuf)`：直接移交記憶體體，不再複製。
- `body_file(file, offset, len)`：以檔案區間作為請求體。
- `timeout(Duration)`：覆蓋本次請求期限。
- `read_timeout(Duration)`：覆蓋本次請求的讀取閒置超時。
- `json_body(&T)`：序列化為 JSON 體並設定內容類型。
- `send()`：走預設管線傳送。
- `send_with(mid)`：在 `Client::execute` 外面再包一層中介軟體。
- `into_request()`：只解析 URL 並回傳 `Request`，便於自訂服務組合。

`Response` 公開：

- `status()`：`StatusCode`，可讀取 `as_u16()` 與 `reason()`，並使用 `is_success()` / `is_bodyless()` 判斷其類別。
- `header(name)`：依名稱查找到第一個欄位，大小寫不敏感。
- `header_li()`：回傳一個以線程順序遍歷所有欄位的零配發迭代器。
- `chunk_managed()`：回傳下一個 `LocalBuf` 分片，結束時回傳 `None`。
- `into_buf()`：將剩餘的回應主體彙整至一個 `LocalBuf`。預設情況下，客戶端的回應已持有完整的回應主體，其 `into_buf()` 會同步回傳緩衝區，不再包裝 `Result`。
- `json::<T>()`：把剩餘回應體解碼為 JSON。
- `read_timeout()` / `set_read_timeout(Option<Duration>)`：讀取或動態調整後續回應主體接收的閒置超時。

請求主體、方法、狀態碼的類型分別為 `Body`、`Method`、`StatusCode` 與 `HeaderPair`；`Method` 與 `StatusCode` 來自 `hio_http_base::vocab`，與伺服器共用同一組定義。擴展方法可使用 `custom_method(name)`，依照 RFC 9110 的 token 語法進行驗證，並回傳方法變體與原始 token；建構器的 `method(name)` 則直接替換方法。

## 中介軟體

中介軟體基於 `AsyncFn`：服務是任意 `AsyncFn(Request) -> Result<Response>`，中介軟體是 `AsyncFn(Request, Next<&S>) -> Result<Response>`。`pipe` 組合兩者，`Middleware` 把組合結果繼續包裝，整條鏈沒有動態分派。

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

需要保存設定的中介軟體用 `Mid` 實作：它的 `run` 方法把內部服務作為泛型參數，因此輔助函數不必命名具體服務型別，仍然完全單態化。

- `retry_mid(RetryCfg)`：僅重試冪等方法；預設重試兩次。`RetryCfg` 支援 `with_max_retry`、`with_delay` 與 `with_backoff`，內建的判定邏輯會覆蓋 `UnexpectedEof`、連線重置、斷管與超時。回應主體無法重放的請求（例如已開啟的檔案）不會重試。
- `timeout_mid(Duration)`：單次嘗試的期限，逾時回傳 `ReqError::Timeout`。
- `header_mid(name, value)`：缺少該欄位時注入。
- `bearer_auth_mid(token)`：注入 `authorization: Bearer <token>`。

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` 接入原始 `AsyncFn` 中介軟體，`Middleware::with_mid` 接入 `Mid` 建構函式，兩者可以交替鏈式組合。

## 執行緒局部預設客戶端

`install_default_client(client)` 把一個具體客戶端安裝到當前執行緒，`clear_default_client()` 清除。之後可以直接呼叫自由函數，不必明確持有客戶端：

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

自由函數包括 `get`、`post`、`put`、`delete`、`head`、`patch`、`options` 與 `request(method, url)`，回傳 `DefaultRequestBuilder`，送出後會取得 `DefaultResponse`。預設槽位使用 `thread_local! { LazyCell<RefCell<Option<...>>> }` 儲存，未使用時不會進行配發。

這條便捷路徑需要擦除具體驅動型別，因此每次呼叫裝箱一個本地 future；帶型別的 `Client` 與整個中介軟體管線保持零裝箱。未安裝客戶端時傳送回傳 `ReqError::NoDefaultClient`。

## 連線複用與協議協商

HTTP/1.1 連線會依網站存入 `ConnPool`。當回應主體完全讀空且 `keep-alive` 有效時，租約會透過 `mark_reusable` 歸還至連線池；若請求標頭包含 `Connection: close`，即使回應宣稱維持持久連線也不會歸還至連線池，而是提前捨棄；發生協議錯誤或超時的連線會直接關閉。執行器上的 1 Hz 回收鉤子會清理過期的閒置連線，`Client::idle_conn_cnt()`、`idle_site_cnt()` 可用來觀察連線池狀態；`h2_conn_cnt`、`buf_live_block_cnt`、`buf_pool` 與 `driver` 則是其餘的觀察入口。

HTTP/2 連線依網站儲存在單核心映射中，同一連線上的多個請求各自持有獨立的 `H2Stream`。連線收到 `GOAWAY`、傳輸失敗或關閉後，下一次查找會將其移除並依需求建立新連線；映射設有網站上限，超過時先淘汰不可用的連線。並行流數量依 RFC 9113 §5.1.2 統計在冊流：本端已發送 `END_STREAM` 的流仍視為 half-closed，會佔用對端名額直到回應方向也結束。`1xx` 中間回應會被捨棄且不計入並行上限，帶有 `END_STREAM` 的 `1xx` 與超過 8 個的 `1xx` 都視為流錯誤並重設；`te` 僅在值為 `trailers` 時轉發，其餘連線相關欄位不上線。已關閉流上遲到的 `DATA` 仍計入連線視窗，其額度與正常接收路徑一樣，以半視窗為單位批量歸還，不會逐幀放大 `WINDOW_UPDATE`。

選擇協議時：

- 明文加 `H2PriorKnowledge`：直接拆分 `TcpStream`，傳送 HTTP/2 前置知識。
- 明文加其他策略：使用 HTTP/1.1。
- TLS：握手後讀取 ALPN；協商出 `h2` 即拆分 TLS 流進入 HTTP/2，`H2PriorKnowledge` 未協商出 `h2` 時直接傳回協議錯誤，其他策略則回退至 HTTP/1.1。

URL 主機是 IPv4 或 IPv6 字面量時直接連線，不發起 DNS 查詢；其他主機依 RFC 8305 的 Happy Eyeballs v2 處理：並行查詢 AAAA 與 A，依族交錯排序，每隔 250 毫秒發起下一個連線，首個成功者勝出並取消其餘嘗試。某一族查詢失敗或為空都不會拖住另一族。

重定向預設最多 5 跳，支援 301、302、303、307、308。303 與 301/302 的非冪等請求會轉為 `GET` 並捨棄請求體，同時刪掉描述該請求體的欄位；307/308 保留方法與可重放的請求體，無法重放時原樣回傳回應。相對 `Location` 依 RFC 3986 合併，`#fragment` 這類僅片段引用保留當前路徑與查詢串，跨來源跳轉會刪除 `authorization`、`cookie`、`proxy-authorization` 與舊 `host` 欄位。跳數用盡時回傳 `ReqError::TooManyRedirect`；把 `with_max_redirect` 設為 0 則不跟隨，直接回傳 `3xx` 回應。

## 檔案結構

- `src/client/`：客戶端、建構器、請求與回應、預設客戶端與協定分發。依職責拆為 `mod.rs`（客戶端核心與協定分發）、`builder.rs`（客戶端策略與 TLS 設定）、`h2_pool.rs`（多路複用連線表與閒置清理）、`request.rs`（請求模型與建構器）、`response.rs`（回應標頭與串流式回應主體）、`conn.rs`（傳輸與連線租約）、`redirect.rs`（重新導向重播）、`default.rs`（執行緒本機預設客戶端）。
- `src/mid.rs`：`AsyncFn` 中介軟體、`Next`、`pipe`、`Middleware` 與重試、逾時、標頭注入。
- `src/auth.rs`：URL 解析與 24 位元組內聯 authority。
- `src/pool/`：依站點與總量控制的閒置連線池與回收鉤子，分為 `mod.rs`（策略）、`inner.rs`（站點表與 LRU 堆疊）、`lease.rs`（連線池句柄與租約）、`reclaim.rs`（回收鉤子）。
- `src/h1/`：HTTP/1.1 標頭檢視、區塊讀取與請求編碼，分為 `scan.rs`、`head.rs`、`conn.rs`、`encode.rs`；通用語法與讀取視窗來自 `hio_http1`，`scan.rs` 僅保留 HTTP/1.1 特化的薄封裝。
- `src/h2/`：HTTP/2 客戶端多路複用、雙向流量控制、流狀態機與連線入口，分為 `head.rs`、`state.rs`、`proto.rs`、`pump.rs`、`conn.rs`、`stream.rs`；框架編解碼與常數來自 `hio_h2::frame`。
- `src/error.rs`：統一的 `ReqError`，相依錯誤透明轉發。
- `tests/client.rs`：HTTP/1.1、HTTP/2、檔案上傳、重定向、JSON、中介軟體、預設客戶端與 TLS 端到端用例。
- `tests/read_timeout.rs`：讀取閒置超時、慢速流重設、大型主體截斷、重新導向繼承與 HTTP/2 多路複用僵屍連線驅逐用例。
- `tests/h1.rs`：HTTP/1.1 報文掃描與標頭解析用例。
- `tests/h2.rs`：HPACK 編解碼、框架狀態機、流量控制、取消與喚醒迴歸用例。
- `tests/pool.rs`：連線池租約、站點上限與回收用例。
- `tests/miri_mem.rs`：取消、半包重試、百流取消、回收歸零與千連線密度審計。

## 測試

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` 的模擬部分在 Miri 的 Tree Borrows 與嚴格來源檢查下運行；真實回環部分在 Linux 與 macOS 上建立一千條保活連線，印出 `ktls_cnt`、`user_tls_size`、`rss_delta_kb` 與 `kb_per_conn`，並校驗描述子數量回到起點。Linux 啟用 `ktls` 且核心已載入 `tls` 模組時，`ktls_cnt` 應為 1000、`user_tls_size` 應為 0；否則退回使用者態 TLS，每連線占用低於 2 KB。

## 效能評估明細

${ ./bench/detail.md }
