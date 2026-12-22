[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![简体中文](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio クライアントとサーバーで共通の HTTP/2 線形式プリミティブ。

両者が一致させておくべき部分をまとめています：RFC 7541 HPACK、RFC 9113 フレームのエンコード/デコード、そしてシングルコア上の世代ブロードキャストゲート。バッファは統一して `hio_buf::LocalBuf` を使用し、デコードされたフィールドとフレームペイロードは転送の読み取りウィンドウを指すため、コピーを行いません。各モジュールは独立しており、呼び出し側は必要な部分のみを取り込みます。

## 主な特徴

- HPACK の静的テーブルはコンパイル時に生成されるため、頻繁に使用されるフィールドのエンコードは一度のテーブル参照によるマッチングだけで済み、スキャンもメモリ割り当ても行いません。
- Huffman テーブルは `hio_http_base` から取得します。デコードでは 12 ビットの高速テーブルで一度に 1〜2 シンボルを解読し、長いコードは仕様のビット単位デコードにフォールバックします。パディングビット、埋め込み EOS、展開上限はすべて検証されます。
- 動的テーブルはエントリのバイトを 1 つの `LocalBufMut` に集約し、記述子のみにリングインデックスを維持します。名前のハッシュチェーンにより、完全一致と名前のみマッチのいずれも 1 回の走査で済みます。
- デコーダは呼び出し側の上限を超えてもヘッダーブロック全体を読み込み、共有動的テーブルが相手側と同期することを保証します。上限超過は該当ストリームのみを失敗させます。
- フレームリーダーは同じ読み取りウィンドウを再利用し、完全なフレームは直接ウィンドウビューに分割します。小規模フレームでも読み取り回数は増えず、個別の割り当ても行われません。
- 世代ブロードキャストゲートは `Cell<u64>` で世代を記録します。待機者はまず世代を書き替えてから登録するため、チェックと登録の間に発生した状態変化によるウェイクアップが失われることはありません。
- 各待機は独立したノードを保持し、同じタスクウェイクアップを共有する複数の待機が互いをウェイクアップしたりキャンセルしたりすることはありません。
- `hio_buf`、`hio_sync`、`hio_trait` のみに依存し、特定の転送やイベントループにバインドしません。

## 使用方法

3 つのモジュールは個別に導入できます。フレームを 1 つ読み込むには：

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx は任意の AsyncReadRent 転送。
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind、frame.flag、frame.id、frame.payload
}
```

リクエストヘッダーブロックをデコードするには：

```rust
use hio_h2::hpack::HpackDecoder;

// raw は完全なヘッダーブロックの LocalBuf。
let mut dec = HpackDecoder::new();
// max_list_size は RFC 9113 6.5.2 の header list size。
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name と field.val は LocalBuf ビュー。
  }
}
```

フィールドを 1 つエンコードするには：

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

共有状態の変化を待機するには：

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## インターフェース

- `frame`：`Frame` と `FrameReader`、`read_frame`、`read_frame_bounded`、`body_range`、`read_u32`、`frame_buf`、`head_buf`、`data_head`、`goaway_payload`、`setting_frame`、およびフレームタイプ、フラグ、エラーコード、設定識別子、サイズ定数。
- `head`：`PendingHead`、`HeadFragErr`、`MAX_EMPTY_FRAG` を用い、バイト上限と空フレームの予算に従って、`CONTINUATION` にまたがるヘッダーブロックを逐次結合する。
- `hpack`：`HpackEncoder`、`HpackDecoder`、`DecodedBlock`、`HpackField`、`HpackError`、`MAX_DYNAMIC_TABLE_SIZE`、`ENTRY_OVERHEAD`、トレーラー検証の `trailer_ok`。Huffman のエンコード/デコードは `hio_http_base` から再エクスポートされます：`huffman_encode`、`huffman_encode_into`、`huffman_len`、`huffman_decode`。
- `gate`：`Gate::new`、`ver`、`bump`、`wait`。
- `mux`：クライアントとサーバーで共有する接続のマルチプレックス状態マシン（`conn::{Conn, Slot, Role, Fail}`）、受信ウィンドウとクレジット計量（`flow::{ConnFlow, StreamFlow}`）、ストリーム識別子空間（`id::StreamId`）、送信フレームキュー（`out::{Out, MAX_PENDING_CTRL}`）、一括書き出しタスク（`pump::{Writer, write_pump}`、`Unsupported` 時の自動順次フォールバックに対応）、およびフロー制御による本文送信（`send::{Env, SendSlot, SendEnd, send_body}`）。
