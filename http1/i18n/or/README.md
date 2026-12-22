[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ଇଂରାଜୀ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![ସରଳୀକୃତ ଚୀନୀ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio କ୍ଲାଏଣ୍ଟ ଓ ସର୍ଭର ଦ୍ୱାରା ସାଧାରଣ ଭାବରେ ବ୍ୟବହୃତ HTTP/1.1 ବାଇଟ୍-ସ୍ତରୀୟ ଫ୍ରେମ୍‌ବିଭାଜନ।

ଉଭୟ ଦିଗରେ ସମାନ ଲାଇନ୍ ଫର୍ମାଟ୍‌କୁ ବିଶ୍ଳେଷଣ କରାଯାଏ, ତେଣୁ ସୁରକ୍ଷା-ସମ୍ବେଦନଶୀଳ ବିଶ୍ଳେଷଣ କର୍ଣ୍ଣେଲ୍‌ରେ କେବଳ ଗୋଟିଏ ସଂସ୍କରଣ ରଖାଯାଏ: ଫିଲ୍ଡ ଲାଇନ୍ ଖଣ୍ଡବିଭାଜନ, ପୂର୍ବ-ପଠନ ୱିଣ୍ଡୋ, chunked ଟ୍ରାନ୍ସମିସନ୍ ଡିକୋଡିଂ ଏବଂ କନେକ୍ସନ୍/ଫ୍ରେମିଂ ଫିଲ୍ଡ ଫୋଲ୍ଡିଂ। RFC 9110 ଟୋକେନ୍ ଟେବୁଲ୍ ଓ କଣ୍ଟ୍ରୋଲ୍ ବାଇଟ୍ ସ୍କାନିଂ [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)ରୁ ଆସେ ଏବଂ HTTP/2, HTTP/3 ସହ ସାଧାରଣ ଭାବରେ ବ୍ୟବହୃତ ହୁଏ। ପ୍ରତ୍ୟେକ ପ୍ରୋଟୋକଲ୍ ସ୍ତର କେବଳ ନିଜର ଷ୍ଟାର୍ଟିଂ ଲାଇନ୍, ଦିଗ-ନୀତି ଓ ତ୍ରୁଟି ମ୍ୟାପିଂ ରଖେ।

## ମୁଖ୍ୟ ବୈଶିଷ୍ଟ୍ୟ

- ସାଧାରଣ କଣ୍ଟ୍ରୋଲ୍ ବାଇଟ୍ ସ୍କାନିଂ ମେସିନ୍-ୱର୍ଡ ପ୍ରତି ଥରେ ଆଠଟି ବାଇଟ୍ ଯାଞ୍ଚ କରେ, ଟୋକେନ୍ ଟେବୁଲ୍ କମ୍ପାଇଲ୍ ସମୟରେ ଜେନେରେଟ୍ ହୁଏ।
- ଫିଲ୍ଡ ନାମ ଓ ଫିଲ୍ଡ ମୂଲ୍ୟ—ଉଭୟ ପଠନ ୱିଣ୍ଡୋ ଉପରେ ବାଇଟ୍ ଅନ୍ତରାଳ; ଫିଲ୍ଡ ଖଣ୍ଡବିଭାଜନ କରିବାବେଳେ ବିଷୟବସ୍ତୁ କପି କରାଯାଏ ନାହିଁ।
- ପଠନ ୱିଣ୍ଡୋ କେବଳ ଉପଭୋଗିତ ସ୍ଥାନକୁ ଆଗକୁ ବଢ଼ାଇଥାଏ, ବାଇଟ୍ ସ୍ଥାନାନ୍ତର କରେ ନାହିଁ; ସମ୍ପୂର୍ଣ୍ଣ ହେଡର୍‌କୁ ସିଧାସଳଖ ସେହି ବ୍ଲକ୍‌ର ଜିରୋ-କପି ଭ୍ୟୁରେ ଖଣ୍ଡବିଭାଜନ କରାଯାଏ।
- ଏକମାତ୍ର ଇନ୍କ୍ରିମେଣ୍ଟାଲ୍ ହେଡର୍ ସ୍କାନର୍ ଲାଇନ୍ କର୍ସର୍, CRLF ଓ ଖାଲି ଲାଇନ୍ ଚିହ୍ନଟ, ଫିଲ୍ଡ ଗଣନା ଏବଂ ଦୁଇଟି ସର୍ବାଧିକ ସୀମା ରଖେ; କ୍ଲାଏଣ୍ଟ ଓ ସର୍ଭର କେବଳ ଷ୍ଟାର୍ଟିଂ ଲାଇନ୍, ଦିଗ-ନୀତି ଓ ତ୍ରୁଟି ଗଠନ ଯୋଗାଏ।
- `Connection`, `Content-Length` ଓ `Transfer-Encoding` ଫିଲ୍ଡର ଫୋଲ୍ଡିଂ ଏହି crateରେ କେବଳ ଥରେ କାର୍ଯ୍ୟକରୀତ ହୁଏ; ଉଭୟ ପକ୍ଷ କେବଳ ପୁନରାବୃତ୍ତିର ଦୈର୍ଘ୍ୟ ଓ ଅଜଣା coding ପାଇଁ ନୀତି ବାଛନ୍ତି।
- chunked ଡିକୋଡର୍ କେବଳ ଷ୍ଟେଟ୍‌ମେସିନ୍ ସଂରକ୍ଷଣ କରେ; ପଠନ ୱିଣ୍ଡୋ, ଟ୍ରାନ୍ସମିସନ୍ ଓ ଟାଇମ୍‌ଆଉଟ୍ କନେକ୍ସନ୍ ଦ୍ୱାରା ଯୋଗାଯାଏ।
- ଏକକ ତ୍ରୁଟି ପ୍ରକାର ଦ୍ୱାରା ସ୍ମଗଲିଂ, ପ୍ରୋଟୋକଲ୍, ଫିଲ୍ଡ, ସୀମା-ଅତିକ୍ରମଣ, EOF, ଟାଇମ୍‌ଆଉଟ୍ ଓ ଟ୍ରାନ୍ସମିସନ୍ ବିଫଳତାକୁ ପୃଥକ କରାଯାଏ; ଉଭୟ ପକ୍ଷ ନିଜ ନିଜ ତ୍ରୁଟିରେ ଏଗୁଡ଼ିକୁ ମ୍ୟାପ୍ କରନ୍ତି।
- କେବଳ `hio_buf`, `hio_exec` ଓ `hio_trait` ଉପରେ ନିର୍ଭର କରେ; କୌଣସି ନିର୍ଦ୍ଦିଷ୍ଟ ଟ୍ରାନ୍ସମିସନ୍ କିମ୍ବା ଇଭେଣ୍ଟ ଲୁପ୍‌ ସହ ବାଇଣ୍ଡ ହୁଏ ନାହିଁ।

## ବ୍ୟବହାର

ଗୋଟିଏ ଲାଇନ୍‌ର ଫିଲ୍ଡଗୁଡ଼ିକୁ ଖଣ୍ଡବିଭାଜନ କରନ୍ତୁ:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name ଓ field.val ଇନ୍‌ପୁଟ୍ ବାଇଟ୍‌କୁ ବୋରୋ କରନ୍ତି।
```

କୌଣସି `AsyncReadRent` ଟ୍ରାନ୍ସମିସନ୍‌ରେ ହେଡର୍ ପଢ଼ନ୍ତୁ, ତା'ପରେ chunked ବଡି ପଢ଼ନ୍ତୁ:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// ସମ୍ପୂର୍ଣ୍ଣ ହେଡର୍ ରହିବା ପର୍ଯ୍ୟନ୍ତ ପଠନ ୱିଣ୍ଡୋକୁ ନିରନ୍ତର ଭରନ୍ତୁ, ତା'ପରେ ହେଡର୍‌କୁ ଖଣ୍ଡବିଭାଜନ କରନ୍ତୁ।
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // ବାଇଟ୍‌ଗୁଡ଼ିକୁ କଲର୍‌କୁ ହସ୍ତାନ୍ତର କରନ୍ତୁ, ତା'ପରେ ଉପଭୋଗ କରନ୍ତୁ।
  body.consume(cnt);
}
```

## ଇଣ୍ଟରଫେସ୍

- ଗ୍ରାମାର୍: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`।
- ଅନ୍ତରାଳ: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`।
- ଫ୍ରେମିଂ ଫୋଲ୍ଡିଂ: `Framing`, `FramingErr`, `ContentLenPolicy`।
- ପଠନ ୱିଣ୍ଡୋ: `Recv`।
- ହେଡର୍ ସ୍କାନିଂ: `HeadScan`, `HeadLine`।
- ବଡି: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`।
- ତ୍ରୁଟି: `FrameErr`, `TXT_BARE_LF`, ଏବଂ କ୍ଲାଏଣ୍ଟ ଓ ସର୍ଭର ପାଇଁ ସାଧାରଣ `text` ଟେକ୍ସଟ୍।
