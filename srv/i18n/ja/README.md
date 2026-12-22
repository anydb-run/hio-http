# hio_srv

hio の HTTP サーバーは、デフォルトで HTTP/1.1 を提供し、フィーチャーにより HTTP/2 と HTTP/3 を有効にできます。

リクエストヘッダーは読み取りウィンドウ内でインプレースに解析され、ルーティングとミドルウェアはコンパイル時にジェネリック型として組み合わされます。レスポンスはバッファリングとストリーミングプッシュの両方をサポートします。各接続はそれを受理したコア上に固定され、リクエストパスには `Arc`、ロック、`dyn` オブジェクト、箱詰め future が存在しません。

## 主な特徴

- ゼロコピーのリクエストヘッダー解析：フィールド名と値はいずれも読み取りウィンドウ内のバイトスパンであり、`String` へのコピーは行われません。SIMD スキャン、RFC 9110 トークンテーブル、チャンク化デコードは `hio_http1` に由来し、クライアントと同一のセキュリティカーネルを共有します。
- 厳格なリクエストスミッシング対策：`Content-Length` と `Transfer-Encoding` の併用、重複した長さ、obs-fold、制御文字を拒否し、リクエストヘッダーのサイズとフィールド数を制限します。
- 空のリクエストボディ、`Content-Length` 指定のリクエストボディ、`Transfer-Encoding: chunked` のリクエストボディをサポートし、すべて `LocalBuf` に統一してデコードします。
- `H1Conn` はリクエストボディを `LocalBuf` に一括読み込むことも、チャンク単位で逐次出力することもできます。`Router` のパスはディスパッチ前にリクエストボディ全体を収集するため、ハンドラ関数が受け取るのは常に完全な内容です。
- レスポンスはバッファリングとチャンク単位のストリーミングプッシュをサポートし、ストリーミング送信ハンドルは `ChunkTx` です。
- デフォルトでレスポンス圧縮（`zstd` > `br` > `gzip`）が有効です。HTTP/1.1、HTTP/2、HTTP/3 は同一の決定ロジックを共有し、コアごとにエンコーダを再利用します。`Vary: Accept-Encoding` は自動で補完され、強力な `ETag` は弱体化され、ストリーミングレスポンスは即時フラッシュされます。
- デフォルトで `Content-Encoding` 付きのリクエストボディをデコードします。8 MiB ウィンドウと `SrvCfg::max_body_len` の二重制限を適用し、失敗時はそれぞれ `415`、`413`、`400` を返します。
- `StreamBody::deferred` と `ChunkTx::write_head` によりレスポンスヘッダーの遅延フラッシュをサポートします。同期の `ChunkTx::release_head` は `Drop` ガードで利用され、両者で上位レイヤーにヘッダー書き込みバリアを実装できます。
- 接続への書き込みに失敗した場合はチャネルを即座にクローズし、`ChunkTx` の送信も直ちにエラーになります。`ChunkTx::closed` はスレスuspendして書き込み側のクローズ通知を待機でき、上流タスクを速やかにキャンセルできます。
- `StreamBody::on_done` と `Response::on_stream_done` によりストリーム終了コールバックを登録し、ストリームが正常に完了した、対向側が中断した、または書き込みエラーが発生した際に最終状態・書き込み済みバイト数・`StreamOutcome` を受け取ります。複数回登録した場合は登録順に連鎖的に実行されます。
- サーバーは `hio_srv::conn` ログターゲットに、接続レベルのハンドシェイク、ヘッダー解析のタイムアウト、プロトコルのフレーム分割エラーを記録します。
- ジェネリック `Router` は `route`、`get`、`post`、`put`、`delete`、`patch`、`head`、`nest`、`merge`、`layer` をサポートします。
- オプションの `tls` フィーチャーにより、`hio_tls` をベースにサーバー側のハンドシェイクを完了できます。
- オプションの `h2` フィーチャーにより、HTTP/2 サーバーを提供します：HPACK、マルチプレックスされたストリーム、フロー制御、`PRIORITY` 解析、`PING`、`RST_STREAM`、`GOAWAY`。
- オプションの `h3` フィーチャーにより、`hio_quic` をベースに HTTP/3 サーバーを提供します：RFC 9114 フレーム、RFC 9204 QPACK、同一ポートでの TCP/UDP デュアルスタックリッスン、`Alt-Svc` 発見。このフィーチャーを無効にすると、HTTP/3 や QUIC のコードは一切コンパイルされません。
- TLS 接続は ALPN に基づいて振り分けられます。プレーンテキスト接続ではまず h2c の接続プレフィックスを検出し、HTTP/1.1 リクエストはプレフィックスを待たずに HTTP/1.1 パーサーに渡せます。
- HTTP/2 のストリーミングレスポンスも `ChunkTx` とヘッダー遅延バリアを引き続き使用し、フロー制御によるバックプレッシャーを伴います。相手側がストリームをリセットすると、業務側は直ちに中断されます。
- `hio_signal::ShutdownFlag` と `watch_ctrl_c` による Ctrl+C/SIGTERM ラッチで優雅にシャットダウンし、進行中の接続が排空ウィンドウ内に終了するのを待ちます。

