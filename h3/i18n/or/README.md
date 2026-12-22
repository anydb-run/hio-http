# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) ଟ୍ରାନ୍ସପର୍ଟ ଲେୟାର ଆଧାରରେ ଅଭିଯୋଗିତ HTTP/3 ଓ QPACK।

crate RFC 9114 ର ଫ୍ରେମ୍, ନିୟନ୍ତ୍ରଣ ଷ୍ଟ୍ରିମ୍ ଓ ଦ୍ୱିଦିଗୀୟ ଅନୁରୋଧ ଷ୍ଟ୍ରିମ୍, ଏବଂ RFC 9204 QPACK ର ସ୍ଥିର ଟେବଲ୍ ଓ ଏକେ ସଂଯୋଗ ମଧ୍ୟରେ ସମସ୍ତ ଅନୁରୋଧ ଦ୍ୱାରା ସେୟାର ହେଉଥିବା ସୀମିତ ଡାଇନାମିକ୍ ଟେବଲ୍ ଅଭିଯୋଗନ କରେ। ପ୍ରତ୍ୟେକ ସଂଯୋଗ କେବଳ ଗୋଟେ QUIC ସଂଯୋଗ ଦଖଲ କରେ, ସମସ୍ତ ଷ୍ଟ୍ରିମ୍ ସେହି ନ୍ୟୁକ୍ଲିୟସରେ ରହେ ଯେଉଁ ନ୍ୟୁକ୍ଲିୟସରେ ସେହି ସଂଯୋଗ ସ୍ଥିତ, ଅନୁରୋଧ ପଥରେ `Arc`, ଲକ୍, `dyn` ଅବଜେକ୍ଟ କିମ୍ବା ବକ୍ସଡ୍ future ନାହିଁ।

## ପ୍ରଦର୍ଶନ ମୂଲ୍ୟାଙ୍କନ

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) ର ଦ୍ୱି-ଷ୍ଟାକ୍ ସର୍ଭର ଦ୍ୱାରା ଏଣ୍ଡ-ଟୁ-ଏଣ୍ଡ ତୁଳନା କରାଯାଇଛି। ଏହି ଯନ୍ତ୍ରରେ ଚାଳିତ, ଟର୍ମିନାଲରେ ଦେଖାଯାଉଥିବା ସମସ୍ତ ମୂଲ୍ୟ ପ୍ରକୃତ ମାପଫଳ:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## ମୌଳିକ ଗୁଣ

