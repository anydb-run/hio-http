[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![簡体字中国語](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio クライアントとサーバーで共有する HTTP/1.1 バイト層のフレーム分割。

両方向で同一のライン形式を解析するため、セキュリティにセンシティブなパーサーコアは 1 つのみ保持する。具体的にはフィールド行の分割、プリリードウィンドウ、chunked 転送デコード、接続／フレーム分割フィールドの折り畳みである。RFC 9110 のトークンテーブルと制御バイトスキャンは [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) に由来し、HTTP/2、HTTP/3 と共有する。各プロトコル層は自前の開始行、方向ポリシー、エラーマッピングのみを保持する。

## 主な特徴

- 共有の制御バイトスキャンはマシンワード単位で一度に 8 バイトを判定し、トークンテーブルはコンパイル時に生成される。
- フィールド名とフィールド値はどちらも読み取りウィンドウ上のバイト区間であり、フィールドの分割時に内容をコピーしない。
- 読み取りウィンドウは消費済み位置を進めるだけでバイトを移動せず、完全なヘッダーは同一ブロックのゼロコピービューとして直接分割される。
- 唯一のインクリメンタル・ヘッダースキャナーは、行カーソル、CRLF と空行の判定、フィールドカウント、および 2 つの上限値を保持する。クライアントとサーバーは開始行、方向ポリシー、エラーの構築のみを供給する。
- `Connection`、`Content-Length`、`Transfer-Encoding` のフィールド折り畳みはこの crate で一度実装し、両端は重複する長さおよび未知のコーディングに対するポリシーを選択するのみ。
- chunked デコーダは状態機械のみを保持し、読み取りウィンドウ、転送、タイムアウトは接続側が提供する。
- 単一エラー型でスミッシング、プロトコル、フィールド、上限超過、EOF、タイムアウト、転送失敗を区別し、両側はそれぞれ自前のエラーにマッピングする。
- `hio_buf`、`hio_exec`、`hio_trait` のみに依存し、特定の転送やイベントループにバインドしない。

## 使い方

1 行のフィールドを分割する：

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name と field.val は入力バイトを借用する。
```

任意の `AsyncReadRent` 転送でヘッダーを読み込み、続いて chunked 本文を読む：

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// 完全なヘッダーを含むまで読み取りウィンドウを継続的に補充し、その後ヘッダーを切り出す。
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // バイトを呼び出し元に渡し、その後消費する。
  body.consume(cnt);
}
```

## インターフェース

- 文法：`is_tchar`、`is_token`、`field_split`、`trim_ows`、`check_trailer`、`has_bad_ctl`、`has_bad_field_ctl`、`find_byte`、`find_lf`、`find_colon`。
- 区間：`Span`、`HeaderSpan`、`HeaderView`、`Field`、`INLINE_SPAN_CNT`。
- フレーム分割折り畳み：`Framing`、`FramingErr`、`ContentLenPolicy`。
- 読み取りウィンドウ：`Recv`。
- ヘッダースキャン：`HeadScan`、`HeadLine`。
- 本文：`BodyMode`、`BodyReader`、`H1Cfg`、`DEFAULT_MAX_HEAD_LEN`。
- エラー：`FrameErr`、`TXT_BARE_LF`、およびクライアントとサーバーで共有する `text` 文言。
