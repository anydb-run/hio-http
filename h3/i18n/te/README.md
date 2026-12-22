# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) ట్రాన్స్‌పోర్ట్ పొర ఆధారంగా అమలు చేసిన HTTP/3 మరియు QPACK.

ఈ crate, RFC 9114లోని ఫ్రేమ్‌లు, నియంత్రణ ప్రవాహాలు మరియు ద్విదిశాత్మక అభ్యర్థన ప్రవాహాలతోపాటు, RFC 9204 QPACKలోని స్థిర పట్టిక మరియు ఒకే కనెక్షన్‌లోని అన్ని అభ్యర్థనలు పంచుకునే పరిమిత గతిశీల పట్టికను అమలు చేస్తుంది. ప్రతి కనెక్షన్ కేవలం ఒక QUIC కనెక్షన్‌ను మాత్రమే ఉపయోగిస్తుంది; అన్ని ప్రవాహాలు వాటికి చెందిన కోర్‌పైనే ఉంటాయి. అభ్యర్థన మార్గంలో `Arc`, లాక్‌లు, `dyn` ఆబ్జెక్ట్‌లు లేదా బాక్స్ చేసిన futureలు ఉండవు.

## పనితీరు మూల్యాంకనం

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) డ్యుయల్-స్టాక్ సర్వర్ ద్వారా ఎండ్-టు-ఎండ్ పోలిక చేయబడింది. స్థానిక యంత్రంపై నడుస్తుంది; టెర్మినల్‌లోని అన్ని విలువలు వాస్తవ పరీక్షల నుంచి పొందినవే:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## ప్రధాన లక్షణాలు

- RFC 9114లోని `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` మరియు `MAX_PUSH_ID` ఫ్రేమ్‌లను అమలు చేస్తుంది.
- నియంత్రణ ప్రవాహంలోని మొదటి ఫ్రేమ్ తప్పనిసరిగా `SETTINGS` అయి ఉండాలి; పునరావృతమయ్యే కీలక ఏకదిశాత్మక ప్రవాహాలను తిరస్కరిస్తుంది, అలాగే `GOAWAY`లోని ప్రవాహ సంఖ్య ఆధారంగా కొత్త అభ్యర్థనలను తిరస్కరిస్తుంది.
- క్లయింట్ ఎప్పుడూ `MAX_PUSH_ID`ను ప్రకటించదు; `PUSH_PROMISE` లేదా పుష్ ప్రవాహం అందినప్పుడు `H3_ID_ERROR`తో కనెక్షన్‌ను మూసివేస్తుంది. సర్వర్ `PUSH_PROMISE` అందినప్పుడు `H3_FRAME_UNEXPECTED`తో తిరస్కరిస్తుంది.
- తెలియని ఫ్రేమ్ రకాలు, GREASE ఫ్రేమ్ రకాలు మరియు తెలియని సెట్టింగ్‌లను సురక్షితంగా విస్మరిస్తుంది; HTTP/2 కోసం కేటాయించిన ఫ్రేమ్ సంఖ్యలను `H3_FRAME_UNEXPECTED`తో తిరస్కరిస్తుంది.
- QPACK స్థిర పట్టిక, ప్రీఫిక్స్ పూర్ణాంకాలు, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) ద్వారా పంచుకునే Huffman స్ట్రింగ్‌లు, ఎన్‌కోడర్ మరియు డీకోడర్‌ల ఏకదిశాత్మక ప్రవాహాలు, గతిశీల పట్టికలో ఇన్‌సర్షన్, కాపీ, రింగ్ తిరోగమనం, సెగ్మెంట్ ధృవీకరణ, ప్రవాహ రద్దు మరియు ఇన్‌సర్షన్ లెక్క పెంపు. Huffman కాని పొడవైన ఫీల్డ్ పేర్లు మరియు ఫీల్డ్ విలువలు HEADERS ఫ్రేమ్ బఫర్‌ను నేరుగా సూచిస్తాయి; ఇక ఫీల్డ్‌వారీగా కాపీ చేయవు.
- ఫీల్డ్ సెగ్మెంట్‌కు అవసరమైన ఇన్‌సర్షన్ లెక్క ఇంకా చేరుకోనప్పుడు, ఎదుటి ఎన్‌కోడర్ ప్రవాహాన్ని ఎదురుచూస్తుంది; ఎంట్రీ అందిన వెంటనే డీకోడ్ చేస్తుంది, అలాగే ఇప్పటికే ప్రకటించిన బ్లాక్‌డ్ ప్రవాహాల గరిష్ఠ పరిమితికి లోబడుతుంది.
- ఎన్‌కోడర్ సెగ్మెంట్ ధృవీకరణతో పాటు స్వీకరించిన ఇన్‌సర్ట్ కౌంట్‌ను ముందుకు తీసుకెళ్లి, ఆ కౌంట్‌కు డైనమిక్ టేబుల్ ఎంట్రీ విండో పూర్తయిన తర్వాత డైనమిక్ టేబుల్‌లో ఇన్‌సర్ట్ చేయడం ఆపివేస్తుంది; Required Insert Count‌ను ఎదుటివైపు రౌండ్-అవుట్ విలువగా చదవదు.
- సర్వర్ మరియు క్లయింట్ కనెక్షన్ రకాలు అభ్యర్థన హెడర్‌లు, స్ట్రీమ్ చేసిన అభ్యర్థన బాడీ, ట్రైలర్‌లు, స్ట్రీమ్ చేసిన ప్రతిస్పందన మరియు `GOAWAY`లను అందిస్తాయి.
- సర్వర్ ప్రతి అభ్యర్థన ప్రవాహానికి హెడర్‌లను విడివిడిగా పార్స్ చేస్తుంది; నెమ్మదిగా వచ్చే హెడర్‌లు తరువాత స్వీకరించే ప్రవాహాలను అడ్డుకోవు.
- చదివని అభ్యర్థన బాడీ లేదా ప్రతిస్పందన బాడీని త్యాగం చేసినప్పుడు, ఎదుటివైపుకు `STOP_SENDING` పంపి, ప్రవాహం మరియు కనెక్షన్ ప్రవాహ-నియంత్రణ కోటాను విడుదల చేస్తుంది.
- `read_timeout` ఏకదిశాత్మక ప్రవాహ హ్యాండ్‌షేక్‌కు మరియు అభ్యర్థన లేదా ప్రతిస్పందన ప్రవాహంలోని ఒక్కొక్క చదివికి మాత్రమే పరిమితి విధిస్తుంది; ఏర్పడిన నియంత్రణ ప్రవాహాలు మరియు QPACK ప్రవాహాలు దీర్ఘకాలం నిశ్శబ్దంగా ఉండవచ్చు. కాబట్టి ఇది కనెక్షన్ నిష్క్రియత టైమ్‌అవుట్ కాదు.
- `head_timeout` ఒక పూర్తి హెడర్‌ను చదవడం ప్రారంభించినప్పటి నుంచి (మొదటి బైట్ కోసం ఎదురుచూడటం చేరువగా) ఫీల్డ్ డీకోడింగ్ పూర్తయ్యే వరకు గడిచే మొత్తం సమయానికి పరిమితి విధిస్తుంది. ఇందులో QPACK బ్లాకింగ్ ఎదురుచూపు కూడా ఉంటుంది. నెమ్మదిగా వచ్చే లేదా బ్లాక్ అయిన హెడర్‌లు హెడర్ టాస్క్‌ను దీర్ఘకాలం ఆక్రమించవు; బాడీ చదివింది ఇంకా `read_timeout`కు మాత్రమే లోబడుతుంది.
- ప్రతిస్పందనను రాసేటప్పుడు, తదుపరి బ్లాక్ కోసం ఎదురుచూస్తూనే ఎదుటివైపు `STOP_SENDING`ను కూడా పర్యవేక్షిస్తుంది; ప్రవాహం రద్దయిన వెంటనే ప్రొడ్యూసర్‌ను మేల్కొలిపి బయటకు వెళ్లేలా చేస్తుంది.
- అభ్యర్థన హెడర్‌లను RFC 9114 ప్రకారం ధృవీకరిస్తుంది: హెడర్ పేర్లు తప్పనిసరిగా చిన్న అక్షరాల్లో ఉండాలి, ఫీల్డ్ విలువలు SP లేదా HTABతో ప్రారంభమై లేదా ముగియకూడదు, ప్స్యూడో-హెడర్‌లు సాధారణ ఫీల్డ్‌లకు ముందు ఉండాలి, ప్స్యూడో-హెడర్‌లు పునరావృతమై ఉండకూడదు, హాప్-బై-హాప్ ఫీల్డ్‌లు నిషేధించబడతాయి, అలాగే `content-length`ను తనిఖీ చేస్తుంది.

