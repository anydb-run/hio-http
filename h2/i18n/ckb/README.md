[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ئینگلیزی](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![چینی سادەکراو](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

پرایمەتڤەکانی فۆرماتی هێڵی HTTP/2 کە بە هاوبەشی لەلایەن کلایەنت و سێرڤەری hio بەکاردێن.

ئەو بەشەیانە کە هەردوو لایەن دەبێت هاوتابن پێکەوە ڕێکخستووە: HPACKی RFC 7541، کۆدکردن و کۆدشکاندنی فریمەکانی RFC 9113، هەروەها دەرگای پەخشکردنی نەوە لەسەر یەک ناوک. هەموو بافەرەکان بە شێوەی یەکگرتوو `hio_buf::LocalBuf` بەکاردەهێنن؛ مەیدانە کۆدشکێنراوەکان و باربەری فریمەکان ئاماژە بە پەنجەرەی خوێندنەوەی گواستنەوە دەکەن و چیتر کۆپیاناکرێن. مۆدیولەکان لە یەکتر سەربەخۆن و بانگکەر تەنها ئەو بەشانە دەهێنێتەوە کە پێویستە.

## تایبەتمەندییە سەرەکییەکان

- خشتەی جێگیری HPACK لە کاتی کۆمپایلکردندا دروست دەکرێت؛ کۆدکردنی مەیدانە باوەکان تەنها پێویستی بە یەک جار گەڕان لە خشتەدا هەیە، بێ کەشکردنەوە و بێ تەرخانکردنی بیرگە.
- خشتەی Huffman لە `hio_http_base` دێت؛ کۆدشکاندن بە خشتەی خێرای 12-بیتییەوە یەکجار یەک تا دوو هێما دەشکێنێت، بۆ کۆدە درێژەکانیش دەگەڕێتەوە بۆ کۆدشکاندنی یەک-بیت-بە-بیت بەپێی پێوانە؛ پڕکردنەوەکان، EOSی ناوخۆ و سنووری فراوانکردن هەموویان دەپشکنێن.
- خشتەی دینامیکی بایتەکانی تۆمارەکان لە یەک `LocalBufMut`دا کۆدەکاتەوە و تەنها بۆ دیسکریپتەرەکان ئیندێکسی بازنەیی بەڕێوەدەبات؛ زنجیرەی هاشی ناو ناوبەناو دەکات کە هەم هاوتاکردنی ورد و هەم هاوتاکردنی تەنها بە ناو تەنها یەک جار پەڕینەوە پێویست بێت.
- کۆدشکێنەر تەنانەت ئەگەر سنووری بانگکەر تێپەڕێنێت، هەموو بلۆکی سەری بە تەواوی دەخواتەوە بۆ ئەوەی خشتەی دینامیکی هاوبەش لەگەڵ لایەنی بەرامبەر هاوکات بمێنێتەوە؛ تێپەڕاندنی سنوور تەنها دەبێتە هۆی شکستی ئەو ڕەوتە.
- خوێنەری فریم هەمان پەنجەرەی خوێندنەوە دووبارە بەکاردەهێنێت؛ فریمی تەواو ڕاستەوخۆ بە دیدگای پەنجەرەکە دابەش دەکرێت، فریمە بچووکەکان ژمارەی خوێندنەوە زیاد ناکەن و هیچ تەرخانکردنێکی جیاوازیش ناکرێت.
- دەرگای پەخشکردنی نەوە `Cell<u64>` بۆ تۆمارکردنی نەوە بەکاردەهێنێت؛ چاوەڕێکەرەکان سەرەتا نەوەکە جێگۆڕکێ دەکەن و پاشان تۆمار دەبن، بۆیە گۆڕانی دۆخی ڕوویداوە لە نێوان پشکنین و تۆمارکردندا هەڵخەندنان لەدەست نادرێت.
- هەر چاوەڕێکردنێک گرێیەکی سەربەخۆ هەڵدەگرێت؛ چاوەڕێکردنە چەندانەی هاوبەش لە هەمان هەڵخەندەری ئەرکدا، یەکتریان هەڵناخەنەوە و هەڵناوەشێننەوە.
- تەنها پشت بە `hio_buf`، `hio_sync` و `hio_trait` دەبەستێت و بە هیچ گواستنەوە یان بازنەی ڕووداوێکی دیاریکراو بەستراو نییە.

## بەکارهێنان

سێ مۆدیولەکە دەتوانرێت بە جیا هێنرێنەوە. خوێندنەوەی یەک فریم:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx هەر گواستنەوەیەکی AsyncReadRentە.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind، frame.flag، frame.id و frame.payload
}
```

کۆدشکاندنی بلۆکی سەری داواکاری:

```rust
use hio_h2::hpack::HpackDecoder;

// raw بلۆکی تەواوی سەرە، واتە LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size هەمان header list sizeی بەندی 6.5.2ی RFC 9113ە.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name و field.val دیدگای LocalBufن.
  }
}
```

کۆدکردنی مەیدانێک:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

چاوەڕوانبوون بۆ گۆڕانی دۆخی هاوبەش:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## ڕووکارەکان

- `frame`: `Frame` و `FrameReader`، `read_frame`، `read_frame_bounded`، `body_range`، `read_u32`، `frame_buf`، `head_buf`، `data_head`، `goaway_payload`، `setting_frame`، هەروەها جۆری فریم، ئاماژەکان، کۆدەکانی هەڵە، ناساندنەکانی ڕێکخستن و نرخی جێگیر بۆ قەبارە.
- `head`：`PendingHead`، `HeadFragErr` و `MAX_EMPTY_FRAG`، بەپێی سنووری بایت و بودجەی فریمی بەتاڵ، بلۆکە سەرەتاییەکانی سەر `CONTINUATION` بە شێوەی زیادەکراو لە یەکەوە دەبەستنەوە.
- `hpack`: `HpackEncoder`، `HpackDecoder`، `DecodedBlock`، `HpackField`، `HpackError`، `MAX_DYNAMIC_TABLE_SIZE` و `ENTRY_OVERHEAD`، پشکنینی بەشی کۆتایی بە `trailer_ok`، کۆدکردن و کۆدشکاندنی Huffman لەلایەن `hio_http_base`ەوە دووبارە دەردەخرێن: `huffman_encode`، `huffman_encode_into`، `huffman_len`، `huffman_decode`.
- `gate`: `Gate::new`، `ver`، `bump` و `wait`.
- `mux`：ماشینی دۆخی چەندڕێکخستنەوەی پەیوەندیی هاوبەشی کڕیار و سێرڤەر (`conn::{Conn, Slot, Role, Fail}`)، پەنجەرەی وەرگرتن و پێوانەکردنی بەڵگە (`flow::{ConnFlow, StreamFlow}`)، بۆشایی ناسنامەی ڕەوت (`id::StreamId`)، ڕیزەی فریمی دەرچوو (`out::{Out, MAX_PENDING_CTRL}`)، ئەرکی نووسینی کۆمەڵەیی (`pump::{Writer, write_pump}`، بە پشتگیری لە گەڕانەوەی خۆکار و ڕیزبەندیی `Unsupported`) و ناردنی ناوەڕۆک بە ڕێکخستنی ڕەوت (`send::{Env, SendSlot, SendEnd, send_body}`).
