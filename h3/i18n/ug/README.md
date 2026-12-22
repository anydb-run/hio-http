# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) يەتكۈزۈش قاتلىمى ئاساسىدا ئەمەلگە ئاشۇرۇلغان HTTP/3 ۋە QPACK.

crate RFC 9114 دىكى رامكىلار، كونترول ئېقىمى ۋە ئىككى يۆنىلىشلىك سوراش ئېقىملىرىنى، شۇنداقلا RFC 9204 QPACK نىڭ تۇراقلىق جەدۋىلى ۋە بىرلا ئۇلىنىش ئىچىدىكى بارلىق سوراشلار تەرىپىدىن ئورتاق ئىشلىتىلىدىغان چەكلىك ھەرىكەتچان جەدۋەلنى ئەمەلگە ئاشۇرىدۇ. ھەر بىر ئۇلىنىش پەقەت بىر QUIC ئۇلىنىشىنى ئىگىلەيدۇ، بارلىق ئېقىملار ئۆزىگە تەۋە يادرودا قالىدۇ؛ سوراش يولىدا `Arc`، قۇلۇپ، `dyn` ئوبيېكتى ياكى قاپلانغان future يوق.

## ئىقتىدار باھالاش

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) نىڭ قوش يىلتىزلىق مۇلازىمېتى ئارقىلىق ئۇچتىن-ئۇچقىچە سېلىشتۇرما ئېلىپ بېرىلىدۇ. يەرلىك ماشىنا ئۈستىدە سىنىلىپ، تېرمىنالدىكى بارلىق سانلىق قىممەتلەر ئەمەلىي ئۆلچەش نەتىجىسىدۇر:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## ئاساسىي ئالاھىدىلىكلەر

