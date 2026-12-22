[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ইংরেজি](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![সরলীকৃত চীনা](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio ক্লায়েন্ট ও সার্ভার—উভয়ের জন্যই ব্যবহৃত HTTP/2 লাইন-ফরম্যাট প্রিমিটিভ।

এটি দুই পক্ষকেই অবশ্যই একই রাখতে হয় এমন অংশগুলো একত্রে রেখেছে: RFC 7541 HPACK, RFC 9113 ফ্রেম এনকোডিং-ডিকোডিং এবং সিঙ্গেল-কোরে ডাইমেনশন-ব্রডকাস্ট গেট। বাফারের জন্য সর্বত্র `hio_buf::LocalBuf` ব্যবহৃত হয়; ডিকোড করা ফিল্ড ও ফ্রেম পেলোড ট্রান্সমিশনের রিড উইন্ডোর দিকে নির্দেশ করে, আর কপি করা হয় না। মডিউলগুলো পরস্পর স্বাধীন; কলার শুধু প্রয়োজনীয় অংশই ইনক্লুড করে।

## মূল বৈশিষ্ট্য

- HPACK-এর স্ট্যাটিক টেবিল কম্পাইল সময়েই তৈরি হয়; সচরাচর ব্যবহৃত ফিল্ড এনকোড করতে শুধু একবার টেবিল-লুকআপ ও ম্যাচিং করলেই হয়—কোনো স্ক্যানিং বা অ্যালোকেশন হয় না।
- Huffman টেবিলটি `hio_http_base` থেকে আসে; ডিকোডিংয়ে ১২-বিটের দ্রুত টেবিল ব্যবহার করে একবারে এক বা দুটি সিম্বল ডিকোড করা হয়, আর দীর্ঘ কোডের ক্ষেত্রে মানদণ্ড অনুযায়ী বিট-বাই-বিট ডিকোডিংয়ে ফিরে যাওয়া হয়; প্যাডিং বিট, অন্তর্নিহিত EOS এবং এক্সপ্যানশনের সীমা—সবই যাচাই করা হয়।
- ডাইনামিক টেবিলের এন্ট্রি-বাইটগুলো একটি `LocalBufMut`-এ কেন্দ্রীভূত করা হয়; শুধু ডেস্ক্রিপ্টরের জন্য একটি রিং ইনডেক্স বজায় রাখা হয়। নামের হ্যাশ চেইনের কারণে নির্ভুল ম্যাচিং এবং শুধু নাম-ভিত্তিক ম্যা
- ডিকোডার কলারের সীমা অতিক্রম করলেও সম্পূর্ণ হেডার ব্লক কনজুম করে, যাতে শেয়ারড ডাইনামিক টেবিলটি পিয়ারের সাথে সিঙ্ক থাকে; সীমা ছাড়ালে শুধু সংশ্লিষ্ট স্ট্রিমটি ব্যর্থ হয়।
- ফ্রেম রিডার একই রিড উইন্ডো পুনর্ব্যবহার করে; সম্পূর্ণ ফ্রেম উইন্ডোর ভিউ হিসেবে সরাসরি কাটা হয়, ছোট ফ্রেমের ক্ষেত্রে রিডের সংখ্যা বাড়ে না, আলাদা বরাদ্দও হয় না।
- জেনারেশন ব্রডকাস্ট গেট `Cell<u64>` দিয়ে জেনারেশন রেকর্ড করে; অপেক্ষমানরা প্রথমে জেনারেশন নিয়ে তারপর রেজিস্টার করে, যাচাই ও রেজিস্ট্রেশনের মাঝে ঘটে যাওয়া স্টেট পরিবর্তনে ওয়েকআপ হারায় না।
- প্রতিটি অপেক্ষা স্বতন্ত্র নোড ধরে রাখে; একই টাস্ক ওয়েকার ভাগ করা একাধিক অপেক্ষা পরস্পরকে ওয়েক বা ক্যান্সেল করে না।
- শুধুমাত্র `hio_buf`, `hio_sync` এবং `hio_trait`-এর ওপর নির্ভরশীল; কোনো নির্দিষ্ট ট্রান্সপোর্ট বা ইভেন্ট লুপের সাথে বাঁধা নেই।

## ব্যবহার

তিনটি মডিউল আলাদাভাবে ইমপোর্ট করা যায়। একটি ফ্রেম পড়া:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx যেকোনো AsyncReadRent ট্রান্সপোর্ট।
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id এবং frame.payload
}
```

রিকোয়েস্ট হেডার ব্লক ডিকোড করা:

```rust
use hio_h2::hpack::HpackDecoder;

// raw হলো সম্পূর্ণ হেডার ব্লকের LocalBuf।
let mut dec = HpackDecoder::new();
// max_list_size হলো RFC 9113 6.5.2-এর হেডার লিস্ট সাইজ।
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name এবং field.val হলো LocalBuf-এর ভিউ।
  }
}
```

একটি ফিল্ড এনকোড করা:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

শেয়ারড স্টেট পরিবর্তনে অপেক্ষা করা:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## ইন্টারফেস

- `frame`: `Frame` এবং `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, এবং ফ্রেমের ধরন, ফ্ল্যাগ, এরর কোড, সেটিং আইডেন্টিফায়ার ও সাইজ ধ্রুবক।
- `head`：`PendingHead`、`HeadFragErr` ও `MAX_EMPTY_FRAG`—বাইট সীমা ও খালি ফ্রেম বাজেট অনুযায়ী ধাপে ধাপে `CONTINUATION`-এর মাধ্যমে হেডার ব্লক সংযুক্ত করা হয়।
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` এবং `ENTRY_OVERHEAD`, ট্রেইলার ভ্যালিডেশন `trailer_ok`, Huffman এনকোডিং/ডিকোডিং `hio_http_base` থেকে রি-এক্সপোর্ট: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`।
- `gate`: `Gate::new`, `ver`, `bump` এবং `wait`।
- `mux`：ক্লায়েন্ট ও সার্ভার উভয়ের জন্য সাধারণ সংযোগ মাল্টিপ্লেক্সিং স্টেট মেশিন (`conn::{Conn, Slot, Role, Fail}`), রিসিভ উইন্ডো ও ক্রেডিট মিটারিং (`flow::{ConnFlow, StreamFlow}`), স্ট্রিম আইডেন্টিফায়ার স্পেস (`id::StreamId`), আউটগোয়িং ফ্রেম কিউ (`out::{Out, MAX_PENDING_CTRL}`), ব্যাচ রাইট টাস্ক (`pump::{Writer, write_pump}`, `Unsupported`-এর ক্ষেত্রে স্বয়ংক্রিয় ক্রমিক ফলব্যাক সমর্থন করে) এবং ফ্লো-কন্ট্রোল বডি প্রেরণ (`send::{Env, SendSlot, SendEnd, send_body}`)।