## 使用

以下の例は `examples/hello.rs` に対応します。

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

この crate では、明示的に受信を駆動する `Server::on` と `Server::with_listener` のみを提供します。現在のランタイムを暗黙的に取得する `bind` と `with_ctrl_c` は、プロトコルパッケージがファサードに逆依存するのを避けるため、ファサードの [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md) によって提供されます。

## インターフェース

- `Router`：`new`、`with_state`、`route`、`get`、`post`、`put`、`delete`、`patch`、`head`、`nest`、`merge`、`layer`。
- `Server`：`on`、`with_listener`、`cfg`、`with_shutdown_flag`、`with_alt_svc`、`with_tls`、`local_addr`、`serve`、`serve_h3`。
- `H3Cfg`：`new`、`with_qpack`；`serve_h3` の QUIC エンドポイントと QPACK テーブルのパラメータ、接続上限とタイムアウトはすべて `SrvCfg` から取得します。
- `Response`：`new`、`ok`、`text`、`from_vec`、`header`、`set_cookie`、`with_alt_svc`、`stream`、`stream_deferred`、`no_compress`、`on_stream_done`。
- `CompressCfg`：`new`、`disabled`、`with_enabled`、`with_min_len`、`with_pref_li`、`with_stream_batch_max`、`with_req_decompress`、`with_zstd`、`with_br`、`with_gzip`。`SrvCfg::with_compress` 経由でインストールします。
- `CompressLayer`：`new`、`with_cfg`、`with_stack`。ルーティングレベルの圧縮戦略層で、特定の子ツリーの圧縮設定を上書きしたり、カスタム `Codec` で構成された静的 `CodecStack` をマウントしたりできます。
- `StreamBody`、`ChunkTx` と完了コールバック：`channel`、`deferred`、`on_done`、`send`、`try_send`、`write_head`、`release_head`、`closed`。ヘッダー送信を遅延していても `header`、`set_cookie`、`set_status` は呼び出せます。ストリーム終了時には `StreamDone` と `StreamOutcome` をコールバックに渡しします。
- `Layer` と `Service`：ミドルウェアの契約。値渡しで内層サービスをラップします。
- `Ctx`：`peer`、`method`、`path`、`query`、`body`、`header`、`state`、`param`、`attr`。
- `SrvCfg`：リクエストヘッダーとリクエストボディの上限、コネクション維持、単一読み込みタイムアウト、ヘッダー全体予算、ドレインウィンドウ、`with_max_stream_limit`、`with_compress`。`with_head_timeout` が `head_timeout`（ヘッダー全体予算）を設定し、TLS ハンドシェイク、プレーン HTTP/2 プロブ、ハンドシェイク後の preface、最初のヘッダーバイトから完全なリクエストヘッダーまでの時間をそれぞれ制約します。HTTP/3 の 1 つのリクエストヘッダーも同一予算の制約を受けます。確立済み接続上の keep-aliveアイドル待機は引き続き `read_timeout` のみによって制約されます。
## ファイル構成

