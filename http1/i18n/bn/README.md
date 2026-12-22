[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ইংরেজি](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![সরলীকৃত চীনা](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio ক্লায়েন্ট ও সার্ভারের যৌথভাবে ব্যবহৃত HTTP/1.1 বাইট-লেয়ার ফ্রেমিং।

দুই দিকে একই লাইন-ফরম্যাট বিশ্লেষণ করা হয়, তাই নিরাপত্তার জন্য সংবেদনশীল বিশ্লেষণ কোর কেবল একটি কপি রাখা হয়: ফিল্ড লাইন বিভাজন, প্রি-রিড উইন্ডো, chunked ট্রান্সমিশন ডিকোডিং এবং কানেকশন/ফ্রেমিং ফিল্ডের ফোল্ডিং। RFC 9110 টোকেন টেবিল ও নিয়ন্ত্রণ-বাইট স্ক্যানিং [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) থেকে নেওয়া হয়েছে এবং HTTP/2 ও HTTP/3-এর সঙ্গে যৌথভাবে ব্যবহৃত হয়। প্রতিটি প্রোটোকল লেয়ার কেবল নিজস্ব শুরুর লাইন, দিক-নীতি ও ত্রুটি ম্যাপিং রাখে।

## মূল বৈশিষ্ট্য

- যৌথ নিয়ন্ত্রণ-বাইট স্ক্যানিং মেশিন-ওয়ার্ড অনুযায়ী একবারে আটটি বাইট যাচাই করে; টোকেন টেবিল কম্পাইল সময়ে তৈরি হয়।
- ফিল্ডের নাম ও মান—উভয়ই রিড উইন্ডোর বাইট পরিসর; ফিল্ড বিভাজনের সময় কনটেন্ট কপি করা হয় না।
- রিড উইন্ডো কেবল ইতিমধ্যে ব্যবহৃত অবস্থান এগিয়ে নেয়, বাইট স্থানান্তর করে না; পূর্ণ হেডারকে সরাসরি একই ব্লকের জিরো-কপি ভিউ হিসেবে বিভাজন করা হয়।
- একমাত্র ইনক্রিমেন্টাল হেডার স্ক্যানার লাইন কার্সর, CRLF ও খালি লাইন শনাক্তকরণ, ফিল্ড গণনা এবং দুটি সীমা ধারণ করে; ক্লায়েন্ট ও সার্ভার কেবল শুরুর লাইন, দিক-নীতি ও ত্রুটি গঠন সরবরাহ করে।
- `Connection`, `Content-Length` এবং `Transfer-Encoding` ফিল্ডের ফোল্ডিং এই crate-এ একবারই বাস্তবায়ন করা হয়েছে; দুই প্রান্ত কেবল পুনরাবৃত্ত দৈর্ঘ্য ও অজানা কোডিংয়ের ক্ষেত্রে নীতি নির্বাচন করে।
- chunked ডিকোডার কেবল স্টেট মেশিন সংরক্ষণ করে; রিড উইন্ডো, ট্রান্সমিশন ও টাইমআউট কানেকশন থেকে প্রদান করা হয়।
- একটি মাত্র ত্রুটি-প্রকার দিয়ে স্মাগলিং, প্রোটোকল, ফিল্ড, সীমা অতিক্রম, EOF, টাইমআউট ও ট্রান্সমিশন ব্যর্থতা পার্থক্য করা হয়; দুই প্রান্ত নিজ নিজ ত্রুটিতে ম্যাপ করে।
- কেবল `hio_buf`, `hio_exec` ও `hio_trait`-এর ওপর নির্ভরশীল; কোনো নির্দিষ্ট ট্রান্সমিশন বা ইভেন্ট লুপের সঙ্গে বাঁধা নেই।

## ব্যবহার

এক লাইনের ফিল্ড বিভাজন:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name ও field.val ইনপুট বাইটকে বোরো করে।
```

যেকোনো `AsyncReadRent` ট্রান্সমিশন থেকে হেডার পড়ে, তারপর chunked বডি পড়ুন:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// পূর্ণ হেডার অন্তর্ভুক্ত না হওয়া পর্যন্ত রিড উইন্ডো পূরণ করে যান, তারপর হেডার বিভাজন করুন।
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // বাইট কলারকে হস্তান্তর করুন, তারপর সেগুলো ব্যবহার করুন।
  body.consume(cnt);
}
```

## ইন্টারফেস

- ব্যাকরণ: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`।
- পরিসর: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`।
- ফ্রেমিং ফোল্ডিং: `Framing`, `FramingErr`, `ContentLenPolicy`।
- রিড উইন্ডো: `Recv`।
- হেডার স্ক্যানিং: `HeadScan`, `HeadLine`।
- বডি: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`।
- ত্রুটি: `FrameErr`, `TXT_BARE_LF`, এবং ক্লায়েন্ট ও সার্ভারের যৌথ `text` টেক্সট।
