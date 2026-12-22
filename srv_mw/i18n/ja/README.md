[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![簡体字中国語](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv) の汎用 HTTP ミドルウェア：信頼できるクライアント IP、CORS、リクエストボディサイズ制限、リクエスト処理時間ログ。

ミドルウェアはリクエストヘッダー、接続元、リクエスト属性のみを読み込み、RPC のフレーム分割、デバイス Cookie、認証コードは認識しません。そのため、通常のサーバーサイドアプリケーションと RPC カーネルで同じレイヤーを共有できます。

## 機能

- `RealIp` は `CF-Connecting-IP`、`X-Real-IP`、`X-Forwarded-For` の順に、各ヘッダーの最終項目からクライアントアドレスを解析します。`ip:port` と `[ipv6]:port` をサポートします。明示的に信頼設定を有効にした場合のみプロキシヘッダーを読み込みます。単一値のヘッダーは正確に 1 回出現し、値全体を解析できる必要があります。重複やカンマが含まれる場合は拒否されます。上記の順序で最初に存在するヘッダーのみが解析対象となり、候補となるヘッダーがないか解析できない場合は接続元にフォールバックします。ヘッダーを単独で解析する場合は `RealIp::parse_head` を呼び出します。
- `set_real_ip` は解析済みの `IpAddr` をリクエスト属性に書き込み、`real_ip_of` / `real_ip_of_attr` はそれを読み取り接続元にフォールバックします。`Ip` はアドレスをリクエスト値としてラップします。
- `Cors` は `Access-Control-Request-Method` を含むプリフライトの `OPTIONS` に `204` で応答し、許可されるメソッドとリクエストヘッダーを公開します。通常の `OPTIONS` はそのままルーティングに入ります。`Cors::new` はデフォルトで任意のオリジンを許可し資格情報を付与しないため、レスポンスには `*` が付与され資格情報フィールドは含まれません。資格情報は `with_credential(true)` で明示的に有効にします。有効にするとワイルドカード設定は `*` の代わりにリクエストのオリジンをエコーバックします。リクエストのオリジンに依存するポリシーは、リクエストにオリジンが含まれていなくても常に `Vary: Origin` を送信します。重複した `Origin` は拒否され、プリフライトにもエコーバックにも使用されません。`CorsOrigin` は任意のオリジン、オリジンのエコーバック、固定リストをサポートします。デフォルトのリクエストヘッダーは `content-type` のみを許可し、その他のヘッダーは `allow_header` で明示的に追加します。
- `BodyLimit` は宣言された長さまたは受信済みのリクエストボディが制限を超えた場合に `413` で拒否します。
- `TraceLog` は `log` 経由で `hio_srv_mw::trace` ターゲットにメソッド、パス、最終ステータスコード、解析済みクライアントアドレス、処理時間を出力し、構造化 KV としてレスポンスバイト数 `byte` と異常ストリーム終了原因 `outcome` を付加します。非ストリーミングのバッファレスポンスでは、`byte` はミドルウェアが返却する時点で `Response::body_len` の値を取得します。これはサーバー内蔵圧縮や `CompressLayer::new` / `with_cfg` の書き込み段階でのエンコードより前の状態です。カスタムスタック `CompressLayer::with_stack` を使用し、バッファレスポンスのエンコード後長を計上したい場合は、`CompressLayer::with_stack` を `TraceLog` の内側に配置します。通常のストリーミングレスポンスやヘッダ書き込み遅延レスポンスでは、ログはストリームの終了または中断後に出力され、処理時間・ステータスコード・`byte` はすべて圧縮後の実際のオンライン書き込みバイト数で記録されます。ログレベルはステータスコードとストリーム終了原因に応じて `Info`、`Warn`（4xx または `aborted`）、`Error`（5xx または `io_err`）が自動選択され、ターゲットで `Error` が無効の場合は処理時間を測定しません。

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
      // 資格情報付きのオリジンと認証コードヘッダーは明示的に許可する必要があります
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // 後から登録したレイヤーは外側になります。RealIp が先にアドレスを解析することで、TraceLog が真のクライアント IP を記録できます。
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

これらのレイヤーは `hio_srv` のルーターに直接適用することもできます。

`Ip` はエクストラクタを介して RPC カーネルに接続されます。

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## インターフェース

- `RealIp`：`new`、`trusted`、`with_trusted`、`parse_head`。`Layer` を実装。
- `set_real_ip`、`real_ip_of`、`real_ip_of_attr`：型付きの書き込み・読み込み関数。属性キーは内部定数で、`IpAddr` のみを格納できます。
- `Ip`：`get`、および公開されているアドレスフィールド。`hix::Extract` を実装しており、ビジネス関数は `Ext<Ip>` を通じて受け取ります。
- `Cors` と `CorsOrigin`：`new`、`with_origin`、`allow_method`、`allow_header`、`with_credential`、`with_max_age`。
- `BodyLimit`：`new`。
- `TraceLog`：`new`。