- RFC 9114 دىكى `DATA`、`HEADERS`、`CANCEL_PUSH`、`SETTINGS`、`PUSH_PROMISE`、`GOAWAY` ۋە `MAX_PUSH_ID` رامكىلىرىنى ئەمەلگە ئاشۇرىدۇ.
- كونترول ئېقىمىنىڭ تۇنجى رامكىسى چوقۇم `SETTINGS` بولۇشى كېرەك؛ تەكرارلانغان مۇھىم بىر يۆنىلىشلىك ئېقىملار رەت قىلىنىدۇ، `GOAWAY` دىكى ئېقىم نومۇرى بويىچە يېڭى سوراشلار رەت قىلىنىدۇ.
- خېرىدار تەرەپ ھەرگىز `MAX_PUSH_ID` نى جاكارلامايدۇ؛ `PUSH_PROMISE` قوبۇل قىلغاندا ياكى ئىتتىرىش ئېقىمى `H3_ID_ERROR` بىلەن ئۇلىنىشنى ياپىدۇ؛ مۇلازىمېتەر تەرەپ `PUSH_PROMISE` قوبۇل قىلغاندا يەنىلا `H3_FRAME_UNEXPECTED` بىلەن رەت قىلىدۇ.
- نامەلۇم رامكا تۈرى، GREASE رامكا تۈرى ۋە نامەلۇم تەڭشەك ماددىلىرى بىخەتەر ھالدا نەزەرگە ئېلىنمايدۇ؛ HTTP/2 دا ساقلاپ قويۇلغان رامكا نومۇرلىرى `H3_FRAME_UNEXPECTED` بىلەن رەت قىلىنىدۇ.
- QPACK تۇراقلىق جەدۋىلى، ئالدىنقى قىسىملىق پۈتۈن سان، [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) ئارقىلىق ئورتاق ئىشلىتىلىدىغان Huffman تىزىق، كودلاشچى ۋە كود يېشىشچىنىڭ بىر يۆنىلىشلىك ئېقىملىرى، ھەرىكەتچان جەدۋەلگە كىرگۈزۈش، كۆپەيتىش، چەمبەر شەكىللىك چىقىرىۋېتىش، بۆلەك ئېتىراپ قىلىش، ئېقىم ھەرىكەتتىن توختىتىش ۋە كىرگۈزۈش سانىنى ئاشۇرۇش. Huffman بولمىغان ئۇزۇن مەيدان ناملىرى ۋە مەيدان قىممەتلىرى بىۋاسىتە HEADERS رامكا بوفېرىنى كۆرسىتىدۇ، ھەر مەيدان بويىچە كۆپەيتىلمەيدۇ.
- مەيدان بۆلىكىگە كېرەكلىك كىرگۈزۈش سانى تېخى يەتمىگەندە، قارشى تەرەپنىڭ كودلاشچى ئېقىمىنى كۈتۈلىدۇ؛ بېندەلەر يەتكەن ھامان كود يېشىلىدۇ ۋە جاكارلانغان توسۇلۇش ئېقىمى يۇقىرى چېكىگە بويسۇنىدۇ.
- ئېنكودېر ھەر بىر بۆلەك تەستىقلانغاندا قوبۇل قىلىنغان سېلىش سانىنى ئالدىغا ئىلگىرىلىتىدۇ؛ بۇ سان بىلەن دىنامىك جەدۋەل كىرگۈزۈش كۆزنىكى تولۇق ئىشلىتىلگەندىن كېيىن دىنامىك جەدۋەلگە سېلىشنى توختىتىدۇ، Required Insert Count قارشى تەرەپ تەرىپىدىن ئايلىنىپ قايتقان قىممەت دەپ ئوقۇلمايدۇ.
- مۇلازىمېتەر ۋە خېرىدار ئۇلىنىش تۈرلىرى سوراش باش سۆزى، ئېقىملىق سوراش بەدىلى، trailer، ئېقىملىق جاۋاب ۋە `GOAWAY` نى تەمىنلەيدۇ.
- مۇلازىمېتەر ھەر بىر سوراش ئېقىمىنىڭ باش سۆزىنى ئايرىم ئوقۇيدۇ؛ ئاستا باش سۆز كېيىن قوبۇل قىلىنغان ئېقىملارنى توسۇپ قويمىيدۇ.
- ئوقۇلۇپ تۈگىمىگەن سوراش بەدىلى ياكى جاۋاب بەدىلى تاشلىۋېتىلگەندە، قارشى تەرەپكە `STOP_SENDING` ئەۋەتىلىپ، ئېقىم ۋە ئۇلىنىشنىڭ ئېقىم كونترول قىممىتى بوشىتىلىدۇ.
- `read_timeout` پەقەت بىر يۆنىلىشلىك ئېقىم قول سىلىشىشى ۋە سوراش ياكى جاۋاب ئېقىمىنىڭ بىر قېتىملىق ئوقۇشىغا چەك قويىدۇ؛ قۇرۇلغان كونترول ئېقىمى ۋە QPACK ئېقىمى ئۇزۇن ۋاقىت سۈكۈتتە تۇرالايدۇ، شۇڭا بۇ ئۇلىنىش بوش تۇرۇش ۋاقتى چەك ئەمەس.
- `head_timeout` بىر پۈتۈن باش سۆزنىڭ ئوقۇشنى باشلىغان ۋاقتىدىن (تۇنجى بايتنى كۈتۈشمۇ بار) مەيدانلار كود يېشىلغۇچە بولغان ئومۇمىي ۋاقىتقا چەك قويىدۇ؛ QPACK توسۇلۇپ كۈتۈش ۋاقتىمۇ كىرىدۇ. ئاستا ياكى توسۇلۇپ قالغان باش سۆز باش سۆز ۋەزىپىسىنى ئۇزۇن ۋاقىت ئىگىلەپ تۇرمايدۇ؛ body ئوقۇش يەنىلا پەقەت `read_timeout` غا بويسۇنىدۇ.
- جاۋاب يېزىش كېيىنكى بۆلەكنى كۈتكەندە قارشى تەرەپنىڭ `STOP_SENDING` نىمۇ كۆزىتىدۇ؛ ئېقىم ھەرىكەتتىن توختاتىلسا، ئىشلەپچىقارغۇچى دەرھال ئويغىتىلىپ تىنچىتىلىدۇ.
- سوراش باش سۆزى RFC 9114 بويىچە تەكشۈرۈلىدۇ: باش سۆز نامى چوقۇم كىچىك ھەرپتە بولۇشى، مەيدان قىممىتى SP ياكى HTAB بىلەن باشلىنىپ ياكى تۈگەپ بولماسلىقى، ساختا باش سۆزلەر ئادەتتىكى مەيدانلاردىن ئىلگىرى بولۇشى، ساختا باش سۆزلەر تەكرارلانماسلىقى، بۆلەك-بۆلەك يوللانما مەيدانلارغا يول قويۇلماسلىقى ۋە `content-length` نى تەكشۈرۈش كېرەك.

