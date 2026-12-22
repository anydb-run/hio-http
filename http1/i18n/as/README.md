[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![সৰল চীনা](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio ক্লায়েণ্ট আৰু ছাৰ্ভাৰ উভয়ৰ বাবে উমৈহতীয়া HTTP/1.1 বাইট-লেয়াৰ ফ্ৰেমিং।

দুয়োটা দিশে একেটা লাইন-ফৰ্মেট বিশ্লেষণ কৰে, সেয়ে সুৰক্ষা-সংবেদনশীল বিশ্লেষণ কাৰ্নেলৰ কেৱল এটা সংস্কৰণ ৰখা হয়: ফিল্ড-লাইন বিভাজন, পূৰ-পঢ়া উইণ্ড’ৰ, chunked ট্ৰান্সফাৰ ডিক’ডিং আৰু কানেকচন/ফ্ৰেমিং ফিল্ডৰ ফ’ল্ডিং। RFC 9110 token তালিকা আৰু নিয়ন্ত্ৰণ-বাইট স্কেনিং [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)-ৰ পৰা লোৱা, HTTP/2, HTTP/3-ৰ সৈতে উমৈহতীয়া। প্ৰতিটো প্ৰ’ট’কল লেয়াৰে কেৱল নিজৰ শুৰুৱা লাইন, দিশ-নীতি আৰু ত্ৰুটি-মেপিং ৰাখে।

## মূল বৈশিষ্ট্য

- উমৈহতীয়া নিয়ন্ত্ৰণ-বাইট স্কেনিংয়ে মেচিন-ৱৰ্ড অনুসৰি একেবাৰে আটাটা বাইট পৰীক্ষা কৰে; token তালিকা কম্পাইল-সময়ত তৈয়াৰ কৰা হয়।
- ফিল্ড-নাম আৰু ফিল্ড-মান—দুয়োটাই পঢ়া উইণ্ড’ৰৰ বাইট-পৰিসৰ; ফিল্ড বিভাজন কৰাত কোনো বিষয়বস্তু কপি কৰা নহয়।
- পঢ়া উইণ্ড’য়ে কেৱল ইতিমধ্যে ব্যৱহাৰ হোৱা অৱস্থান আগবাঢ়ায়, বাইট স্থানান্তৰ নকৰে; সম্পূৰ্ণ হেডাৰক একেটা ব্লকৰ zero-copy দৃষ্টি হিচাপে পোনপটীয়াকৈ বিভাজন কৰা হয়।
- একমাত্ৰ ইনক্ৰিমেণ্টেল হেডাৰ স্কেনাৰে লাইন কাৰছৰ, CRLF আৰু খালী-লাইন নিৰ্ণয়, ফিল্ড-গণনা আৰ
- `Connection`、`Content-Length` আৰু `Transfer-Encoding`-ৰ ফিল্ড ফোল্ডিং এই crate-ত এবাৰেই স্থাপন কৰা হয়; দুয়ো প্ৰান্তে কেৱল পুনৰাবৃত্ত দৈৰ্ঘ্য আৰু অজ্ঞাত coding-ৰ নীতি বাছি লয়।
- chunked ডিক'ডাৰে কেৱল state machine-টো সংৰক্ষণ কৰে; পঢ়াৰ window, স্থানান্তৰণ আৰু timeout সংযোগে যোগান ধৰে।
- একেটা ত্ৰুটি-প্ৰকাৰে smuggling、protocol、field、সীমা অতিক্ৰম、EOF、timeout আৰু স্থানান্তৰণ বিফল-ৰ মাজত পাৰ্থক্য কৰে; দুয়ো প্ৰান্তে নিজ নিজ ত্ৰুটিলৈ মেপ কৰে।
- কেৱল `hio_buf`、`hio_exec` আৰু `hio_trait`-ৰ ওপৰত নিৰ্ভৰ কৰে; কোনো নিৰ্দিষ্ট স্থানান্তৰণ বা event loop-ৰ সৈতে বান্ডল নকৰে।

## ব্যৱহাৰ

এটালী ফিল্ড ভাঙি লোৱা:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name আৰু field.val-এ ইনপুট বাইটবোৰ borrow কৰে।
```

যিকোনো `AsyncReadRent` স্থানান্তৰণত header পঢ়ি, তাৰ পিছত chunked body পঢ়া:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// পূৰ্ণ header অন্তৰ্ভুক্ত নোহোৱালৈকে পঢ়াৰ window-ত নিৰন্তৰভাৱে পূৰণ কৰি, তাৰ পিছত header-টো বিচ্ছেদ কৰা।
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // বাইটবোৰ caller-ক দি তাৰ পিছত consume কৰা।
  body.consume(cnt);
}
```

## ইণ্টাৰফেচ

- ব্যাকৰণ: `is_tchar`、`is_token`、`field_split`、`trim_ows`、`check_trailer`、`has_bad_ctl`、`has_bad_field_ctl`、`find_byte`、`find_lf`、`find_colon`।
- পৰিসৰ: `Span`、`HeaderSpan`、`HeaderView`、`Field`、`INLINE_SPAN_CNT`।
- ফ্ৰেমিং ফোল্ডিং: `Framing`、`FramingErr`、`ContentLenPolicy`।
- পঢ়াৰ window: `Recv`।
- header স্কেনিং: `HeadScan`、`HeadLine`।
- body: `BodyMode`、`BodyReader`、`H1Cfg`、`DEFAULT_MAX_HEAD_LEN`।
- ত্ৰুটি: `FrameErr`、`TXT_BARE_LF`, আৰু ক্লায়েণ্ট-ছাৰ্ভাৰ যৌথভাৱে ব্যৱহাৰ কৰা `text` পাঠ।
