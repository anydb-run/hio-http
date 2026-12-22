# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) ট্রান্সপোর্ট লেয়ারের ভিত্তিতে বাস্তবায়িত HTTP/3 ও QPACK।

crate-টি RFC 9114-এর ফ্রেম, নিয়ন্ত্রণ প্রবাহ ও দ্বিমুখী অনুরোধ প্রবাহ, এবং RFC 9204 QPACK-এর স্থির তালিকা ও একই সংযোগের সব অনুরোধের জন্য ভাগ করা সীমাবদ্ধ গতিশীল তালিকা বাস্তবায়ন করে। প্রতিটি সংযোগ মাত্র একটি QUIC সংযোগ দখল করে, সব প্রবাহ নিজ নিজ কোরেই থাকে, এবং অনুরোধের পথে কোনো `Arc`, লক, `dyn` অবজেক্ট বা বক্স করা future থাকে না।

## কর্মদক্ষতা মূল্যায়ন

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md)-এর ডুয়াল-স্ট্যাক সার্ভার ব্যবহার করে প্রান্ত থেকে প্রান্ত তুলনা করা হয়েছে। পরীক্ষা স্থানীয় যন্ত্রে চালানো হয়েছে এবং টার্মিনালে দেখানো সব মান বাস্তব পরিমাপ থেকে পাওয়া:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## প্রধান বৈশিষ্ট্য

- RFC 9114-এর `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` ও `MAX_PUSH_ID` ফ্রেম বাস্তবায়ন করে।
- নিয়ন্ত্রণ প্রবাহের প্রথম ফ্রেম অবশ্যই `SETTINGS` হতে হবে; পুনরাবৃত্ত মূল একমুখী প্রবাহ প্রত্যাখ্যান করা হয় এবং `GOAWAY`-এর প্রবাহ নম্বর অনুযায়ী নতুন অনুরোধ প্রত্যাখ্যান করা হয়।
- ক্লায়েন্ট কখনোই `MAX_PUSH_ID` ঘোষণা করে না; `PUSH_PROMISE` পেলে বা পুশ প্রবাহ `H3_ID_ERROR` দিয়ে সংযোগ বন্ধ করলে সেটি সংযোগ বন্ধ করে দেয়; সার্ভার `PUSH_PROMISE` পেলেও `H3_FRAME_UNEXPECTED` দিয়ে তা প্রত্যাখ্যান করে।
- অজানা ফ্রেম টাইপ, GREASE ফ্রেম টাইপ ও অজানা সেটিং নিরাপদে উপেক্ষা করা হয়; HTTP/2-এর সংরক্ষিত ফ্রেম নম্বর `H3_FRAME_UNEXPECTED` দিয়ে প্রত্যাখ্যান করা হয়।
- QPACK-এর স্থির তালিকা, উপসর্গ পূর্ণসংখ্যা, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)-এর মাধ্যমে ভাগ করা Huffman স্ট্রিং, এনকোডার ও ডিকোডারের একমুখী প্রবাহ, গতিশীল তালিকায় অন্তর্ভুক্তি, অনুলিপি, রিং ভিত্তিক অপসারণ, সেগমেন্ট নিশ্চয়ন, প্রবাহ বাতিল ও অন্তর্ভুক্তি গণনা বৃদ্ধি সমর্থিত। Huffman-বহির্ভূত দীর্ঘ ফিল্ড নাম ও ফিল্ড মান সরাসরি HEADERS ফ্রেম বাফার থেকে উদ্ধৃত হয়; আর প্রতিটি ফিল্ড আলাদা করে অনুলিপি করা হয় না।
- ফিল্ড সেগমেন্টের জন্য প্রয়োজনীয় অন্তর্ভুক্তি গণনা এখনো পূর্ণ না হলে প্রতিপক্ষের এনকোডার প্রবাহ অপেক্ষা করা হয়; এন্ট্রি পৌঁছানো মাত্রই এটি ডিকোড করা হয় এবং ইতিমধ্যে ঘোষিত ব্লকড প্রবাহের সর্বোচ্চ সীমার মধ্যে থাকে।
- এনকোডার সেগমেন্ট স্বীকৃতি অনুসারে গ্রহীত ইনসার্ট গণনা অগ্রসর করে এবং ওই গণনার সাথে ডাইনামিক টেবিলের এন্ট্রি উইন্ডো শেষ হওয়ার পরে আর ডাইনামিক টেবিলে ইনসার্ট করে না; Required Insert Count-কে প্রতিপক্ষ র্যাপ-অরাউন্ড মান হিসেবে পড়বে না।
- সার্ভার ও ক্লায়েন্ট সংযোগের টাইপ অনুরোধ হেডার, স্ট্রিমিং অনুরোধ বডি, ট্রেইলার, স্ট্রিমিং প্রতিক্রিয়া ও `GOAWAY` সরবরাহ করে।
- সার্ভার প্রতিটি অনুরোধ প্রবাহের হেডার আলাদাভাবে বিশ্লেষণ করে; ধীর হেডার পরে গ্রহণ করা প্রবাহকে আটকে রাখে না।
- অসম্পূর্ণ পড়া অনুরোধ বডি বা প্রতিক্রিয়া বডি ফেলে দেওয়া হলে প্রতিপক্ষকে `STOP_SENDING` পাঠানো হয় এবং প্রবাহ ও সংযোগের ফ্লো-কন্ট্রোল কোটা মুক্ত করা হয়।
- `read_timeout` কেবল একমুখী প্রবাহের হ্যান্ডশেক এবং অনুরোধ বা প্রতিক্রিয়া প্রবাহের একক পড়ার সময় সীমাবদ্ধ করে; ইতিমধ্যে স্থাপিত নিয়ন্ত্রণ প্রবাহ ও QPACK প্রবাহ দীর্ঘ সময় নিষ্ক্রিয় থাকতে পারে, তাই এটি সংযোগের নিষ্ক্রিয়তা-সময়সীমা নয়।
- `head_timeout` একটি সম্পূর্ণ হেডার পড়া শুরু হওয়ার (প্রথম বাইট অপেক্ষা করার সময়সহ) পর থেকে ফিল্ড ডিকোড সম্পন্ন হওয়া পর্যন্ত মোট সময় সীমাবদ্ধ করে; এতে QPACK ব্লকিং অপেক্ষাও অন্তর্ভুক্ত। ধীর বা ব্লকড হেডার দীর্ঘ সময় হেডার টাস্ক দখল করে রাখে না; বডি পড়া এখনো কেবল `read_timeout` দ্বারা নিয়ন্ত্রিত হয়।
- প্রতিক্রিয়া লেখার সময় পরবর্তী ব্লক অপেক্ষা করতে করতে প্রতিপক্ষের `STOP_SENDING`ও পর্যবেক্ষণ করা হয়; প্রবাহ বাতিল হলে প্রোডিউসারকে অবিলম্বে জাগিয়ে বের হয়ে যেতে দেওয়া হয়।
- অনুরোধ হেডার RFC 9114 অনুযায়ী যাচাই করা হয়: হেডার নাম অবশ্যই ছোট অক্ষরে হতে হবে, ফিল্ড মান SP বা HTAB দিয়ে শুরু বা শেষ হতে পারবে না, প্যারোড হেডার সাধারণ ফিল্ডের আগে থাকতে হবে, প্যারোড হেডার পুনরাবৃত্ত হতে পারবে না, হপ-বাই-হপ ফিল্ড নিষিদ্ধ এবং `content-length`ও পরীক্ষা করা হয়।