- RFC 9114 ର `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` ଓ `MAX_PUSH_ID` ଫ୍ରେମ୍ ଅଭିଯୋଗନ କରାଯାଇଛି।
- ନିୟନ୍ତ୍ରଣ ଷ୍ଟ୍ରିମ୍ ପ୍ରଥମ ଫ୍ରେମ୍ ଯଥାବହିଷ୍ଟ `SETTINGS`, ପୁନରାବୃତ୍ତ ପ୍ରମୁଖ ଏକ-ଦିଗୀୟ ଷ୍ଟ୍ରିମ୍ ପ୍ରତ୍ୟାଖ୍ୟାନ କରାଯାଏ, ଏବଂ `GOAWAY` ର ଷ୍ଟ୍ରିମ୍ ନମ୍ବର ଅନୁସାରେ ନୂତନ ଅନୁରୋଧ ପ୍ରତ୍ୟାଖ୍ୟାନ କରାଯାଏ।
- କ୍ଲାଏଣ୍ଟ କେବେ ମଧ୍ୟ `MAX_PUSH_ID` ଘୋଷଣା କରେ ନାହିଁ, `PUSH_PROMISE` କିମ୍ବା ପୁଶ ଷ୍ଟ୍ରିମ୍ ପାଇଲେ `H3_ID_ERROR` ଦ୍ୱାରା ସଂଯୋଗ ବନ୍ଦ କରେ; ସର୍ଭର `PUSH_PROMISE` ପାଇଲେ ମଧ୍ୟ `H3_FRAME_UNEXPECTED` ଦ୍ୱାରା ପ୍ରତ୍ୟାଖ୍ୟାନ କରେ।
- ଅଜ୍ଞାତ ଫ୍ରେମ୍ ପ୍ରକାର, GREASE ଫ୍ରେମ୍ ପ୍ରକାର ଓ ଅଜ୍ଞାତ ସେଟିଂ ଇଟେମ୍ ସୁରକ୍ଷିତ ଭାବେ ଅବହେଳିତ ହୁଏ; HTTP/2 ର ସଂରକ୍ଷିତ ଫ୍ରେମ୍ ନମ୍ବର `H3_FRAME_UNEXPECTED` ଦ୍ୱାରା ପ୍ରତ୍ୟାଖ୍ୟାନ ହୁଏ।
- QPACK ସ୍ଥିର ଟେବଲ୍, ପ୍ରିଫିକ୍ସ ଇଣ୍ଟିଜର, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) ମାଧ୍ୟମରେ ସେୟାର ହେଉଥିବା Huffman ଡାବିୟା, ଏନକୋଡର ଓ ଡିକୋଡର ଏକ-ଦିଗୀୟ ଷ୍ଟ୍ରିମ୍, ଡାଇନାମିକ୍ ଟେବଲ୍ ଇନସର୍ସନ୍, ନକଲ, ରିଙ୍ଗ ଏଲିମିନେସନ୍, ସେଗ୍ମେଣ୍ଟ ଆକ୍ନୋଲେଜ୍ମେଣ୍ଟ, ଷ୍ଟ୍ରିମ୍ କ୍ୟାନସେଲେସନ୍ ଓ ଇନସର୍ସନ୍ କାଉଣ୍ଟ ବୃଦ୍ଧି। ଅନୁରୋଧ Huffman ନଥିବା ଦୀର୍ଘ ଫିଲ୍ଡ ନାମ ଓ ଫିଲ୍ଡ ମୂଲ୍ୟ HEADERS ଫ୍ରେମ୍ ବାଫର୍କୁ ସିଧାସଳଳ ପ୍ରତିନିଧି କରେ, ଆଉ ପ୍ରତ୍ୟେକ ଫିଲ୍ଡକୁ ପୃଥକ ନକଲ ନହୁଏ।
- ଫିଲ୍ଡ ସେଗ୍ମେଣ୍ଟ ପାଇଁ ଆବଶ୍ୟକ ଇନସର୍ସନ୍ କାଉଣ୍ଟ ପହଞ୍ଚିନାହିଁ ବେଳେ, ଅନ୍ୟ ପାର୍ଟିର ଏନକୋଡର ଷ୍ଟ୍ରିମ୍ ଉପରେ ଅପେକ୍ଷା କରେ, ଇଟେମ୍ ପହଞ୍ଚିବା ପରେ ତୁରନ୍ତ ଡିକୋଡ୍ କରେ, ଏବଂ ଘୋଷିତ ବ୍ଲକ୍ଡ ଷ୍ଟ୍ରିମ୍ ସୀମା ଦ୍ୱାରା ନିୟନ୍ତ୍ରିତ ହୁଏ।
- ଏନ୍‌କୋଡର୍ ସେଗମେଣ୍ଟ ସ୍ୱୀକୃତି ସହିତ ଗ୍ରହଣ କରାଯାଇଥିବା ଇନ୍‌ସର୍ଟ କାଉଣ୍ଟକୁ ଆଗକୁ ବଢ଼ାଏ, ଏବଂ ସେହି କାଉଣ୍ଟ ଡାଇନାମିକ୍ ଟେବୁଲ୍ ଏଣ୍ଟ୍ରି ୱିଣ୍ଡୋକୁ ସମ୍ପୂର୍ଣ୍ଣ କରିଦେବା ପରେ ଆଉ ଡାଇନାମିକ୍ ଟେବୁଲ୍‌ରେ ଇନ୍‌ସର୍ଟ କରେ ନାହିଁ, Required Insert Countକୁ ବିପକ୍ଷ ପକ୍ଷ ରାପ୍-ଆରାଉଣ୍ଡ ମୂଲ୍ୟ ଭାବେ ପଢ଼ିବ ନାହିଁ।
- ସର୍ଭର ଓ କ୍ଲାଏଣ୍ଟ ସଂଯୋଗ ପ୍ରକାର ଅନୁରୋଧ ହେଡ୍, ସ୍ଟ୍ରିମିଂ ଅନୁରୋଧ ବଡ଼, trailer, ସ୍ଟ୍ରିମିଂ ରେସପନ୍ସ ଓ `GOAWAY` ପ୍ରଦାନ କରେ।
- ସର୍ଭର ପ୍ରତ୍ୟେକ ଅନୁରୋଧ ଷ୍ଟ୍ରିମ୍ ପାଇଁ ପୃଥକ ଭାବେ ଅନୁରୋଧ ହେଡ୍ ପାର୍ସ କରେ, ଧୀର ଅନୁରୋଧ ହେଡ୍ ପରେ ଗ୍ରହଣ କରାଯାଇଥିବା ଷ୍ଟ୍ରିମ୍ ବ୍ଲକ୍ କରେ ନାହିଁ।
- ପୂର୍ଣ୍ଣ ପଢ଼ା ନଯାଇଥିବା ଅନୁରୋଧ ବଡ଼ କିମ୍ବା ରେସପନ୍ସ ବଡ଼ ଛାଡ଼ିଦିଆଯିବାବେଳେ, ଅନ୍ୟ ପାର୍ଟିକୁ `STOP_SENDING` ପଠାଯାଏ, ଷ୍ଟ୍ରିମ୍ ଓ ସଂଯୋଗ ଫ୍ଲୋ କଣ୍ଟ୍ରୋଲ୍ କ୍ୱୋଟା ମୁକ୍ତ ହୁଏ।
- `read_timeout` କେବଳ ଏକ-ଦିଗୀୟ ଷ୍ଟ୍ରିମ୍ ହ୍ୟାଣ୍ଡସହେକିଂ ଓ ଅନୁରୋଧ କିମ୍ବା ରେସପନ୍ସ ଷ୍ଟ୍ରିମର ଏକକ ରିଡ୍ କୁ ନିୟନ୍ତ୍ରଣ କରେ; ପ୍ରତିଷ୍ଠିତ ନିୟନ୍ତ୍ରଣ ଷ୍ଟ୍ରିମ୍ ଓ QPACK ଷ୍ଟ୍ରିମ୍ ଦୀର୍ଘ ସମୟ ନିଷ୍କ୍ରିୟ ରହିପାରେ, ତେଣୁ ଏହା ସଂଯୋଗ ଆଇଡଲ୍ ଟାଇମାଉଟ୍ ନୁହେଁ।
- `head_timeout` ଏକ ପୂର୍ଣ୍ଣ ହେଡର ପାଇଁ ପଢ଼ିବା ଆରମ୍ଭ (ପ୍ରଥମ ବାଇଟ୍ ପାଇଁ ଅପେକ୍ଷା ସହିତ) ରୁ ଫିଲ୍ଡ ଡିକୋଡିଂ ସମ୍ପୂର୍ଣ୍ଣ ହେବା ପର୍ଯ୍ୟନ୍ତର ମୋଟ ସମୟ ନିୟନ୍ତ୍ରଣ କରେ, QPACK ବ୍ଲକିଂ ଅପେକ୍ଷା ସହିତ; ଧୀର କିମ୍ବା ବ୍ଲକ୍ ହୋଇଥିବା ହେଡର ହେଡର ଟାସ୍କକୁ ଦୀର୍ଘ ସମୟ ଦଖଲ କରେ ନାହିଁ; body ରିଡ଼ କେବଳ `read_timeout` ଦ୍ୱାରା ନିୟନ୍ତ୍ରିତ ହୁଏ।
- ରେସପନ୍ସ ଲେଖିବା ପରବର୍ତ୍ତୀ ଚାମ୍ପ ପାଇଁ ଅପେକ୍ଷା କରିବା ସମୟରେ ଅନ୍ୟ ପାର୍ଟିର `STOP_SENDING` ମଧ୍ୟ ନଜରରେ ରଖାଯାଏ, ଷ୍ଟ୍ରିମ୍ କ୍ୟାନସେଲ୍ ହେଲେ ତୁରନ୍ତ ପ୍ରୋଡ୍ୟୁସର ବୋହାଇ ଦିଆଯାଏ।
- ଅନୁରୋଧ ହେଡ୍ RFC 9114 ଅନୁସାରେ ଯାଞ୍ଚ କରାଯାଏ: ହେଡ ନାମ କମେଜ୍ କେସ୍ ହେବା ଯଥାବହିଷ୍ଟ, ଫିଲ୍ଡ ମୂଲ୍ୟ SP କିମ୍ବା HTAB ଦ୍ୱାରା ଆରମ୍ଭ କିମ୍ବା ଶେଷ ହେବା ନୁହେଁ, ପିସିଉଡୋ ହେଡ ସାଧାରଣ ଫିଲ୍ଡ ପୂର୍ବେ ରହିବା ଯଥାବହିଷ୍ଟ, ପିସିଉଡୋ ହେଡ ପୁନରାବୃତ୍ତ ନହେବା, ହୋପ-ବାଇ-ହୋପ ଫିଲ୍ଡ ନିଷିଦ୍ଧ, ଏବଂ `content-length` ଯାଞ୍ଚ କରାଯାଏ।

