# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) ট্ৰান্সপ’ৰ্ট লেয়াৰৰ ওপৰত নিৰ্মিত HTTP/3 আৰু QPACK।

এই crate-এ RFC 9114-ৰ ফ্ৰেম, নিয়ন্ত্ৰণ প্ৰবাহ আৰু দ্বিমুখী অনুৰোধ প্ৰবাহৰ কাৰ্যান্বয়ন কৰে; লগতে RFC 9204 QPACK-ৰ স্থায়ী তালিকা আৰু একেটা সংযোগৰ ভিতৰৰ সকলো অনুৰোধে ভাগ কৰি লোৱা সীমাবদ্ধ গতিশীল তালিকাও কাৰ্যান্বয়ন কৰে। প্ৰতিটো সংযোগে মাত্ৰ এটা QUIC সংযোগ ব্যৱহাৰ কৰে, সকলো প্ৰবাহ নিজৰ নিউক্লিয়াছতে থাকে, আৰু অনুৰোধৰ পথত `Arc`, লক, `dyn` অবজেক্ট বা বক্স কৰা future নাথাকে।

## কাৰ্যক্ষমতা মূল্যায়ন

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md)-ৰ ডুৱেল-ষ্টেক ছাৰ্ভাৰ ব্যৱহাৰ কৰি প্ৰান্তৰ পৰা প্ৰান্তলৈ তুলনা কৰা হয়। সকলো পৰীক্ষা স্থানীয় মেচিনত চলোৱা হৈছে আৰু টাৰ্মিনেলত দেখুওৱা মানসমূহ বাস্তৱ পৰীক্ষাৰ ফল:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## মূল বৈশিষ্ট্যসমূহ