## ఉపయోగం

పూర్తిగా నడిచగల ఉదాహరణ కోసం `examples/echo.rs` చూడండి: ఇది స్వయం-సంతకీకృత QUIC ఎండ్‌పాయింట్‌ను ప్రారంభించి, ఒక అభ్యర్థనను నిర్వహించి, ప్రతిస్పందనను ముద్రిస్తుంది.

QUIC హ్యాండ్‌షేక్ పూర్తయిన తరువాత సర్వర్:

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

క్లయింట్:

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

QUIC యొక్క TLS కాన్ఫిగరేషన్‌లో `alpn_protocols`లో `hio_h3::ALPN_H3` తప్పనిసరిగా ఉండాలి.

## ఇంటర్‌ఫేస్‌లు

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: ఎదుటివైపు `SETTINGS` ఫ్రేమ్‌లోని సెట్టింగ్‌లు.
- `QpackEncoder` మరియు `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` మరియు `static_entry`: గతిశీల పట్టిక మరియు RFC స్థిర ఎంట్రీలు.
- `HeaderField`、`RequestHead`、`ResponseHead` మరియు `validate_field`: డీకోడ్ చేసిన హెడర్ రకాలు మరియు ఫీల్డ్ సింటాక్స్ ధృవీకరణ.
- `response_from_field` మరియు `trailer_from_field`: ప్రతిస్పందన హెడర్ సెగ్మెంట్‌ను, ట్రైలర్ సెగ్మెంట్‌ను పార్స్ చేస్తాయి; ప్రతి ఫీల్డ్‌పై ఒక్కసారి మాత్రమే వ్యాకరణ స్కాన్ జరుగుతుంది, `content-length` కూడా అదే స్కాన్‌లో పార్స్ చేయబడుతుంది.
- `Error`、`Result`、`code` మరియు `ALPN_H3`: తప్పు రకాలు మరియు ప్రోటోకాల్ స్థిరాంకాలు.