## ବ୍ୟବହାର

ସମ୍ପୂର୍ଣ୍ଣ ଚାଳନୀୟ ଉଦାହରଣ `examples/echo.rs` ଦେଖନ୍ତୁ: ଏହା ସ୍ୱ-ସାକ୍ସନ୍ QUIC ଏଣ୍ଡପଏଣ୍ଟ ଆରମ୍ଭ କରେ, ଏକ ଅନୁରୋଧ ପ୍ରକ୍ରିୟା କରେ ଏବଂ ରେସପନ୍ସ ଚାପ କରେ।

ସର୍ଭର QUIC ହ୍ୟାଣ୍ଡସହେକିଂ ସମ୍ପୂର୍ଣ୍ଣ ହେବା ପରେ:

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

କ୍ଲାଏଣ୍ଟ:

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

QUIC ର TLS କଣ୍ଫିଗରେସନ୍ ର `alpn_protocols` ରେ `hio_h3::ALPN_H3` ଚିହ୍ନିତ ହେବା ଯଥାବହିଷ୍ଟ।

## ଇଣ୍ଟରଫେସ୍

- `H3ServerConn`：`accept`、`accept_request`、`take_request`、`goaway`、`goaway_with`、`accepted_max`、`stop`、`finish`、`close`、`peer_setting`、`peer_addr`、`fail`।
- `H3ClientConn`：`connect`、`request`、`open_request`、`goaway_id`、`peer_setting`、`conn`।
- `H3Request`：`peer`、`head`、`body`、`send`、`into_part`।
- `RequestBody`：`next_chunk`、`read_all`、`trailer_li`、`content_length`।
- `ResponseWriter`：`write_head`、`write_data`、`write_chunk`、`finish`、`reset`、`stopped`、`fail`।
- `H3ResponseReader`：`recv_head`、`next_chunk`、`read_all`、`cancel`、`trailer_li`।
- `H3Response`：`status`、`header_li`、`body`、`trailer_li`।
- `H3ConnCfg`：`max_head_len`、`max_header_cnt`、`max_body_len`、`read_timeout`、`head_timeout`、`qpack_max_table_capacity`、`qpack_blocked_stream`।
- `H3Setting`：ପ୍ରତିପକ୍ଷ `SETTINGS` ଫ୍ରେମ୍ ରେ ଥିବା ସେଟିଂ।
- `QpackEncoder` ଓ `QpackDecoder`：`new`、`encode`、`decode`、`feed_encoder`、`feed_decoder`、`take_pending`।
- `DynTable`、`STATIC_TABLE` ଓ `static_entry`：ଡାଇନାମିକ୍ ଟେବଲ୍ ଓ RFC ସ୍ଥିର ଇଟେମ୍।
- `HeaderField`、`RequestHead`、`ResponseHead` ଓ `validate_field`：ଡିକୋଡ୍ କରାଯାଇଥିବା ହେଡର୍ ପ୍ରକାର ଓ ଫିଲ୍ଡ ସିଣ୍ଟାକ୍ସ ପ୍ରମାଣିକରଣ।
- `response_from_field` ଏବଂ `trailer_from_field`: ରେସ୍ପନ୍ସ ହେଡର୍ ସେଗମେଣ୍ଟ ଓ ଟ୍ରେଲର୍ ସେଗମେଣ୍ଟକୁ ପାର୍ସ କରେ, ପ୍ରତ୍ୟେକ ଫିଲ୍ଡକୁ କେବଳ ଥରେ ବ୍ୟାକରଣିକ ସ୍କାନ୍ କରାଯାଏ, `content-length`କୁ ସେହି ଥରେ ସ୍କାନ୍‌ରେ ହିଁ ପାର୍ସ କରାଯାଏ।
- `Error`、`Result`、`code` ଓ `ALPN_H3`：ତ୍ରୁଟି ପ୍ରକାର ଓ ପ୍ରୋଟୋକଲ୍ ସ୍ଥିରାଙ୍କ।
