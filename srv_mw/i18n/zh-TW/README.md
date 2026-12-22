[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![簡體中文](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv) 的通用 HTTP 中間件：可信客戶端 IP、CORS、請求體大小限制與請求耗時日誌。

中間件只讀取請求標頭、連接對端與請求屬性，不識別 RPC 分幀、裝置 Cookie 與驗證碼，因此一般伺服器應用程式與 RPC 核心可以共用同一套層。

## 功能

- `RealIp` 會依序從 `CF-Connecting-IP`、`X-Real-IP`、`X-Forwarded-For` 的最後一項解析客戶端位址，支援 `ip:port` 與 `[ipv6]:port`。只有在明確啟用信任時才會讀取代理標頭；單一值標頭必須恰好出現一次且能完整解析，若重複或包含逗號即被拒絕。依上述順序，第一個存在的標頭獨佔解析；若無候選標頭或該標頭無法解析，則回落到連接對端。需要單獨解析標頭時，呼叫 `RealIp::parse_head`。
- `set_real_ip` 將已解析的 `IpAddr` 寫入請求屬性，`real_ip_of` / `real_ip_of_attr` 讀取並在無法取得時回落到對端。`Ip` 將位址包裝成請求值。
- `Cors` 會以 `204` 回應包含 `Access-Control-Request-Method` 的預檢 `OPTIONS` 請求，並公開允許的方法與請求標頭；一般 `OPTIONS` 請求則照常進入路由；`Cors::new` 預設允許任何來源且不附憑證，回應因此載入 `*` 且不含憑證欄位，憑證需透過 `with_credential(true)` 明確啟用，啟用後通配策略會回顯請求來源而非 `*`。依賴請求來源的策略，即使請求未附來源，仍會始終送出 `Vary: Origin`。重複的 `Origin` 會被拒絕：既不參與預檢，也不會回顯。`CorsOrigin` 支援任何來源、回顯來源與固定清單。預設請求標頭只允許 `content-type`，其他標頭需透過 `allow_header` 明確追加。
- `BodyLimit` 在宣告的長度或已收到的請求體超過限制時，以 `413` 拒絕。
- `TraceLog` 透過 `log` 在 `hio_srv_mw::trace` 目標上輸出方法、路徑、最終狀態碼、解析後的客戶端地址與耗時，並以結構化 kv 附上回應位元組數 `byte` 及非正常流結束原因 `outcome`。對非流式緩衝回應，`byte` 在中間件返回時取 `Response::body_len`，早於伺服器端內建壓縮及 `CompressLayer::new` / `with_cfg` 在寫出階段的編碼；若使用自訂堆疊 `CompressLayer::with_stack` 並希望計入緩衝回應編碼後的長度，應將 `CompressLayer::with_stack` 置於 `TraceLog` 內層。對一般流式與延遲寫出標頭的回應，日誌延後到流結束或中斷後發出，耗時、狀態碼與 `byte` 均按壓縮後的實際線上寫出位元組記錄；日誌級別依狀態碼與流結束原因自動取 `Info`、`Warn`（4xx 或 `aborted`）或 `Error`（5xx 或 `io_err`），目標未開啟 `Error` 時不測量耗時。

## 使用

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // 需附憑證的來源與驗證碼標頭，必須明確放行
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // 後註冊的層位於外層，RealIp 先解析地址，TraceLog 才能記錄真實客戶端 IP
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

這些層也可以直接掛載到 `hio_srv` 的路由器上。

`Ip` 透過提取器接入 RPC 核心：

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## 介面

- `RealIp`：`new`、`trusted`、`with_trusted`、`parse_head`，實作 `Layer`。
- `set_real_ip`、`real_ip_of`、`real_ip_of_attr`：類型化的寫入與讀取函式；屬性鍵為內部常數，只能存入 `IpAddr`。
- `Ip`：`get`，以及公開的地址欄位；實作 `hix::Extract`，業務函數以 `Ext<Ip>` 接收。
- `Cors` 與 `CorsOrigin`：`new`、`with_origin`、`allow_method`、`allow_header`、`with_credential`、`with_max_age`。
- `BodyLimit`：`new`。
- `TraceLog`：`new`。