- RFC 9114-ৰ `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` আৰু `MAX_PUSH_ID` ফ্ৰেমৰ কাৰ্যান্বয়ন।
- নিয়ন্ত্ৰণ প্ৰবাহৰ প্ৰথম ফ্ৰেমটো `SETTINGS` হোৱাটো বাধ্যতামূলক; পুনৰাবৃত্তি মূল একমুখী প্ৰবাহ প্ৰত্যাখ্যান কৰা হয় আৰু `GOAWAY`-ত থকা প্ৰবাহ নম্বৰ অনুসৰি নতুন অনুৰোধ প্ৰত্যাখ্যান কৰা হয়।
- ক্লায়েণ্টে কেতিয়াও `MAX_PUSH_ID` ঘোষণা নকৰে; `PUSH_PROMISE` পালে বা পুশ প্ৰবাহ পালে `H3_ID_ERROR`-ৰে সংযোগ বন্ধ কৰে। ছাৰ্ভাৰে `PUSH_PROMISE` পালেও `H3_FRAME_UNEXPECTED`-ৰে প্ৰত্যাখ্যান কৰে।
- অজ্ঞাত ফ্ৰেম প্ৰকাৰ, GREASE ফ্ৰেম প্ৰকাৰ আৰু অজ্ঞাত ছেটিং সুৰক্ষিতভাৱে উপেক্ষা কৰা হয়; HTTP/2-ৰ সংৰক্ষিত ফ্ৰেম নম্বৰসমূহ `H3_FRAME_UNEXPECTED`-ৰে প্ৰত্যাখ্যান কৰা হয়।
- QPACK-ৰ স্থায়ী তালিকা, উপসৰ্গ পূৰ্ণসংখ্যা, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)-ৰ জৰিয়তে উমৈহতীয়াকৈ ব্যৱহৃত Huffman ষ্ট্ৰিং, এনক’ডাৰ আৰু ডিক’ডাৰৰ একমুখী প্ৰবাহ, গতিশীল তালিকাত অন্তৰ্ভুক্তি, প্ৰতিলিপিকৰণ, ৰিং-ভিত্তিক অপসাৰণ, খণ্ড-নিশ্চয়ন, প্ৰবাহ বাতিল আৰু অন্তৰ্ভুক্তি গণনা বৃদ্ধি। Huffman-বহিৰ্ভূত দীঘল ফিল্ড-নাম আৰু ফিল্ড-মানক পোনপটীয়াকৈ HEADERS ফ্ৰেম বাফাৰৰ পৰা উদ্ধৃত কৰা হয়; এতিয়া প্ৰতিটো ফিল্ড পৃথকে পৃথকে প্ৰতিলিপি কৰা নহয়।
- ফিল্ড খণ্ডৰ বাবে প্ৰয়োজনীয় অন্তৰ্ভুক্তি গণনা এতিয়াও পূৰ্ণ নহ’লে প্ৰতিপক্ষৰ এনক’ডাৰ প্ৰবাহ অপেক্ষা কৰা হয়; এণ্ট্ৰি উপস্থিত হোৱাৰ লগে লগে তৎক্ষণাৎ ডিক’ড কৰা হয় আৰু ইয়াক ইতিমধ্যে ঘোষণা কৰা ব্লক কৰা প্ৰবাহৰ সৰ্বাধিক সীমাই নিয়ন্ত্ৰণ কৰে।
- এনক'ডাৰে খণ্ড নিশ্চিতকৰণৰ সৈতে গ্ৰহণ কৰা ইনছাৰ্ট গণনা আগবাঢ়ায়, আৰু এই গণনাৰ সৈতে ডাইনামিক টেবুল এণ্ট্ৰি উইণ্ড'খন পূৰ্ণ হোৱাৰ পিছত ডাইনামিক টেবুলত আৰু ইনছাৰ্ট নকৰে; Required Insert Count-ক বিপৰীক্ষ্মে ৰ'লঅভ মান হিচাপে পঢ়িব নোৱাৰে।
- ছাৰ্ভাৰ আৰু ক্লায়েণ্ট সংযোগ প্ৰকাৰসমূহে অনুৰোধ হেডাৰ, ষ্ট্ৰীম কৰা অনুৰোধ-বডি, ট্ৰেইলাৰ, ষ্ট্ৰীম কৰা প্ৰতিক্ৰিয়া আৰু `GOAWAY` প্ৰদান কৰে।
- ছাৰ্ভাৰে প্ৰতিটো অনুৰোধ প্ৰবাহৰ হেডাৰ পৃথকে পৃথকে পাৰ্স কৰে; ধীৰ হেডাৰে পিছত গ্ৰহণ কৰা প্ৰবাহসমূহ বাধাগ্ৰস্ত নকৰে।
- অসম্পূৰ্ণভাৱে পঢ়া অনুৰোধ-বডি বা প্ৰতিক্ৰিয়া-বডি পেলাই দিয়া হ’লে প্ৰতিপক্ষলৈ `STOP_SENDING` পঠিওৱা হয় আৰু প্ৰবাহ তথা সংযোগৰ ফ্ল’ কণ্ট্ৰ’ল কোটা মুক্ত কৰা হয়।
- `read_timeout`-এ কেৱল একমুখী প্ৰবাহৰ হেণ্ডশেক আৰু অনুৰোধ বা প্ৰতিক্ৰিয়া প্ৰবাহৰ প্ৰতিটো পঢ়াৰ সময় সীমাবদ্ধ কৰে; ইতিমধ্যে স্থাপিত নিয়ন্ত্ৰণ প্ৰবাহ আৰু QPACK প্ৰবাহে দীৰ্ঘ সময় নিষ্ক্ৰিয় থাকিব পাৰে, সেয়েহে ই সংযোগৰ নিষ্ক্ৰিয়তা টাইমআউট নহয়।
- `head_timeout`-এ এটা সম্পূৰ্ণ হেডাৰ পঢ়া আৰম্ভ হোৱাৰ সময়ৰ পৰা (প্ৰথম বাইট অপেক্ষা কৰা সময়সহ) ফিল্ড ডিক’ড সম্পূৰ্ণ হোৱালৈকেৰে মুঠ সময় সীমাবদ্ধ কৰে; ইয়াত QPACK ব্লক অপেক্ষাও অন্তৰ্ভুক্ত। ধীৰ বা ব্লক হোৱা হেডাৰে দীৰ্ঘ সময় হেডাৰ টাস্ক দখল কৰি নাৰাখে; বডি পঢ়া কেৱল `read_timeout`-ৰ অধীনত থাকে।
- প্ৰতিক্ৰিয়া লিখোঁতে পৰৱৰ্তী ব্লক অপেক্ষা কৰাৰ সময়ত প্ৰতিপক্ষৰ `STOP_SENDING`-ও একে সময়তে নিৰীক্ষণ কৰা হয়; প্ৰবাহ বাতিল হ’লে প্ৰডিউচাৰক তৎক্ষণাৎ জগাই বাহিৰ কৰা হয়।
- অনুৰোধ হেডাৰ RFC 9114 অনুসৰি যাচাই কৰা হয়: হেডাৰ-নাম সৰু আখৰৰ হ’ব লাগিব, ফিল্ড-মান SP বা HTAB-ৰে আৰম্ভ বা শেষ হ’ব নোৱাৰিব, পছদ-হেডাৰ সাধাৰণ ফিল্ডৰ আগত থাকিব লাগিব, পছদ-হেডাৰ পুনৰাবৃত্তি হ’ব নোৱাৰিব, হপ-বাই হেডাৰ নিষিদ্ধ, আৰু `content-length`-ও পৰীক্ষা কৰা হয়।

