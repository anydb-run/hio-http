[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ইংৰাজী](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![সৰলীকৃত চীনা](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio ক্লায়েণ্ট আৰু ছাৰ্ভাৰে উভয়েই ব্যৱহাৰ কৰা HTTP/2 ৰেখা-ফৰ্মেট প্ৰিমিটিভ।

ই দুয়োপক্ষে একে ৰাখিবলগীয়া অংশসমূহ একেলগে ৰাখে: RFC 7541 HPACK, RFC 9113 ফ্ৰেম এনকোডিং-ডিকোডিং, আৰু একক-কোৰৰ প্ৰজন্ম-ব্ৰডকাষ্ট গেট। বাফাৰত একেদৰে `hio_buf::LocalBuf` ব্যৱহাৰ কৰা হয়; ডিকোড কৰা ফিল্ড আৰু ফ্ৰেম লোডে প্ৰেৰণৰ ৰিডিং উইণ্ডোলৈ ইংগিত দিয়ে, আৰু আৰু কপি কৰা নহয়। মডিউলসমূহ পৰস্পৰ স্বতন্ত্ৰ; কলাৰে কেৱল প্ৰয়োজনীয় অংশহে অন্তৰ্ভুক্ত কৰে।

## মূল বৈশিষ্ট্যসমূহ

- HPACK-ৰ ষ্টেটিক টেবুল কম্পাইল সময়তে তৈয়াৰ কৰা হয়; সঘনাই ব্যৱহৃত ফিল্ড এনকোড কৰিবলৈ মাত্ৰ এবাৰ টেবুল-লুকআপ কৰিলেই হয়—স্কেন বা এলোকেচন নহয়।
- Huffman টেবুল `hio_http_base`-ৰ পৰা আহে; ডিকোডিংত ১২-বিটৰ দ্ৰুত টেবুলে একেবাৰে এটা বা দুটা চিহ্ন ডিকোড কৰে, দীঘল কোডৰ ক্ষেত্ৰত মানদণ্ড অনুসৰি বিটে বিটে ডিকোড কৰা পদ্ধতিলৈ ঘূৰি যায়; পেডিং বিট, অন্তৰ্নিহিত EOS আৰু এক্সপেণ্ডেচনৰ সীমা সকলো পৰীক্ষা কৰা হয়।
- ডাইনামিক টেবুলে এণ্ট্ৰিৰ বাইটসমূহ এটা `LocalBufMut`-ত কেন্দ্ৰীভূত কৰে; কেৱল ডেস্ক্ৰিপ্টৰৰ বাবে ৰিং ইণ্ডেক্স ৰক্ষণাবেক্ষণ কৰা হয়; নামৰ হেছ চেইনে সঠিক মিল আৰু কেৱল নামৰ মিল—দুয়োটাৰে বাবে মাত্ৰ এবাৰ ট্ৰাভাৰ্ছ প্ৰয়োজন হয়।
- ডিকোডাৰে কলাৰৰ সীমা অতিক্ৰম কৰিলেও সম্পূৰ্ণ হেডাৰ ব্লক গ্ৰহণ কৰি থাকে, যাতে শ্বেয়াৰ কৰা ডাইনামিক টেবুল বিপৰীত পক্ষৰ সৈতে সমকালীন থাকে; সীমা অতিক্ৰম হ'লে কেৱল সংশ্লিষ্ট ষ্ট্ৰীমটো ব্যৰ্থ হয়।
- ফ্ৰেম ৰিডাৰে একে ৰিডিং উইণ্ডো পুনৰ ব্যৱহাৰ কৰে; সম্পূৰ্ণ ফ্ৰেম পোনপটীয়াকৈ উইণ্ডো ভিউ হিচাপে বিভক্ত কৰা হয়, সৰু ফ্ৰেমে ৰিডিংৰ সংখ্যা বৃদ্ধি নকৰে আৰু পৃথক এলোকেচনো নকৰে।
- প্ৰজন্ম-ব্ৰডকাষ্ট গেটে `Cell<u64>`-ৰে প্ৰজন্ম মান ৰেকৰ্ড কৰে; অপেক্ষাকাৰীয়ে প্ৰথমে প্ৰজন্ম মান সলনি কৰি পৰিচয় নিবন্ধন কৰে, ফলত পৰীক্ষা আৰু নিবন্ধনৰ মাজত সংঘটিত অৱস্থাৰ পৰিৱৰ্তনৰ জাগৰণ হেৰাই নাযায়।
- প্ৰতিবাৰ অপেক্ষাৰ বাবে স্বতন্ত্ৰ ন'ড ধাৰণ কৰা হয়; একে টাস্ক জাগ্ৰক ব্যৱহাৰ কৰা একাধিক অপেক্ষাকাৰীয়ে পৰস্পৰক জগাব বা বাতিল নকৰে।
- কেৱল `hio_buf`, `hio_sync` আৰু `hio_trait`-ৰ ওপৰত নিৰ্ভৰশীল; কোনো নিৰ্দিষ্ট ট্ৰান্সমিছন বা ইভেণ্ট লুপৰ সৈতে বান্ধ খোৱা নাই।

## ব্যৱহাৰ

তিনিটা মডিউল পৃথকে পৃথকে অন্তৰ্ভুক্ত কৰিব পাৰি। এটা ফ্ৰেম পঢ়া:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx হৈছে যিকোনো AsyncReadRent ট্ৰান্সমিছন।
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id আৰু frame.payload
}
```

অনুৰোধ হেডাৰ ব্লক ডিকোড কৰা:

```rust
use hio_h2::hpack::HpackDecoder;

// raw হৈছে সম্পূৰ্ণ হেডাৰ ব্লকৰ LocalBuf।
let mut dec = HpackDecoder::new();
// max_list_size হৈছে RFC 9113 6.5.2-ৰ header list size।
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name আৰু field.val হৈছে LocalBuf ভিউ।
  }
}
```

এটা ফিল্ড এনকোড কৰা:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

শ্বেয়াৰ কৰা অৱস্থাৰ পৰিৱৰ্তন অপেক্ষা কৰা:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## ইণ্টাৰফেচ

- `frame`: `Frame` আৰু `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, লগতে ফ্ৰেমৰ প্ৰকাৰ, ফ্লেগ, ত্ৰুটি কোড, ছেটিংগ চিনাক্তকাৰী আৰু আকাৰৰ ধ্ৰুৱকসমূহ।
- `head`:`PendingHead`, `HeadFragErr` আৰু `MAX_EMPTY_FRAG`, বাইট সীমা আৰু খালী ফ্ৰেম পৰিমাণ অনুসৰি `CONTINUATION` ৰ মাজেৰে হেডাৰ ব্লক ক্ৰমীয়ভাৱে সংযোগ কৰে।
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` আৰু `ENTRY_OVERHEAD`; ট্ৰেইলাৰ পৰীক্ষা `trailer_ok`; Huffman এনকোডিং-ডিকোডিং `hio_http_base`-ৰ পৰা পুনঃৰপ্তানি কৰা হৈছে: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`।
- `gate`: `Gate::new`, `ver`, `bump` আৰু `wait`।
- `mux`：ক্লায়েণ্ট আৰু ছাৰ্ভাৰ উভয়ে সাধাৰণকৈ ব্যৱহাৰ কৰা সংযোগ মাল্টিপ্লেক্সিং স্টেট মেছাইন (`conn::{Conn, Slot, Role, Fail}`), প্ৰাপ্তি উইণ্ড' আৰু ক্ৰেডিট গণনা (`flow::{ConnFlow, StreamFlow}`), স্ট্ৰিম চিহ্ন স্থান (`id::StreamId`), নিৰ্গম ফ্ৰেম কুই (`out::{Out, MAX_PENDING_CTRL}`), ব্যাচ লিখন কাম (`pump::{Writer, write_pump}`, `Unsupported` স্বতঃস্ফূৰ্ত ক্ৰমিক পিছলৈ যোৱা সমৰ্থিত) আৰু প্ৰৱাহ নিয়ন্ত্ৰিত মূল-দেহ পঠিওৱা (`send::{Env, SendSlot, SendEnd, send_body}`)।
