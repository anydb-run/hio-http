# hio_h3

በ [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) ፎጣጠራ መሠረት የተገነቡ HTTP/3 እና QPACK።

ትክክለኛው crate የ RFC 9114 ፎጣጠራ፣ መቆጣጠሪያ ፍሰት እና ሁለት-አቅጣጫ ክፈተኛ ፍሰቶች፣ እንዲሁም የ RFC 9204 QPACK ጠቅላላ ሰንዳት እና በአንድ አገናኝ ውስጥ ሁሉም ክፈተኛዎች የሚያጋቡ ገደብ ያለው ዶናማዊ ሰንዳት ያቀርባል። ሁሉም አገናኞች አንድ QUIC አገናኝ ብቻ ይይዛሉ፣ ሁሉም ፍሰቶች በሚገባቸው ኒውክለስ ላይ ይቆያሉ፣ በክፈተኛ መንገድ ላይ `Arc`፣ ዕጣጣ፣ `dyn` ክፈተኛዎች ወይም በቦክስ የተጫነ future አይኖርም።

## ፍጥነት ግምታዊ ፈተና

በ [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) ሁለት-ክፍል አገናኝ በኩል ሙሉ-መጠን ምጥጥ ውይግ። በዚህ መሳሪ ላይ ሲሰራ፣ በተግባር ያሳዩት ቁጥሮች ሁሉ ታይተው ናቸው፦

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## ዋና ድንግዷት

- የ RFC 9114 `DATA`፣ `HEADERS`፣ `CANCEL_PUSH`፣ `SETTINGS`፣ `PUSH_PROMISE`፣ `GOAWAY` እና `MAX_PUSH_ID` ፎጣጠራዎች ይቀረባሉ።
- መቆጣጠሪያ ፍሰት መጀመሪያ ፎጣጠራ `SETTINGS` ሊሆን አለበት፣ ዳግም የሚቆጠቁ ወሳኝ ነጠላ-አቅጣጫ ፍሰቶችን ይቅርናል፣ እና በ `GOAWAY` ውስጥ ያለ ፍሰት ቁጥር መሰረት አዳዲስ ክፈተኛዎችን ይቅርናል።
- ክፈተኛው `MAX_PUSH_ID` በፍንጭ ሳይገልጽ፣ `PUSH_PROMISE` ወይም የተላኩ ፍሰቶች ሲተላቀቁ በ `H3_ID_ERROR` አገናኙን ይዝጋል፤ አገልቲኩ `PUSH_PROMISE` ሲወስድ ግን በ `H3_FRAME_UNEXPECTED` ይቅርናል።
- አልተረገገጡ ፎጣጠራ አይነቶች፣ GREASE ፎጣጠራ አይነቶች እና አልተረገገጡ ሥርዓቶች በአስፈላጊነት ይተዋሉ፤ HTTP/2 ለተያዙ ፎጣጠራ ቁጥሮች በ `H3_FRAME_UNEXPECTED` ይቀረባሉ።
- QPACK ጠቅላላ ሰንዳት፣ ቅድመ-ሙሉ ቁጥሮች፣ በ [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) የሚጋሩ Huffman ጥገኛዎች፣ መጻጫ እና አሳልፊ ነጠላ-አቅጣጫ ፍሰቶች፣ ዶናማዊ ሰንዳት ግባብ፣ ቅጂ፣ ዙርያ-ምክልኻ ጥገና፣ ክፍል አረጋግጥ፣ ፍሰት ማግወዝ እና ግባብ ቁጥር ማሳደግ። ነጠላ Huffman አይደለም የረጅም ርገጽ ስም እና ርገጽ ዋጋ በቀጥታ ወደ HEADERS ፎጣጠራ መግቢያ ይመልከታሉ፣ ወደ ርገጽ-በ-ምደባ ቅጂ አይደለም።
- ርገጽ ክፍል የሚያስፈልገው ግባብ ቁጥር ገና ሳይደርስ፣ ለግለጋይ መጻጫ ፍሰት እስኪደርስ ድረስ ይጠብቃል፣ አውድ ሲደርስ ወዲያውኑ ይታቸዋል፣ እና በተገለጸው ግድባለ-ፍሰት ገደብ ይገደበዋል።
- ኢንኮደሩ በክፍል ማረጋገጫ ሂደት ውስጥ የተቀበለውን የእቅጠጥ ቆጣሪ ይገፋል፣ ይህ ቆጣሪ ከዳይናሚክ ሰንጠረዥ የግቤት መስኮት ሲጠናቀቅ ደግሞ ዳይናሚክ ሰንጠረዥ ውስጥ ማስገባት ይቆማል፣ Required Insert Count በተቃራኒው ወገን እንደ ዞሮ-መለስ እሴት አይነበብም።
- አገልቲክና ክፈተኛ አገናኝ አይነቶች ክፈተኛ ራስ፣ ፍሰታዊ ክፈተኛ ራስ፣ trailer፣ ፍሰታዊ መልስ እና `GOAWAY` ያቀርባሉ።
- አገልቲኩ ለእያንዳንዱ ክፈተኛ ፍሰት በግራ ራስን ይታቸዋል፣ ቀስተኛ ክፈተኛ ራስ በኋላ የተቀበሉትን ፍሰቶች አይገደብም።
- ሙሉ በሌቀነው ክፈተኛ ራስ ወይም መልስ ራስ ሲጠፋ፣ ወደ ግለጋይ `STOP_SENDING` ይላካል፣ ፍሰት እና አገናኝ ማቆያ ክፍያ ነፃ ይላል።
- `read_timeout` ነጠላ-አቅጣጫ ፍሰት ግጭት እና ክፈተኛ ወይም መልስ ፍሰት አንድ-ጊዜ ምረኛን ብቻ ይገድበዋል፤ የተገነቡ መቆጣጠሪያ እና QPACK ፍሰቶች ለረጅም ጊዜ ርቀት ሊያደርጉ ይችላሉ፣ ስለዚህ አገናኝ ጥብቀት ጊዜ አይደለም።
- `head_timeout` ሙሉ ራስ አንድ ሙሉ ክፈተኛ ራስ ከመጀመሪያ ምረኛ (በጀመሪያ ባዮት መጠባበቅ ሳይቀር) እስከ ርገጽ ፍረቃ ድረት ሙሉ ጊዜን ይገድበዋል፣ QPACK ግድባለ መጠባበቅ ጨምሮ፤ ትንሽ ወይም ተግድቦ ራስ ራሱን ለረጅም ጊዜ አይይዝም፤ body ምረኛ ግን `read_timeout` ብቻ ይገድባል።
- መልስ መጻጫ በሚቀጥለው ቁጥብ ሲጠብቅ ግለጋይ `STOP_SENDING`ን በተጣራ መጠን ይከታተላል፣ ፍሰት ሲጠፋ ማጣጥሪው ወዲያውኑ ይተነተናል።
- ክፈተኛ ራስ በ RFC 9114 ይተከላል፦ ራስ ስም ትንሽ ፊደል ሊሆን አለበት፣ ርገጽ ዋጋ በ SP ወይም HTAB መጀመር ወይም መጨረስ አይችልም፣ መሳጪ ራሶች ከመደበኛ ርገጾች በፊት ሊሆኑ አለባቸው፣ መሳጪ ራሶች ዳግም አይችሉም፣ ለእያንዳንዱ ትንሽ ያልሆነ ርገጽ ገደብ አለ፣ እና `content-length` ይመረምራል።

