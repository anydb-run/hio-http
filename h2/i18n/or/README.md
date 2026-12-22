[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ଇଂରାଜୀ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![ସରଳ ଚୀନୀ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio କ୍ଲାଏଣ୍ଟ ଓ ସର୍ଭରର ସାଧାରଣ HTTP/2 ଲାଇନ୍-ଫର୍ମାଟ୍ ପ୍ରିମିଟିଭ୍।

ଏହା ଦୁଇ ପକ୍ଷ ସମ୍ମେଳିତ ରଖିବାକୁ ବାଧ୍ୟତାମୂଳକ ଅଂଶଗୁଡ଼ିକୁ ଏକାଠି ରଖେ: RFC 7541 HPACK, RFC 9113 ଫ୍ରେମ୍ ଏନକୋଡିଂ/ଡିକୋଡିଂ, ଏବଂ ସିଙ୍ଗଲ୍-କୋରେ ଜେନେରେସନ୍ ବ୍ରଡ଼କାଷ୍ଟ ଗେଟ୍। ବଫର ସର୍ବତ୍ର `hio_buf::LocalBuf` ବ୍ୟବହୂତ ହୁଏ; ଡିକୋଡ୍ ହୋଇଥିବା ଫିଲ୍ଡ ଓ ଫ୍ରେମ୍ ପେଲୋଡ୍ ଟ୍ରାନ୍ସମିସନ୍ ରିଡ୍ ୱିଣ୍ଡୋକୁ ସୂଚିତ କରେ, ଆଉ କପି ହୁଏ ନାହିଁ। ମଡ୍ୟୁଲ୍‌ଗୁଡ଼ିକ ପରସ୍ପରଠାରୁ ସ୍ୱାଧୀନ, କଲର୍ କେବଳ ଆବଶ୍ୟକ ଅଂଶ ଆମ୍ଦାନୀ କରେ।

## ମୁଖ୍ୟ ବୈଶିଷ୍ଟ୍ୟ

- HPACK ଷ୍ଟାଟିକ୍ ଟେବୁଲ୍ କମ୍ପାଇଲ୍ ସମୟରେ ଜେନେରେଟ୍ ହୁଏ; ସାଧାରଣ ଫିଲ୍ଡ ଏନକୋଡିଂ ପାଇଁ କେବଳ ଥରେ ଟେବୁଲ୍ ଲୁକଅପ୍ ଆବଶ୍ୟକ—ସ୍କାନ୍ କିମ୍ବା ଆଲୋକେସନ୍ ହୁଏ ନାହିଁ।
- Huffman ଟେବୁଲ୍ `hio_http_base`ରୁ ନିଆଯାଇଛି; ଡିକୋଡିଂରେ 12-ବିଟ୍ ଫାଷ୍ଟ ଟେବୁଲ୍ ଦ୍ୱାରା ଥରେରେ ଗୋଟିଏ ବା ଦୁଇଟି ସିମ୍ବଲ୍ ଡିକୋଡ୍ ହୁଏ, ଦୀର୍ଘ କୋଡ୍ ପାଇଁ ସ୍ପେସିଫିକେସନ ଅନୁଯାୟୀ ବିଟ୍-ଦର-ବିଟ୍ ଡିକୋଡିଂରେ ଫେରିଯାଏ; ପ୍ୟାଡିଂ ବିଟ୍, ଅନ୍ତର୍ଭୁକ୍ତ EOS ଓ ଅନୁଣ୍ଡେଲ୍ ସୀମା—all verified।
- ଡାଇ
- ଡିକୋଡର୍ କଲରର ସୀମା ଅତିକ୍ରମ କଲେ ମଧ୍ୟ ସମ୍ପୂର୍ଣ୍ଣ ହେଡର୍ ବ୍ଲକ୍‌କୁ ଖାପିବ, ଯାହାଦ୍ୱାରା ସେୟାର୍ ଡାଇନାମିକ୍ ଟେବୁଲ୍‌କୁ ବିପରୀତ ପକ୍ଷ ସହ ସିଙ୍କ୍‌ରେ ରଖାଯାଏ; ସୀମା ଅତିକ୍ରମ ହେଲେ କେବଳ ସମ୍ପୃକ୍ତ ଷ୍ଟ୍ରିମ୍‌ଟି ବିଫଳ ହୁଏ।
- ଫ୍ରେମ୍ ରିଡର୍ ସେହି ଗୋଟିଏ ରିଡ୍ ୱିଣ୍ଡୋକୁ ପୁନଃବ୍ୟବହାର କରେ; ସମ୍ପୂର୍ଣ୍ଣ ଫ୍ରେମ୍‌କୁ ସିଧାସଳଖ ୱିଣ୍ଡୋ ଭ୍ୟୁରେ ବିଭକ୍ତ କରାଯାଏ, ଛୋଟ ଫ୍ରେମ୍‌ଗୁଡ଼ିକ ରିଡ୍ ସଂଖ୍ୟା ବଢ଼ାଏ ନାହିଁ, ଏବଂ ଅଲଗା ଆବଣ୍ଟନ ମଧ୍ୟ କରାଯାଏ ନାହିଁ।
- ଜେନେରେସନ୍ ବ୍ରଡକାଷ୍ଟ ଗେଟ୍ `Cell<u64>` ଦ୍ୱାରା ଜେନେରେସନ୍‌କୁ ରେକର୍ଡ କରେ; ଅପେକ୍ଷାକାରୀମାନେ ପ୍ରଥମେ ଜେନେରେସନ୍‌କୁ ପ୍ରତିସ୍ଥାପନ କରି ତା’ପରେ ରେଜିଷ୍ଟର୍ ହୁଅନ୍ତି, ତେଣୁ ଯାଞ୍ଚ ଓ ରେଜିଷ୍ଟରେସନ୍ ମଧ୍ୟରେ ଘଟିଥିବା ଅବସ୍ଥା ପରିବର୍ତ୍ତନରୁ ଜାଗ୍ରତକରଣ ହରାଇଯାଏ ନାହିଁ।
- ପ୍ରତ୍ୟେକ ଅପେକ୍ଷା ସମୟରେ ଏକ ସ୍ୱାଧୀନ ନୋଡ୍ ରଖାଯାଏ; ସେହି ଗୋଟିଏ ଟାସ୍କ ୱେକର୍‌କୁ ସେୟାର୍ କରୁଥିବା ଅନେକ ଅପେକ୍ଷା ପରସ୍ପରକୁ ଜାଗ୍ରତ କରନ୍ତି କିମ୍ବା ବାତିଲ୍ କରନ୍ତି ନାହିଁ।
- କେବଳ `hio_buf`, `hio_sync` ଏବଂ `hio_trait` ଉପରେ ନିର୍ଭର କରେ; କୌଣସି ନିର୍ଦ୍ଦିଷ୍ଟ ଟ୍ରାନ୍ସପୋର୍ଟ କିମ୍ବା ଇଭେଣ୍ଟ ଲୁପ୍‌ ସହ ବନ୍ଧାଯାଇ ନଥାଏ।

## ବ୍ୟବହାର

ତିନୋଟି ମଡ୍ୟୁଲ୍‌କୁ ଅଲଗା ଅଲଗା ଆଣିହୁଏ। ଗୋଟିଏ ଫ୍ରେମ୍ ପଢ଼ିବା:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx ହେଉଛି ଯେକୌଣସି AsyncReadRent ଟ୍ରାନ୍ସପୋର୍ଟ।
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id ଏବଂ frame.payload
}
```

ରିକ୍ୱେଷ୍ଟ ହେଡର୍ ବ୍ଲକ୍ ଡିକୋଡ୍ କରିବା:

```rust
use hio_h2::hpack::HpackDecoder;

// raw ହେଉଛି ସମ୍ପୂର୍ଣ୍ଣ ହେଡର୍ ବ୍ଲକ୍‌ର LocalBuf।
let mut dec = HpackDecoder::new();
// max_list_size ହେଉଛି RFC 9113 6.5.2 ଅନୁସାରେ header list size।
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name ଏବଂ field.val ହେଉଛି LocalBuf ଭ୍ୟୁ।
  }
}
```

ଗୋଟିଏ ଫିଲ୍ଡକୁ ଏନ୍‌କୋଡ୍ କରିବା:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

ସେୟାର୍ ଅବସ୍ଥାର ପରିବର୍ତ୍ତନକୁ ଅପେକ୍ଷା କରିବା:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## ଇଣ୍ଟରଫେସ୍

- `frame`: `Frame` ଏବଂ `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, ଏବଂ ଫ୍ରେମ୍ ପ୍ରକାର, ଫ୍ଲାଗ୍, ତ୍ରୁଟି କୋଡ୍, ସେଟିଂ ଚିହ୍ନକ ଓ ଆକାର ସ୍ଥିରାଙ୍କ।
- `head`：`PendingHead`、`HeadFragErr` ଓ `MAX_EMPTY_FRAG`—ବାଇଟ୍ ସୀମା ଓ ଖାଲି ଫ୍ରେମ୍ ବଜେଟ୍ ଅନୁସାରେ `CONTINUATION` ମଧ୍ୟରେ ବିସ୍ତୃତ ହେଡର ବ୍ଲକ୍‌ଗୁଡ଼ିକୁ ବୃଦ୍ଧିମାନ ଭାବେ ଯୋଡ଼ିଥାଏ।
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` ଏବଂ `ENTRY_OVERHEAD`, ଟ୍ରେଲର୍ ସେକ୍ସନ୍ ଯାଞ୍ଚ `trailer_ok`, Huffman ଏନ୍‌କୋଡିଂ-ଡିକୋଡିଂ `hio_http_base` ଦ୍ୱାରା ପୁନଃ-ଏକସପର୍ଟ୍ କରାଯାଏ: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`।
- `gate`: `Gate::new`, `ver`, `bump` ଏବଂ `wait`।
- `mux`：କ୍ଲାଏଣ୍ଟ ଓ ସର୍ଭର ଉଭୟଙ୍କ ପାଇଁ ସାଧାରଣ ସଂଯୋଗ ମଲ୍ଟିପ୍ଲେକ୍ସିଂ ଷ୍ଟେଟ୍ ମେସିନ୍ (`conn::{Conn, Slot, Role, Fail}`), ରିସିଭ୍ ୱିଣ୍ଡୋ ଓ କ୍ରେଡିଟ୍ ମାପନ (`flow::{ConnFlow, StreamFlow}`), ଷ୍ଟ୍ରିମ୍ ଚିହ୍ନା ସ୍ପେସ୍ (`id::StreamId`), ଆଉଟ୍‌ଗୋଇଂ ଫ୍ରେମ୍ କ୍ୟୁ (`out::{Out, MAX_PENDING_CTRL}`), ବ୍ୟାଚ୍-ରାଇଟ୍ କାର୍ଯ୍ୟ (`pump::{Writer, write_pump}`, `Unsupported` ପାଇଁ ସ୍ୱୟଂଚାଳିତ କ୍ରମିକ ଫଲ୍‌ବ୍ୟାକ୍ ସମର୍ଥନ ସହିତ), ଓ ଫ୍ଲୋ-କଣ୍ଟ୍ରୋଲ୍ ବଡି ପଠନ (`send::{Env, SendSlot, SendEnd, send_body}`)।
