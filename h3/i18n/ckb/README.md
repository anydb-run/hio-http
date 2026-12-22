# hio_h3

HTTP/3 و QPACK کە بە چینەی گواستنەوەی [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) جێبەجێ کراون.

ئەم crate-ە فەرمی، ڕووداوی سەرەتای و ڕووداوی دووئەرێبی RFC 9114، و تابلۆی ستاتیک و تابلۆی داینامیکی بەسنووردار کە لەناوچەی هەمان پەیوەندیدا هەموو داواکارییەکان لەگەڵدا کۆنە، بە RFC 9204 QPACK جێبەجێ دەکات. هەر پەیوەندییەک تەنھا یەک پەیوەندی QUIC دەگرێت، هەموو ڕووداوەکان لەسەر کەری خۆی دەمێننەوە، و ڕێڕەوی داواکاریدا `Arc`، قەرەباڵغ، ئۆبجێکتی `dyn` یان فاتیوری پۆخکراو نییە.

## تاقیکردنەوەی کارایی

بە سێرڤەری دووکەوانەی [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) تێکڕای سەرەتا-ئەخیر دەکرێت. لەسەر ئامێری خۆیدا ئەنجام دراوە، هەموو ژمارەکان لە تەرمیناڵدا ڕاستەقینەن:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## تایبەتمەندییە سەرەکییەکان

- فەرمی RFC 9114 ی `DATA`، `HEADERS`، `CANCEL_PUSH`، `SETTINGS`، `PUSH_PROMISE`، `GOAWAY` و `MAX_PUSH_ID` جێبەجێ دەکات.
- یەکەم فەرمی ڕووداوی سەرەتای دەبێت `SETTINGS` بێت، ڕووداوە سەرەکییە یەکئەرێبە دووپاتکراوەکان رد دەکرێن، و بەپێی ژمارەی ڕووداوەکانی `GOAWAY` داواکاریی نوێ رد دەکرێن.
- کلایەنت هیچ کات `MAX_PUSH_ID` ڕادەگێڕێت، ئەگەر `PUSH_PROMISE` یان ڕووداوی پەشەکی وەرگرێت، پەیوەندی بە `H3_ID_ERROR` دادەخرێت؛ سێرڤەر ئەگەر `PUSH_PROMISE` وەرگرێت بە `H3_FRAME_UNEXPECTED` رد دەکرێت.
- جۆری فەرمی نەزانی، جۆری فەرمی GREASE و بڕیاری نەزانی بەبێ خراپە کار لێ دەکرێن؛ ژمارەی فەرمی کە بۆ HTTP/2 پارێزراوە بە `H3_FRAME_UNEXPECTED` رد دەکرێن.
- تابلۆی ستاتیکی QPACK، ژمارەی پێش-سەرەوە، زنجیرەی Huffmann کە بە [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) بڵاو دەکرێنەوە، ڕووداوە یەکئەرێبەکانی ئەنکۆدەر و دیکۆدەر، چوونەناوەوەی تابلۆی داینامیک، کۆپیکردن، لابردنی خولایی، پشتڕاستکردنەوەی پێوانە، هەڵوەشاندنەوەی ڕووداو و زیادکردنی ژمارەی چوونەناوەوە. ناو و نرخی زەرگەرە زۆرەندەکانی نە Huffmann بە ڕاستی سەر فەرمی HEADERS ڕادەکرێن، نەک زەرگەر بە زەرگەر کۆپی دەکرێن.
- ئەگەر ژمارەی چوونەناوەوەی پێویست بۆ پێوانەی زەرگەر گەیشتوونی نییە، چاوەڕوانی ڕووداوی ئەنکۆدەری بەرامبەر دەکرێت، کاتێک نۆرک گەیشت بە خێرایی دیکۆد دەکرێت، و بەسنووری بەرزترین ڕووداوی دڵگیرکراوەی ڕادەگێردراو دەگرێت.
- کۆدکەر بە پشتڕاستکردنەوەی هەر پارچەیەک، ژمارەی جێگیرکردنی وەرگیراوی پێش دەخات، و دوای تەواوبوونی پەنجەرەی تۆمارەکانی خشتەی دینامیکی لەو ژمارەیەدا، چیتر هیچ تۆمارێک بۆ خشتەی دینامیکی جێگیر ناکات؛ Required Insert Count لەلایەن لایەنی بەرامبەرەوە وەک بەهای سووڕاوە نەخوێندرێتەوە.
- جۆری پەیوەندیی سێرڤەری و کلایەنتی سەرەتا، بێدی داواکاری، trailer، وەڵامی وەرزی و `GOAWAY` بێتە خۆڕاوی.
- سێرڤەر هەر ڕووداوی داواکارییەک بەجیاو سەرەتاکانی دەشکێنێت، سەرەتای هێلکە ڕووداوە دوایییەکانی پەیوەست ناکات.
- ئەگەر بێدی داواکاری یان وەڵام کە تەواو نەخوێندراوە بەدوای لابرا بێت، `STOP_SENDING` بۆ بەرامبەر دەنێردرێت، و ڕووداو و مێکانی ڕێکخستنی ڕووداوی پەیوەندی ڕابەدەنەوە.
- `read_timeout` تەنها ڕێکخستنی ڕووداوی یەکئەرێب و خوێندنەوەی یەکجارەکی ڕووداوی داواکاری یان وەڵامی سنوور دەخات؛ ڕووداوە سەرەتای ڕێکخراو و ڕووداوە QPACK ەکە دەتوانن ماوەیەک بێدەنگ بن، بۆیە ئەمە کاتی داخستنی بێکارەیی پەیوەندی نییە.
- `head_timeout` کاتی گشتی بۆ هەر سەرەتایەک لە دەستپێکی خوێندنەوە (لەگەڵ چاوەڕوانی یەکەم بایت) بۆ تەواوبوونی دیکۆدی زەرگەرەکان، لەگەڵ چاوەڕوانی دڵگیرکراوەی QPACK، سەرەتای هێلکە یان دڵگیرکراو ماوەیەک سەرەتا تەواو نەگرێت؛ خوێندنەوەی body هێشتا تەنها بە `read_timeout` سنووردارە.
- نووسینی وەڵام لەکاتی چاوەڕوانی پۆلێنەی داهاتوودا هەمان کات لە `STOP_SENDING` ی بەرامبەر گوێ دەگرێت، کاتێک ڕووداو هەڵوەشێنرێتەوە بەخێرایی بەرهەمهێنەری چالاک دەکات بۆ دەرچوون.
- سەرەتا بەپێی RFC 9114 ڕاست دەکرێن: ناوی سەرەتا دەبێت بچوک بێت، نرخی زەرگەر ناکرێت بە SP یان HTAB دەستپێبکات یان کۆتایی پێبێت، سەرەتای مەتەڵ دەبێت پێش زەرگەرە ئاسایییەکان بێت، سەرەتای مەتەڵ ناکرێت دووپات بێت، زەرگەری چەندقۆناغیی ڕەت دەکرێت، و `content-length` ڕاست دەکرێت.