## ئىشلىتىش

پۈتۈنلەي ئىجرا قىلىشقا بولىدىغان مىسال `examples/echo.rs` دا: ئۇ ئۆز-ئۆزىگە ئىمزالانغان QUIC ئۇچ نۇقتىسىنى قوزغىتىپ، بىر سوراشنى بىر تەرەپ قىلىپ جاۋابنى چاپلايدۇ.

مۇلازىمېتەر QUIC قول سىلىشىشى تاماملاشتىن كېيىن:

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

خېرىدار تەرەپ:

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

QUIC نىڭ TLS تەڭشەكتە `alpn_protocols` ئىچىدە `hio_h3::ALPN_H3` چوقۇم تىزىلغان بولۇشى كېرەك.

## ئارايۈز

- `H3ServerConn`：`accept`、`accept_request`、`take_request`、`goaway`、`goaway_with`、`accepted_max`、`stop`、`finish`、`close`、`peer_setting`、`peer_addr`、`fail`.
- `H3ClientConn`：`connect`、`request`、`open_request`、`goaway_id`、`peer_setting`、`conn`.
- `H3Request`：`peer`、`head`、`body`、`send`、`into_part`.
- `RequestBody`：`next_chunk`、`read_all`、`trailer_li`、`content_length`.
- `ResponseWriter`：`write_head`、`write_data`、`write_chunk`、`finish`、`reset`、`stopped`、`fail`.
- `H3ResponseReader`：`recv_head`、`next_chunk`、`read_all`、`cancel`、`trailer_li`.
- `H3Response`：`status`、`header_li`、`body`、`trailer_li`.
- `H3ConnCfg`：`max_head_len`、`max_header_cnt`、`max_body_len`、`read_timeout`、`head_timeout`、`qpack_max_table_capacity`、`qpack_blocked_stream`.
- `H3Setting`：قارشى تەرەپنىڭ `SETTINGS` رامكىسىدىكى تەڭشەكلەر.
- `QpackEncoder` ۋە `QpackDecoder`：`new`、`encode`、`decode`、`feed_encoder`、`feed_decoder`、`take_pending`.
- `DynTable`、`STATIC_TABLE` ۋە `static_entry`：ھەرىكەتچان جەدۋەل ۋە RFC تۇراقلىق بېندىلىرى.
- `HeaderField`، `RequestHead`، `ResponseHead` ۋە `validate_field`：دېكود قىلىنغان باش قىسىم تىپلىرى ۋە مەيدان گرامماتىكىسىنى تەكشۈرۈش.
- `response_from_field` ۋە `trailer_from_field`: ئىنكاس باش سۆزلىرى بۆلەكى ۋە trailer بۆلەكىنى تەھلىل قىلىدۇ، ھەر بىر مەيدان پەقەت بىر قېتىم گرامماتىكىلىق تەكشۈرۈشكە ئۇچرايدۇ، `content-length` مۇ شۇ بىر تەكشۈرۈشتە تەھلىل قىلىنىدۇ.
- `Error`، `Result`، `code` ۋە `ALPN_H3`：خاتالىق تىپلىرى ۋە پروتوكول تۇراقلىق قىممەتلىرى.