## ጥቅም

ሙሉ የሚሰራ ምሳሌ በ `examples/echo.rs` ውስጥ ይገኛል፦ የራስ-ግፊት QUIC ጫማ ይጀምራል፣ አንድ ክፈተኛን ይሥራል እና መልሱን ያሳይዋል።

አገልቲኩ QUIC ግጭት ከተጠናቀቀ በኋላ፦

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

ክፈተኛ፦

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

QUIC TLS አደረዮ ባህሪያት በ `alpn_protocols` ውስጥ `hio_h3::ALPN_H3` ማዝጋት አለባቸው።

## መገኛ

- `H3ServerConn`፦ `accept`፣ `accept_request`፣ `take_request`፣ `goaway`፣ `goaway_with`፣ `accepted_max`፣ `stop`፣ `finish`፣ `close`፣ `peer_setting`፣ `peer_addr`፣ `fail`።
- `H3ClientConn`፦ `connect`፣ `request`፣ `open_request`፣ `goaway_id`፣ `peer_setting`፣ `conn`።
- `H3Request`፦ `peer`፣ `head`፣ `body`፣ `send`፣ `into_part`።
- `RequestBody`፦ `next_chunk`፣ `read_all`፣ `trailer_li`፣ `content_length`።
- `ResponseWriter`፦ `write_head`፣ `write_data`፣ `write_chunk`፣ `finish`፣ `reset`፣ `stopped`፣ `fail`።
- `H3ResponseReader`፦ `recv_head`፣ `next_chunk`፣ `read_all`፣ `cancel`፣ `trailer_li`።
- `H3Response`፦ `status`፣ `header_li`፣ `body`፣ `trailer_li`።
- `H3ConnCfg`፦ `max_head_len`፣ `max_header_cnt`፣ `max_body_len`፣ `read_timeout`፣ `head_timeout`፣ `qpack_max_table_capacity`፣ `qpack_blocked_stream`።
- `H3Setting`፦ ግለጋይ `SETTINGS` ፎጣጠራ ውስጥ ያሉ ሥርዓቶች።
- `QpackEncoder` እና `QpackDecoder`፦ `new`፣ `encode`፣ `decode`፣ `feed_encoder`፣ `feed_decoder`፣ `take_pending`።
- `DynTable`፣ `STATIC_TABLE` እና `static_entry`፦ ዶናማዊ ሰንዳት እና RFC ጠቅላላ አውዶች።
- `HeaderField`፣ `RequestHead`፣ `ResponseHead` እና `validate_field`፦ ከዲኮድ በኋላ ያሉ የሄደር ዓይነቶች እና የፊልድ ስንታክስ ማረጋገጫ።
- `response_from_field` እና `trailer_from_field`፦ የምላሽ ራስ ክፍሎችንና የትሬይለር ክፍሎችን ይተነትናሉ፤ እያንዳንዱ መስክ አንድ ጊዜ ብቻ የግራማ ስካን ይደረግበታል፣ `content-length` ደግሞ በዚያው ስካን ውስጥ ይተነትናል።
- `Error`፣ `Result`፣ `code` እና `ALPN_H3`፦ የስህተት ዓይነቶች እና የፕሮቶኮል ቋሚዎች።