## بەکارهێنان

نموونەی تەواو و جێبەجێکراو لە `examples/echo.rs` دەبینرێت: ئەمە QUIC endpoint ی ناوچەیی دەستپێدکات، یەک داواکاریی دەشکێنێت و وەڵامی نووسدەکات.

سێرڤەر دوای تەواوبوونی ڕێکخستنی QUIC:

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

کلایەنت:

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

ڕێکخستنی TLS ی QUIC دەبێت `hio_h3::ALPN_H3` لە ناو `alpn_protocols` ڕادەگێڕێت.

## ڕووکار

- `H3ServerConn`: `accept`، `accept_request`، `take_request`، `goaway`، `goaway_with`، `accepted_max`، `stop`، `finish`، `close`، `peer_setting`، `peer_addr`، `fail`.
- `H3ClientConn`: `connect`، `request`، `open_request`، `goaway_id`، `peer_setting`، `conn`.
- `H3Request`: `peer`، `head`، `body`، `send`، `into_part`.
- `RequestBody`: `next_chunk`، `read_all`، `trailer_li`، `content_length`.
- `ResponseWriter`: `write_head`، `write_data`، `write_chunk`، `finish`، `reset`، `stopped`، `fail`.
- `H3ResponseReader`: `recv_head`، `next_chunk`، `read_all`، `cancel`، `trailer_li`.
- `H3Response`: `status`، `header_li`، `body`، `trailer_li`.
- `H3ConnCfg`: `max_head_len`، `max_header_cnt`، `max_body_len`، `read_timeout`، `head_timeout`، `qpack_max_table_capacity`، `qpack_blocked_stream`.
- `H3Setting`: بڕیاری لەناو فەرمی `SETTINGS` ی بەرامبەر.
- `QpackEncoder` و `QpackDecoder`: `new`، `encode`، `decode`، `feed_encoder`، `feed_decoder`، `take_pending`.
- `DynTable`، `STATIC_TABLE` و `static_entry`: تابلۆی داینامیک و نۆرکە ستاتیکەکانی RFC.
- `HeaderField`، `RequestHead`، `ResponseHead` و `validate_field`: جۆرەکانی سەردێڕی دوای کۆدکردنەوە و پشکنینی ڕێزمانی بوارەکان.
- `response_from_field` و `trailer_from_field`: شیکردنەوەی پارچەی سەری وەڵام و پارچەی ترایلەر؛ هەر بوارێک تەنها جارێک پشکنینی ڕستەناسی بۆ دەکرێت، و `content-length` لە هەمان پشکنیندا شیکردنەوەی دەکرێت.
- `Error`، `Result`، `code` و `ALPN_H3`: جۆرەکانی هەڵە و نەگۆڕەکانی پرۆتۆکۆل.
