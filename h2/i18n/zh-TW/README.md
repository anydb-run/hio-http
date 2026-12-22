[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![簡體中文](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio 客戶端與伺服器端共用的 HTTP/2 線格式原語。

它把雙方必須保持一致的部分放在一起：RFC 7541 HPACK、RFC 9113 框架編解碼，以及單核上的代次廣播閘。緩衝區統一使用 `hio_buf::LocalBuf`，解碼出的欄位與框架負載指向傳輸讀取視窗，不再複製。模組彼此獨立，呼叫方只引入需要的部分。

## 核心特點

- HPACK 靜態表在編譯期生成，常用欄位編碼只需一次查表配對，不掃描、不分配。
- Huffman 表來自 `hio_http_base`；解碼用 12 位快表一次解出一到兩個符號，長碼回退到規範逐位解碼；填充位、內嵌 EOS 與展開上限都會被校驗。
- 動態表將條目位元組集中於一個 `LocalBufMut` 中，僅為描述符維護環形索引；名稱雜湊鏈讓精確匹配與僅名稱匹配都只需一次遍歷。
- 解碼器即使超過呼叫方上限也會消費完整標頭區塊，確保共享動態表與對端同步；超限僅讓對應流失敗。
- 幀讀取器複用同一個讀取視窗，完整幀直接切分為視窗視圖，小幀不增加讀取次數，也不單獨分配。
- 代次廣播閘門以 `Cell<u64>` 記錄代數；等待者先取代數再註冊，檢查與註冊之間發生的狀態變化不會遺失喚醒。
- 每次等待持有獨立節點，共享同一任務喚醒器的多個等待不會互相喚醒或取消。
- 僅依賴 `hio_buf`、`hio_sync` 與 `hio_trait`，不綁定具體傳輸或事件迴圈。

## 使用

三個模組可單獨引入。讀取一幀：

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx 為任意 AsyncReadRent 傳輸。
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind、frame.flag、frame.id 與 frame.payload
}
```

解碼請求標頭區塊：

```rust
use hio_h2::hpack::HpackDecoder;

// raw 為完整的標頭區塊 LocalBuf。
let mut dec = HpackDecoder::new();
// max_list_size 即 RFC 9113 6.5.2 的 header list size。
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name 與 field.val 為 LocalBuf 視圖。
  }
}
```

編碼一個欄位：

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

等待共享狀態變化：

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## 介面

- `frame`：`Frame` 與 `FrameReader`、`read_frame`、`read_frame_bounded`、`body_range`、`read_u32`、`frame_buf`、`head_buf`、`data_head`、`goaway_payload`、`setting_frame`，以及幀類型、標誌、錯誤碼、設定標識與尺寸常量。
- `head`：`PendingHead`、`HeadFragErr` 與 `MAX_EMPTY_FRAG`，按位元組上限與空幀預算增量拼接跨 `CONTINUATION` 標頭區塊。
- `hpack`：`HpackEncoder`、`HpackDecoder`、`DecodedBlock`、`HpackField`、`HpackError`、`MAX_DYNAMIC_TABLE_SIZE` 與 `ENTRY_OVERHEAD`，拖尾段校驗 `trailer_ok`，Huffman 編解碼由 `hio_http_base` 重新匯出：`huffman_encode`、`huffman_encode_into`、`huffman_len`、`huffman_decode`。
- `gate`：`Gate::new`、`ver`、`bump` 與 `wait`。
- `mux`：客戶端與伺服器端共用的連線多路複用狀態機（`conn::{Conn, Slot, Role, Fail}`）、接收視窗與信用計量（`flow::{ConnFlow, StreamFlow}`）、流識別空間（`id::StreamId`）、出站幀佇列（`out::{Out, MAX_PENDING_CTRL}`）、批次寫出任務（`pump::{Writer, write_pump}`，支援 `Unsupported` 自動順序回退）與流控正文傳送（`send::{Env, SendSlot, SendEnd, send_body}`）。
