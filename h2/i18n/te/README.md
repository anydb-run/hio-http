[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ఆంగ్లం](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![సరళ చైనీస్](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio క్లయింట్ మరియు సర్వర్‌లకు సాధారణంగా ఉపయోగించే HTTP/2 లైన్-ఫార్మాట్ ప్రిమిటివ్‌లు.

ఇది రెండు వైపులా తప్పనిసరిగా సమానంగా ఉండాల్సిన భాగాలను ఒకచోట ఏకీకృతం చేస్తుంది: RFC 7541 HPACK, RFC 9113 ఫ్రేమ్ ఎన్‌కోడింగ్/డీకోడింగ్, అలాగే సింగిల్-కోర్‌పై జనరేషన్ బ్రాడ్‌కాస్ట్ గేట్. బఫర్‌ల కోసం ఏకీకృతంగా `hio_buf::LocalBuf`‌ను ఉపయోగిస్తారు; డీకోడ్ చేసిన ఫీల్డ్‌లు మరియు ఫ్రేమ్ పేలోడ్‌లు ట్రాన్స్‌మిషన్ రీడింగ్ విండోను సూచిస్తాయి, ఇక కాపీ చేయవు. మాడ్యూల్‌లు పరస్పరం స్వతంత్రంగా ఉంటాయి; కాల్ చేసేవారు తమకు అవసరమైన భాగాలను మాత్రమే ఇంపోర్ట్ చేస్తారు.

## ప్రధాన లక్షణాలు

- HPACK స్టాటిక్ టేబుల్‌ను కంపైల్ సమయంలో రూపొందిస్తారు; తరచుగా ఉపయోగించే ఫీల్డ్‌ల ఎన్‌కోడింగ్‌కు ఒక్కసారి టేబుల్‌లో వెతకడం మరియు మ్యాచ్ చేయడం మాత్రమే సరిపోతుంది—స్కానింగ్ లేదా అల్లోకేషన్ ఉండదు.
- Huffman టేబుల్ `hio_http_base` నుంచి వస్తుంది; డీకోడింగ్‌లో 12-బిట్ ఫాస్ట్ టేబుల్ ద్వారా ఒక్కసారిలో ఒకటి లేదా రెండు సింబళ్‌లను విడిచిపెడతారు, పొడవైన కోడ్‌లకు ప్రమాణపద్ధతి ప్రకారం బిట్‌వారీ డీకోడింగ్‌కు తిరిగి వెళ్తారు; ప్యాడింగ్ బిట్‌లు, ఇన్‌లైన్ EOS మరియు ఎక్స్‌పాన్షన్ పరిమితులన్నింటినీ ధృవీకరిస్తారు.
- డైనమిక్ టేబుల్‌లో ఎంట్రీ బైట్‌లను ఒకే `LocalBufMut`‌లో కేంద్రీకరిస్తారు; డిస్క్రిప్టర్‌ల కోసం మాత్రమే రింగ్ ఇండెక్స్‌ను నిర్వహిస్తారు; నేమ్ హ్యాష్ చైన్ కారణంగా ఖచ్చితమైన మ్యాచ్ మరియు పేరు మాత్రమే మ్యాచ్—రెండింటికీ ఒక్కసారి ట్రావర్సల్ చేయడం సరిపోతుంది.
- డీకోడర్ కాల్ చేసేవారి పరిమితిని దాటినా పూర్తి హెడర్ బ్లాక్‌ను వినియోగిస్తుంది; తద్వారా షేర్ చేసిన డైనమిక్ టేబుల్ రిమోట్ వైపుతో సమకాలీకృతంగా ఉంటుంది. పరిమితి దాటడం వల్ల సంబంధిత స్ట్రీమ్ మాత్రమే విఫలమవుతుంది.
- ఫ్రేమ్ రీడర్ ఒకే రీడింగ్ విండోను పునఃఉపయోగిస్తుంది; పూర్తి ఫ్రేమ్‌ను నేరుగా విండో వ్యూలుగా విభజిస్తుంది. చిన్న ఫ్రేమ్‌లు రీడింగ్ సంఖ్యను పెంచవు, ప్రత్యేకంగా అల్లోకేట్ కూడా చేయవు.
- జనరేషన్ బ్రాడ్‌కాస్ట్ గేట్ `Cell<u64>` ద్వారా జనరేషన్‌ను నమోదు చేస్తుంది; ఎదురుచూసేవారు ముందు జనరేషన్‌ను ప్రతిస్థాపించి, ఆ తర్వాత నమోదు చేస్తారు. తనిఖీ మరియు నమోదు మధ్య జరిగే స్థితి మార్పుల వల్ల వేకువేతలు కోల్పోవు.
- ప్రతిసారీ ఎదురుచూసేప్పుడు స్వతంత్ర నోడ్‌ను పట్టుకుంటారు; ఒకే టాస్క్ వేకువేతకర్తను షేర్ చేసే అనేక ఎదురుచూసేవారు పరస్పరం వేకువేయరు లేదా రద్దు చేయరు.
- `hio_buf`, `hio_sync` మరియు `hio_trait` మాత్రమే ఆధారపడుతుంది; నిర్దిష్ట ట్రాన్స్‌మిషన్ లేదా ఈవెంట్ లూప్‌తో బంధించదు.

## ఉపయోగం

ఈ మూడు మాడ్యూల్‌లను విడివిడిగా ఇంపోర్ట్ చేయవచ్చు. ఒక ఫ్రేమ్‌ను చదవడం:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx అనేది ఏదైనా AsyncReadRent ట్రాన్స్‌మిషన్.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id మరియు frame.payload
}
```

రిక్వెస్ట్ హెడర్ బ్లాక్‌ను డీకోడ్ చేయడం:

```rust
use hio_h2::hpack::HpackDecoder;

// raw అనేది పూర్తి హెడర్ బ్లాక్ LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size అనేది RFC 9113 6.5.2లోని header list size.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name మరియు field.val అనేవి LocalBuf వ్యూలు.
  }
}
```

ఒక ఫీల్డ్‌ను ఎన్‌కోడ్ చేయడం:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

షేర్ చేసిన స్థితి మార్పును ఎదురుచూడడం:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## ఇంటర్‌ఫేస్‌లు

- `frame`: `Frame` మరియు `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, అలాగే ఫ్రేమ్ రకాలు, ఫ్లాగ్‌లు, ఎరర్ కోడ్‌లు, సెట్టింగ్ ఐడెంటిఫైయర్‌లు మరియు పరిమాణ స్థిరాంకాలు.
- `head`లో `PendingHead`, `HeadFragErr`, `MAX_EMPTY_FRAG` ఉన్నాయి; బైట్ పరిమితి మరియు ఖాళీ ఫ్రేమ్ బడ్జెట్ ప్రకారం `CONTINUATION` హెడర్ బ్లాక్‌లను క్రమంగా జోడిస్తుంది.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` మరియు `ENTRY_OVERHEAD`; ట్రెయిలర్ ధృవీకరణ `trailer_ok`; Huffman ఎన్‌కోడింగ్/డీకోడింగ్‌ను `hio_http_base` నుంచి పునఃఎగుమతి చేస్తారు: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` మరియు `wait`.
- `mux`లో క్లయింట్, సర్వర్ పంచుకునే కనెక్షన్ మల్టీప్లెక్సింగ్ స్టేట్ మెషిన్ (`conn::{Conn, Slot, Role, Fail}`), రిసీవ్ విండో మరియు క్రెడిట్ లెక్కింపు (`flow::{ConnFlow, StreamFlow}`), స్ట్రీమ్ గుర్తింపు ప్రదేశం (`id::StreamId`), అవుట్‌బౌండ్ ఫ్రేమ్ క్యూ (`out::{Out, MAX_PENDING_CTRL}`), బ్యాచ్ రైట్ కార్యాలు (`pump::{Writer, write_pump}`, `Unsupported` స్వయంచాలక క్రమ వెనకబడటాన్ని మద్దతు ఇస్తుంది), మరియు ఫ్లో-కంట్రోల్ బాడీ పంపిణీ (`send::{Env, SendSlot, SendEnd, send_body}`).
