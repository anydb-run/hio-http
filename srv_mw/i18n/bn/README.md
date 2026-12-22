[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ইংরেজি](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![সরলীকৃত চীনা](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv)-এর সাধারণ HTTP মিডলওয়্যার: বিশ্বাসযোগ্য ক্লায়েন্ট IP, CORS, অনুরোধ-বডির আকারের সীমা এবং অনুরোধের সময়সূচির লগ।

মিডলওয়্যারটি কেবল অনুরোধের হেডার, সংযোগের বিপরীত পক্ষ এবং অনুরোধের অ্যাট্রিবিউট পড়ে; এটি RPC-এর ফ্রেম বিভাজন, ডিভাইস কুকি ও যাচাইকরণ কোড চেনে না, তাই সাধারণ সার্ভার অ্যাপ্লিকেশন ও RPC কর্নেল একই স্তরের সেট ভাগ করে নিতে পারে।

## বৈশিষ্ট্য

- `RealIp` ক্রমানুসারে `CF-Connecting-IP`, `X-Real-IP` এবং `X-Forwarded-For`-এর শেষ আইটেম থেকে ক্লায়েন্টের ঠিকানা বিশ্লেষণ করে, `ip:port` এবং `[ipv6]:port` সমর্থন করে। স্পষ্টভাবে বিশ্বাসযোগ্যতা সক্রিয় করা হলেই প্রক্সি হেডার পড়া হয়; একক-মানের হেডার ঠিক একবার উপস্থিত থাকতে হবে এবং সম্পূর্ণ মান হিসেবে বিশ্লেষিত হতে হবে—পুনরাবৃত্তি বা অর্ধ-বিরাম থাকলেই প্রত্যাখ্যান করা হয়। উপরোক্ত ক্রমে প্রথম উপস্থিত হেডারটিই একচেটিয়াভাবে বিশ্লেষণ করা হয়; কোনো প্রার্থী হেডার না থাকলে বা সেটি বিশ্লেষণযোগ্য না হলে সংযোগের বিপরীত পক্ষে ফিরে যায়। হেডার আলাদাভাবে বিশ্লেষণ করতে `RealIp::parse_head` কল করুন।
- `set_real_ip` বিশ্লেষিত `IpAddr` অনুরোধের অ্যাট্রিবিউটে লেখে, `real_ip_of` / `real_ip_of_attr` সেটি পড়ে এবং বিপরীত পক্ষে ফিরে যায়। `Ip` ঠিকানাকে অনুরোধ-মান হিসেবে প্যাকেজ করে।
- `Cors` `Access-Control-Request-Method`-সহ প্রিফ্লাইট `OPTIONS` অনুরোধকে `204` দিয়ে উত্তর দেয় এবং অনুমোদিত পদ্ধতি ও অনুরোধ-হেডার প্রকাশ করে; সাধারণ `OPTIONS` স্বাভাবিকভাবেই রুটিংয়ে প্রবেশ করে। `Cors::new` ডিফল্টতে যেকোনো উৎস অনুমোদন করে এবং ক্রেডেনশিয়াল সংযুক্ত করে না; ফলে প্রতিক্রিয়ায় `*` থাকে এবং ক্রেডেনশিয়াল-সংক্রান্ত কোনো ফিল্ড থাকে না। `with_credential(true)` দিয়ে স্পষ্টভাবে ক্রেডেনশিয়াল সক্রিয় করা হয়; এরপর ওয়াইল্ডকার্ড নীতি `*`-এর পরিবর্তে অনুরোধের উৎস প্রতিফলিত করে। অনুরোধের উৎসের ওপর নির্ভরশীল নীতি, অনুরোধে উৎস না থাকলেও সর্বদা `Vary: Origin` পাঠায়। পুনরাবৃত্ত `Origin` প্রত্যাখ্যান করা হয়: এগুলো প্রিফ্লাইটে অংশ নেয় না এবং প্রতিফলিতও হয় না। `CorsOrigin` যেকোনো উৎস, প্রতিফলিত উৎস ও নির্দিষ্ট তালিকা সমর্থন করে। ডিফল্ট অনুরোধ-হেডারে কেবল `content-type` অনুমোদিত থাকে; অন্যান্য হেডার `allow_header` দিয়ে স্পষ্টভাবে যোগ করতে হয়।
- `BodyLimit` ঘোষিত দৈর্ঘ্য বা গৃহীত অনুরোধ-বডি সীমা অতিক্রম করলে `413` দিয়ে প্রত্যাখ্যান করে।
- `TraceLog` `log`-এর মাধ্যমে `hio_srv_mw::trace` লক্ষ্যে পদ্ধতি, পথ, চূড়ান্ত স্ট্যাটাস কোড, বিশ্লেষিত ক্লায়েন্ট ঠিকানা এবং সময়সূচি প্রদর্শন করে, এবং কাঠামোবদ্ধ kv-তে প্রতিক্রিয়ার বাইট সংখ্যা `byte` ও অস্বাভাবিক স্ট্রিম পরিণতি `outcome` সংযুক্ত করে। অ-স্ট্রিমিং বাফারযুক্ত প্রতিক্রিয়ার ক্ষেত্রে, মিডলওয়্যার ফেরত দেওয়ার সময় `byte`-এর মান `Response::body_len` নেওয়া হয়, যা সার্ভারের অন্তর্নিহিত কম্প্রেশন এবং `CompressLayer::new` / `with_cfg`-এর লেখার পর্যায়ের এনকোডিংয়ের আগেই নির্ণয় করা হয়; যদি কাস্টম স্ট্যাক `CompressLayer::with_stack` ব্যবহার করা হয় এবং বাফারযুক্ত প্রতিক্রিয়ার এনকোডিং-পরবর্তী দৈর্ঘ্যও হিসাব করতে চাওয়া হয়, তবে `CompressLayer::with_stack`-কে `TraceLog`-এর ভেতরের স্তরে স্থাপন করতে হবে। সাধারণ স্ট্রিমিং এবং বিলম্বিত হেডার-লেখার প্রতিক্রিয়ার ক্ষেত্রে, লগ স্ট্রিম শেষ বা বাতিল হওয়ার পর পাঠানো হয়; সময়সূচি, স্ট্যাটাস কোড ও `byte`—সবই কম্প্রেসড বাস্তব অনলাইন-লেখা বাইট অনুযায়ী রেকর্ড করা হয়; স্ট্যাটাস কোড ও স্ট্রিমের পরিণতি অনুযায়ী লগের মাত্রা স্বয়ংক্রিয়ভাবে `Info`, `Warn` (4xx বা `aborted`) অথবা `Error` (5xx বা `io_err`) নির্ধারণ করা হয়; লক্ষ্যে `Error` সক্রিয় না থাকলে সময়সূচি পরিমাপ করা হয় না।

## ব্যবহার

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // ক্রেডেনশিয়ালসহ উৎস এবং যাচাইকরণ-হেডার স্পষ্টভাবে অনুমোদন করতে হবে
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // পরে নিবন্ধিত স্তরগুলো বাইরের স্তরে থাকে; RealIp প্রথমে ঠিকানা বিশ্লেষণ করে, তারপরই TraceLog প্রকৃত ক্লায়েন্ট IP রেকর্ড করতে পারে
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

এই স্তরগুলো সরাসরি `hio_srv`-এর রাউটারেও সংযুক্ত করা যায়।

`Ip` এক্সট্র্যাক্টরের মাধ্যমে RPC কর্নেলে সংযুক্ত হয়:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## ইন্টারফেস

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; `Layer` বাস্তবায়ন করে।
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: টাইপযুক্ত লেখা ও পড়ার ফাংশন; অ্যাট্রিবিউট কীটি অভ্যন্তরীণ ধ্রুবক এবং কেবল `IpAddr` সংরক্ষণ করতে পারে।
- `Ip`: `get`, এবং প্রকাশিত ঠিকানা-ফিল্ড; `hix::Extract` বাস্তবায়ন করে, ব্যবসায়িক ফাংশনগুলো `Ext<Ip>` ব্যবহার করে গ্রহণ করে।
- `Cors` এবং `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`।
- `BodyLimit`: `new`।
- `TraceLog`: `new`।
