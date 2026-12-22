[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ఇంగ్లీషు](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![సరళ చైనీస్](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio క్లయింట్ మరియు సర్వర్‌లు ఉమ్మడిగా ఉపయోగించే HTTP/1.1 బైట్-లెవల్ ఫ్రేమింగ్.

రెండు దిశలూ ఒకే లైన్ ఫార్మాట్‌ను పార్స్ చేస్తాయి, అందువల్ల భద్రతా-సున్నితమైన పార్సింగ్ కోర్‌లో ఒక ప్రతి మాత్రమే ఉంచబడింది: ఫీల్డ్-లైన్ విభజన, ప్రీరీడ్ విండో, chunked ట్రాన్స్‌ఫర్ డీకోడింగ్ మరియు కనెక్షన్/ఫ్రేమింగ్ ఫీల్డ్‌ల కోలాప్స్. RFC 9110 టోకెన్ టేబుల్ మరియు కంట్రోల్ బైట్ స్కానింగ్ [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) నుంచి వస్తుంది; ఇవి HTTP/2, HTTP/3‌తో కూడా ఉమ్మడిగా ఉపయోగించబడతాయి. ప్రతి ప్రోటోకాల్ లెవల్ తన స్టార్టింగ్ లైన్, దిశా విధానం మరియు ఎరర్ మ్యాపింగ్‌ను మాత్రమే ఉంచుకుంటుంది.

## ప్రధాన లక్షణాలు

- ఉమ్మడి కంట్రోల్ బైట్ స్కానింగ్ ఒక మెషిన్ వర్డ్‌తో ఎనిమిది బైట్‌లను ఏకకాలంలో పరిశీలిస్తుంది; టోకెన్ టేబుల్ కంపైల్ సమయంలో రూపొందించబడుతుంది.
- ఫీల్డ్ పేరు మరియు ఫీల్డ్ విలువ రెండూ రీడ్ విండోపైని బైట్ పరిధులు; ఫీల్డ్‌లను విభజించేటప్పుడు కంటెంట్‌ను కాపీ చేయరు.
- రీడ్ విండో వినియోగించిన స్థానానికి మాత్రమే ముందుకు సాగుతుంది, బైట్‌లను తరలించదు; పూర్తి హెడర్‌ను నేరుగా ఒకే బ్లాక్‌లోని జీరో-కాపీ వ్యూగా విభజిస్తుంది.
- ఏకైక ఇన్‌క్రీమెంటల్ హెడర్ స్కానర్ లైన్ కర్సర్, CRLF మరియు ఖాళీ-లైన్ గుర్తింపు, ఫీల్డ్ లెక్క మరియు రెండు గరిష్ఠ పరిమితులను కలిగి ఉంటుంది; క్లయింట్ మరియు సర్వర్‌లు స్టార్టింగ్ లైన్, దిశా విధానం మరియు ఎరర్ నిర్మాణాన్ని మాత్రమే అందిస్తాయి.
- `Connection`, `Content-Length` మరియు `Transfer-Encoding` ఫీల్డ్‌ల కోలాప్స్ ఈ crate‌లో ఒకసారి మాత్రమే అమలు చేయబడుతుంది; రెండు వైపులా పునరావృత పొడవు మరియు తెలియని coding కోసం విధానాలను ఎంచుకోవడం మాత్రమే జరుగుతుంది.
- chunked డీకోడర్ స్టేట్ మెషిన్‌ను మాత్రమే నిలుపుకుంటుంది; రీడ్ విండో, ట్రాన్స్‌ఫర్ మరియు టైమ్‌అవుట్‌లను కనెక్షన్ అందిస్తుంది.
- ఒకే ఎరర్ రకం స్మగ్లింగ్, ప్రోటోకాల్, ఫీల్డ్, పరిమితి-దాటడం, EOF, టైమ్‌అవుట్ మరియు ట్రాన్స్‌ఫర్ వైఫల్యాలను విభజిస్తుంది; రెండు వైపులూ వాటి సొంత ఎరర్‌లకు మ్యాప్ చేసుకుంటాయి.
- `hio_buf`, `hio_exec` మరియు `hio_trait` మాత్రమే ఆధారపడుతుంది; నిర్దిష్ట ట్రాన్స్‌ఫర్ లేదా ఈవెంట్ లూప్‌తో బంధించబడదు.

## ఉపయోగం

ఒక లైన్‌లోని ఫీల్డ్‌లను విభజించడం:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name మరియు field.val ఇన్‌పుట్ బైట్‌లను బోరో చేస్తాయి.
```

ఏదైనా `AsyncReadRent` ట్రాన్స్‌ఫర్‌పై హెడర్‌ను చదివి, తరువాత chunked బాడీని చదవడం:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// పూర్తి హెడర్ ఉండే వరకు రీడ్ విండోను నిరంతరం నింపి, తరువాత హెడర్‌ను విభజించి తీసుకోవాలి.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // బైట్‌లను కాలర్‌కు అప్పగించి, తరువాత వినియోగించాలి.
  body.consume(cnt);
}
```

## ఇంటర్‌ఫేస్‌లు

- వ్యాకరణం: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- పరిధులు: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- ఫ్రేమింగ్ కోలాప్స్: `Framing`, `FramingErr`, `ContentLenPolicy`.
- రీడ్ విండో: `Recv`.
- హెడర్ స్కానింగ్: `HeadScan`, `HeadLine`.
- బాడీ: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- ఎరర్‌లు: `FrameErr`, `TXT_BARE_LF`, అలాగే క్లయింట్ మరియు సర్వర్‌లు ఉమ్మడిగా ఉపయోగించే `text` టెక్స్ట్.