- `src/server.rs`：`Server` のバインド、リッスン、優雅なシャットダウン、プロトコル振り分け。
- `src/router.rs`、`src/layer.rs`：ジェネリックルーティング、メソッドマッチング、ミドルウェア層。
- `src/ctx.rs`、`src/body.rs`、`src/http.rs`：リクエストコンテキスト、リクエストボディ、HTTP バージョンなどの共通型。
- `src/compress.rs`、`src/compress_layer.rs`：圧縮の決定ロジック、エンコーダプール、ルーティングレベルの戦略層。
- `src/response.rs`、`src/write.rs`：バッファリングされたレスポンス、`StreamBody`、`ChunkTx`、およびヘッダー書き込みバリア。
- `src/h1/`：HTTP/1.1 接続とヘッダービュー。フレーム化の文法、フィールドの分割、チャンク化デコードは `hio_http1` に由来し、`scan.rs` はサーバー側の特化部分のみを保持する。
- `src/h2/`：HTTP/2 接続とストリームテーブル。`conn/` は割り当て、フレーム、ライフサイクル、ポンプ、状態に基づいて分割される。
- `src/h3/`：HTTP/3 のヘッダービューと書き込みコルーチン。

## 圧縮

`compress` 機能はデフォルトで有効です。各レスポンスは `Accept-Encoding` に基づき、サーバーの優先順 `zstd`・`br`・`gzip` から 1 つのエンコーディングを交渉します。`min_len` 未満のレスポンス、既にエンコード済みのレスポンス、範囲レスポンス、もともと圧縮形式のメディアタイプ、`no_compress` が付いたレスポンスはプレーンテキストのまま保持されます。レスポンスがコンテンツ交渉の対象となる場合（無効化されておらず、優先リストが空でなく、`min_len` に達し、ステータスとメディアタイプがエンコード可能な限り）、リクエスト側がエンコーディングを宣言・一致させたか否かに関わらず `Vary: Accept-Encoding` が付与されます。`min_len` 未満、エンコード不可能なメディアタイプ、`no_compress`、`disabled()` の場合はこのフィールドを書きません。実際圧縮実行時に強力な `ETag` は弱体化されます。

`CompressLayer` は特定の子ツリーの戦略のみを変更します。`CompressCfg::disabled()` は圧縮を無効にし `Vary: Accept-Encoding` も送信しません。`min_len`、`pref_li`、エンコーディングパラメータはサーバー設定を上書きします。`with_stack` でカスタム `CodecStack` をマウントすると、この層が対応エンコーディングを交渉し、バッファリングとストリーミングレスポンスを独自にエンコードすると同時に強力な `ETag` を弱体化してレスポンスにマークを付けます。書き込みパイプラインは既存エンコーディングを検出するとスキップし、二重圧縮は行いません。クライアントがそのエンコーディングを受容せずプレーンテキストのままの場合は、依然として `Vary: Accept-Encoding` を書き込みます。遅延ヘッダーは解放前にステータスとヘッダーを修正できるため、カスタムエンコーディングはそれをそのまま透過します。`Content-Encoding` は書かず、`Vary` も書かず、`ETag` も弱体化しません。

バッファリングされたレスポンスは 1 ブロックとしてまとめて圧縮し、圧縮後が元より小さくない場合は原文にフォールバックします。ストリーミングレスポンスは各チャンクを受信するたびにチャネルを空にしてエンコーダをフラッシュし即座に書き込みます。小さなチャンクは内部ブロックバッファが埋まるまで待つ必要がありません。遅延ヘッダーストリームは送信側が完全にクローズした時点で 1 ブロックに統合され、正確な `Content-Length` が書き込まれます。

`Content-Encoding` 付きのリクエストボディは `Ctx::body()` に入る前にデコードされます。最大 2 層まで受け入れ、逆順にデコードします。宣言ウィンドウは 8 MiB を超えず、デコード出力は `SrvCfg::max_body_len` を超えません。未知のエンコーディングまたはネスト過多は `415`、上限超過の展開は `413`、破損フレームは `400` を返します。HTTP/1.1 はエラー後接続をクローズし、HTTP/2 と HTTP/3 は現在のストリームのみリセットします。

## TLS

`tls` 機能を有効にすると、`hio_tls::TlsAcceptor` を `Server::with_tls` に渡す。無効の場合は TLS 依存を導入しない。

## HTTP/2

`h2` 機能を有効にする。デフォルトビルドでも引き続き HTTP/1.1 のみを含み、無効の場合は依存を追加しない。

TLS 接続は ALPN で振り分ける。`h2` が交渉された場合は HTTP/2 接続に入り、`http/1.1` が交渉されたかプロトコル未交渉の場合は HTTP/1.1 に入る。その他のプロトコルはそのままクローズする。サーバーは組み込み定数でサポートするプロトコルリストを宣言する。