## ব্যৱহাৰ

সম্পূৰ্ণ ৰান কৰিব পৰা উদাহৰণটো `examples/echo.rs`-ত আছে: ই এটা স্ব-চহীযুক্ত QUIC এণ্ডপইণ্ট আৰম্ভ কৰে, এটা অনুৰোধ প্ৰক্ৰিয়াকৰণ কৰে আৰু প্ৰতিক্ৰিয়া প্ৰিন্ট কৰে।

QUIC হেণ্ডশেক সম্পূৰ্ণ হোৱাৰ পিছত ছাৰ্ভাৰে:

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

ক্লায়েণ্টে:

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

QUIC-ৰ TLS কনফিগাৰেচনত `alpn_protocols`-ৰ ভিতৰত `hio_h3::ALPN_H3` অন্তৰ্ভুক্ত কৰিব লাগিব।

## ইণ্টাৰফেচ

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`।
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`।
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`।
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`।
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`।
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`।
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`।
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`।
- `H3Setting`: প্ৰতিপক্ষৰ `SETTINGS` ফ্ৰেমত থকা ছেটিংসমূহ।
- `QpackEncoder` আৰু `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`।
- `DynTable`, `STATIC_TABLE` আৰু `static_entry`: গতিশীল তালিকা আৰু RFC-ৰ স্থায়ী এণ্ট্ৰিসমূহ।
- `HeaderField`、`RequestHead`、`ResponseHead` আৰু `validate_field` : ডিক'ড কৰা হেডাৰৰ প্ৰকাৰ আৰু ফিল্ডৰ ব্যাকৰণ যাচাই।
- `response_from_field` আৰু `trailer_from_field`：ৰেছপন্স হেডাৰ খণ্ড আৰু ট্ৰেইলাৰ খণ্ড পাৰ্স কৰে; প্ৰতিটো ফিল্ডৰ বাবে কেৱল এবাৰহে গ্ৰামাৰ স্কেন কৰা হয়, `content-length`-ক একেটা স্কেনতেই পাৰ্স কৰা হয়।
- `Error`、`Result`、`code` আৰু `ALPN_H3` : ত্ৰুটিৰ প্ৰকাৰ আৰু প্ৰ'ট'ক'ল ধ্ৰুৱক।
