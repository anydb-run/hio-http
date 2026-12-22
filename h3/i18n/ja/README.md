# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) のトランスポート層を基盤とする HTTP/3 と QPACK。

この crate は RFC 9114 のフレーム・制御フロー・双方向リクエストフロー、および RFC 9204 QPACK の静的テーブルと同一接続内の全リクエストで共有される有界動的テーブルを実装する。接続ごとに 1 本の QUIC 接続のみを使用し、すべてのフローは所属するコア上に留まり、リクエストパスには `Arc`・ロック・`dyn` オブジェクト・箱詰め future が存在しない。

## パフォーマンス評価

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) のデュアルスタックサーバーでエンドツーエンド比較を行う。ローカルで実行し、ターミナルの数値はすべて実測値：

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## 主な特徴

- RFC 9114 の `DATA`、`HEADERS`、`CANCEL_PUSH`、`SETTINGS`、`PUSH_PROMISE`、`GOAWAY`、`MAX_PUSH_ID` フレームを実装。
- 制御フローの先頭フレームは必ず `SETTINGS` であり、重複する重要な単方向フローを拒否し、`GOAWAY` のフロー番号に基づいて新規リクエストを拒否する。
- クライアントは `MAX_PUSH_ID` を宣言しない。`PUSH_PROMISE` を受信した場合やプッシュフローが到着した場合は `H3_ID_ERROR` で接続を閉じる。サーバーは `PUSH_PROMISE` を受信しても `H3_FRAME_UNEXPECTED` で拒否する。
- 未知のフレームタイプ・GREASE フレームタイプ・未知の設定項目は安全に無視する。HTTP/2 で予約されたフレーム番号は `H3_FRAME_UNEXPECTED` で拒否する。
- QPACK 静的テーブル・接頭辞整数・[hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) で共有される Huffman 文字列・エンコーダー/デコーダー単方向フロー・動的テーブルへの挿入・複製・リング淘汰・セグメント確認・フローキャンセル・挿入カウント増加。Huffman 以外の長いフィールド名とフィールド値は HEADERS フレームバッファを直接参照し、フィールドごとにコピーしない。
- フィールドセグメントに必要な挿入カウントが未達の場合、相手方のエンコーダーフローを待ち、エントリ到着時点で即座にデコードする。宣言済みブロッキングフロー上限に制約される。
- エンコーダはセグメントの ACK に従って受信済み挿入カウントを進め、そのカウントが動的テーブルエントリウィンドウを使い切った後は動的テーブルへの挿入を停止します。Required Insert Count が相手側によってラップアラウンド値として読み取られることはありません。
- サーバーとクライアントの接続タイプは、リクエストヘッダー・ストリーミングリクエストボディ・トレーラー・ストリーミングレスポンス・`GOAWAY` を提供する。
- サーバーはリクエストフローごとにリクエストヘッダーを個別解析するため、遅延ヘッダーがその後 accept されたフローをブロックしない。
- 読み込み完了前のリクエストボディまたはレスポンスボディが破棄された場合、相手方に `STOP_SENDING` を送信し、フローと接続フロー制御の割当を解放する。
- `read_timeout` は単方向フローハンドシェイクとリクエスト/レスポンスフローの 1 回読み込みのみを制約する。確立済みの制御フローと QPACK フローは長期間サイレントでいられるため、接続アイドルタイムアウトではない。
- `head_timeout` は、完全なヘッダーが読み込み開始（初バイト待機含む）からフィールドデコード完了までの総時間を制約する。QPACK ブロッキング待ちを含む。遅延またはブロッキングされたヘッダーがヘッダータスクを長期間占有しない。ボディ読み込みは引き続き `read_timeout` のみで制約される。
- レスポンス書き込みは次のチャンクを待つと同時に相手方 `STOP_SENDING` を監視し、フローキャンセル時にプロデューサーを即座にウェイクして終了させる。
- リクエストヘッダーは RFC 9114 に従い検証する。ヘッダー名は小文字、フィールド値は SP/HTAB での先頭・末尾禁止、疑似ヘッダーは通常フィールドより前に配置、疑似ヘッダーの重複禁止、ホップバイホップフィールド禁止、`content-length` チェック。

## 使用

完全な実行サンプルは `examples/echo.rs` を参照。自己署名 QUIC エンドポイントを起動し、1 リクエストを処理してレスポンスを出力する。

サーバーは QUIC ハンドシェイク完了後：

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

クライアント：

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

QUIC の TLS 設定では `alpn_protocols` に `hio_h3::ALPN_H3` を記載必須。

## インターフェース

- `H3ServerConn`：`accept`、`accept_request`、`take_request`、`goaway`、`goaway_with`、`accepted_max`、`stop`、`finish`、`close`、`peer_setting`、`peer_addr`、`fail`。
- `H3ClientConn`：`connect`、`request`、`open_request`、`goaway_id`、`peer_setting`、`conn`。
- `H3Request`：`peer`、`head`、`body`、`send`、`into_part`。
- `RequestBody`：`next_chunk`、`read_all`、`trailer_li`、`content_length`。
- `ResponseWriter`：`write_head`、`write_data`、`write_chunk`、`finish`、`reset`、`stopped`、`fail`。
- `H3ResponseReader`：`recv_head`、`next_chunk`、`read_all`、`cancel`、`trailer_li`。
- `H3Response`：`status`、`header_li`、`body`、`trailer_li`。
- `H3ConnCfg`：`max_head_len`、`max_header_cnt`、`max_body_len`、`read_timeout`、`head_timeout`、`qpack_max_table_capacity`、`qpack_blocked_stream`。
- `H3Setting`：相手方 `SETTINGS` フレームの設定。
- `QpackEncoder` と `QpackDecoder`：`new`、`encode`、`decode`、`feed_encoder`、`feed_decoder`、`take_pending`。
- `DynTable`、`STATIC_TABLE`、`static_entry`：動的テーブルと RFC 静的エントリ。
- `HeaderField`、`RequestHead`、`ResponseHead` と `validate_field`：デコード後のヘッダー型とフィールド構文の検証。
- `response_from_field` と `trailer_from_field`：応答ヘッダーセグメントとトレーラーセグメントを解析し、各フィールドは文法スキャンを1回だけ実行します。`content-length` も同じスキャン内で解析されます。
- `Error`、`Result`、`code` と `ALPN_H3`：エラー型とプロトコル定数。