## ব্যবহার

সম্পূর্ণ চালুযোগ্য উদাহরণটি `examples/echo.rs`-এ রয়েছে: এটি একটি স্ব-স্বাক্ষরিত QUIC এন্ডপয়েন্ট চালু করে, একটি অনুরোধ প্রক্রিয়াকরণ করে এবং প্রতিক্রিয়া প্রিন্ট করে।

QUIC হ্যান্ডশেক সম্পন্ন হওয়ার পর সার্ভার:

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

ক্লায়েন্ট:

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

QUIC-এর TLS কনফিগারেশনে `alpn_protocols`-এ অবশ্যই `hio_h3::ALPN_H3` অন্তর্ভুক্ত থাকতে হবে।

## ইন্টারফেস

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`।
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`।
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`।
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`।
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`।
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`।
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`।
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`।
- `H3Setting`: প্রতিপক্ষের `SETTINGS` ফ্রেমে থাকা সেটিংসমূহ।
- `QpackEncoder` ও `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`।
- `DynTable`, `STATIC_TABLE` ও `static_entry`: গতিশীল তালিকা এবং RFC-এর স্থির এন্ট্রিসমূহ।
- `HeaderField`, `RequestHead`, `ResponseHead` এবং `validate_field`：ডিকোড করা হেডারের ধরন ও ফিল্ডের বাক্যবিন্যাস যাচাই।
- `response_from_field` এবং `trailer_from_field`: রেসপন্স হেডার সেগমেন্ট ও ট্রেইলার সেগমেন্ট পার্স করে; প্রতিটি ফিল্ডের জন্য মাত্র একবার ব্যাকরণগত স্ক্যান করা হয়, আর `content-length` একই স্ক্যানে পার্স করা হয়।
- `Error`, `Result`, `code` এবং `ALPN_H3`：ত্রুটির ধরন ও প্রোটোকলের ধ্রুবক।
