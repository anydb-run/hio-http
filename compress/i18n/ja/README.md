[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![英語](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![簡体字中国語](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio クライアントとサーバーで共用の HTTP コンテンツエンコーディング規約。

このパッケージは、各 HTTP エンドポイントが必要とするが、純粋な線プロトコルパッケージが担うべきではない 3 つのことだけを扱います：RFC 9110 エンコーディングトークン、`Accept-Encoding` ネゴシエーター、そして `dyn` を一切使わないエンコード/デコード Trait と Zstandard、Brotli、gzip の実装です。純粋な文法パッケージの上に、`hio_srv` と `hio_req` の下に位置するため、フィールドのスライスのみを解析してもフレームのエンコード/デコードやランタイムを強制的に導入することはありません。

## 主な特徴

- `Encoding` は `identity`、`zstd`、`br`、`gzip`、および任意の `Custom(&'static str)` トークンを表します。カスタムトークンの等価性は HTTP トークンと同様に大文字小文字を区別せずに比較されますが、組み込みバリアントとは等価になりません。
- `parse_content_encoding_buf` は `Content-Encoding` リストを一度の走査で呼び出し元が用意したバッファ（スタック上でも可、割り当てゼロ）に解析し、トークンでないもの、未知のエンコーディング、および残りの容量を超える階層数を拒否します。`parse_content_encoding_li` は `Vec` に追加する同様のエントリポイントです。
- `negotiate_accept_encoding` は RFC 9110 §12.5.3 を実装し、状態はすべてスタック上に置かれます。正確なエンコーディングは `*` をカバーし、`q=0` は明示的に拒否、不正な `q` は当該項目をスキップ、同じ重みの場合はサーバー側の `pref_li` の順序で勝敗が決まります。`*` は重みだけを付与し、結果は常に優先度リスト内の要素です。
- `Codec`、`OneShotEncoder`、`StreamEncoder`、`StreamDecoder` はすべて静的ディスパッチです。`CodecChain` は `NoCodec` を終端ユニットとして任意の階層を組み合わせ、`Box<dyn ...>` を必要としません。
- `DecodeLimit` は、信頼できないバイトがエンコーダー/デコーダーに入る前に、スライディングウィンドウ、累積出力、およびネスト階層数を制限します。
- Zstandard は `mzstd` を使用し、`window_log <= 23`（RFC 9659 の 8 MiB 上限、Chrome 123+ と Firefox 126+ で強制）を明示的に設定し、`ZSTD_e_flush` で同期フラッシュを駆動します。
- Brotli は `brotli` を使用し、quality の範囲は `0..=11`、`lgwin <= 22` です。gzip と RFC 1950 zlib（`deflate`）は `flate2` の純粋 Rust 実装 `zlib-rs` バックエンドを共有し、エンコード/デコードはターゲット容量に直接書き込んで余分なコピーを回避します。gzip はマルチメンバーをサポートし、全メンバーが同一の出力予算を共有します。
- `default-features = false` の場合、いかなる圧縮バックエンドもリンクされません。`zstd` と `br` は `std` なしでビルド可能です。`gzip` と `deflate` は `std` を必須とします。これは `flate2` に `no_std` モードがないためです。

## 使い方

```rust
use hio_compress::{
  BuiltinCodec, Codec, DecodeLimit, DEFAULT_PREF_LI, Encoding, OneShotEncoder,
  StreamDecoder, negotiate_accept_encoding,
};

let chosen = negotiate_accept_encoding(&[b"gzip, br, zstd"], DEFAULT_PREF_LI)
  .unwrap_or(Encoding::Identity);
assert_eq!(chosen, Encoding::Zstd);

let codec = BuiltinCodec::for_encoding(chosen).unwrap();
let mut enc = codec.one_shot().unwrap();
let mut coded = Vec::new();
enc.compress_into(b"hello", &mut coded).unwrap();

let mut dec = codec.decoder(DecodeLimit::new()).unwrap();
let mut plain = Vec::new();
dec.push(&coded, &mut plain).unwrap();
dec.finish(&mut plain).unwrap();
assert_eq!(plain, b"hello");
```

## インターフェース

- エンコーディングトークン：`Encoding`（`as_token`、`from_token`、`is_compress`、`priority`）、`is_token`、`is_tchar`、`trim_ows`、`parse_content_encoding_buf`、`parse_content_encoding_field_li`（繰り返し現れる各ヘッダー値を同じバッファに順次マージ）。
- ネゴシエーション：`negotiate_accept_encoding`、`negotiate_accept_encoding_owned`、`NEGOTIATE_MAX_PREF`。
- エンコード/デコード Trait：`Codec`、`OneShotEncoder`、`StreamEncoder`、`StreamDecoder`、`DecodeStep`。
- 静的組み合わせ：`CodecStack`、`CodecChain`、`NoCodec`、`ChainEncoder`、`ChainDecoder`、`PassEncoder`、`PassDecoder`。
- 制限：`DecodeLimit`、`DEFAULT_MAX_WINDOW_BYTE`、`DEFAULT_MAX_OUTPUT_BYTE`、`DEFAULT_MAX_LAYER_CNT`。
- 組み込みアルゴリズム（機能フラグによる）：`BuiltinCodec`、`BuiltinOneShot`、`BuiltinStream`、`BuiltinDecoder`、`DEFAULT_PREF_LI`、`zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`、`br::{BrCfg, BrCodec}`、`gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`、`deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}`（`deflate` 機能の有効化が必要、デフォルトのネゴシエーションリストには含まれない）。
- エラー：`CompressError`。