```rust
// rustls のサーバー設定で、本サービスがサポートする ALPN プロトコルを列挙する。
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

平文接続では HTTP/2 の接続プレフィックスを検出し、バイト単位で照合して最初の不一致で停止するため、短い HTTP/1.1 リクエストは後続バイトを待たずに HTTP/1.1 パーサーに渡される。検出中に読み込んだバイトは、そのまま該当パーサーにリプレイされる。

処理関数は HTTP/2 リクエストで `Version::Http2` を読み取ると、引き続き同一の `Ctx`、`Router`、`Response`、`StreamBody`、`ChunkTx` を使用します。バッファリングされたレスポンスは 1 つの `HEADERS` フレームとフロー制御制約を受ける `DATA` フレームにエンコードされます。ストリーミングレスポンスはヘッダー送信前に遅延ヘッダーバリアを遵守し、その後、ピアのフレームサイズと接続・ストリームの 2 段階の送信ウィンドウに基づいて各データブロックを分割します。ピアが `RST_STREAM` を送信すると当該ストリームは直ちに中止され、サービス側の次の `ChunkTx::send` は `StreamClosed` を返します。`SrvCfg::with_max_stream_limit` は対外公開の同時ストリーム数上限を設定します。

シャットダウン時、接続は最初のリジェクトストリーム番号を付した `GOAWAY` を送信し、新規ストリームを拒否して、既に受理済みのストリームの完了を待ちます。ストリームテーブルが空になったり排出ウィンドウの期限が切れたりした後、接続を閉じます。

## HTTP/3

`h3` フィーチャを有効にすると QUIC トランスポートと HTTP/3 プロトコルスタックに接続できます。無効の場合はビルドに HTTP/3 や QUIC のコードは一切含まれません。

`Server::serve_h3` は TCP リスニングと同じアドレスで UDP ソケットをバインドし、両トランスポートを同時に駆動します。HTTP/1.1 と HTTP/2 の接続は TCP 経由、QUIC 接続は UDP 経由で HTTP/3 リクエストストリームに変換されます。両トランスポートは同一の `Router`、同一のシャットダウンスイッチ、および同一の `Ctx`、`Response`、`StreamBody`、`ChunkTx` を共有します。処理関数が `Version::Http3` を読み取ると、それ以外の動作は HTTP/1.1・HTTP/2 と完全に一致します。遅延レスポンスヘッダーとストリーミングレスポンスボディは、同一のヘッダー書き込みバリアとキャンセルのセマンティクスを踏襲します。

いずれかのループが終了すると、`serve_h3` は残りのトランスポートを停止し、終了の原因となったエラーを返します。正常なシャットダウンおよび QUIC 排出完了時は `Ok` を返します。

QUIC の TLS 設定には `hio_h3::ALPN_H3` を必ず列挙する必要があります。クライアントは `Alt-Svc` 経由でエンドポイントを知り、UDP で同一ポートに接続します。

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` と `Response::with_alt_svc` は、HTTP/1.1・HTTP/2・HTTP/3 のレスポンスに `Alt-Svc: h3=":PORT"; ma=86400` を追記します。レスポンスに既に `alt-svc` フィールドがある場合は元の値を保持し、ポートが 0 の場合は無視します。リバースプロキシが QUIC を終端する場合は、プロキシ自体のポートを渡すだけです。

クライアントがレスポンスストリームに `STOP_SENDING` を送信すると、HTTP/3 の書き込みコルーチンが直ちに唤醒されます。書き込みコルーチンはレスポンスボディの受信側を破棄し、サービス側の次の `ChunkTx::send` は直ちに `StreamClosed` を返すため、ストリーミング RPC ジェネレータは永遠に完了しないリクエストを待つ必要がなくなります。

ホットリスタート中、QUIC エンドポイントはサーバーが発行する DCID に世代とコア番号を付与します。eBPF `SK_REUSEPORT` プログラムは旧世代のショートヘッダーパケットをその鍵を保持しているソケットに送り返し、新しい Initial パケットは現在の世代に従います。シャットダウンスイッチがトリガーされると、旧エンドポイントは最初のリジェクトストリーム番号で `GOAWAY` を送信し、新規リクエストを拒否しつつ既に受理済みのすべてのストリームのサービスを継続します。エンドポイントの排出が完了すると終了します。
