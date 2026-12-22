[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ఆంగ్లం](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![చైనీస్ సరళీకృతం](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio క్లయింట్ మరియు సర్వర్‌లు ఉమ్మడిగా ఉపయోగించే HTTP కంటెంట్ ఎన్‌కోడింగ్ ఒప్పందం.

ఈ ప్యాకేజీ ప్రతి HTTP ఎండ్‌పాయింట్‌కు అవసరమైన, కానీ శుద్ధ లైన్-ప్రోటోకాల్ ప్యాకేజీలు భరించకూడని మూడు విషయాలను మాత్రమే నిర్వహిస్తుంది: RFC 9110 ఎన్‌కోడింగ్ టోకెన్‌లు, `Accept-Encoding` నెగోషియేటర్, అలాగే సున్నా `dyn` ఎన్‌కోడింగ్/డీకోడింగ్ Trait‌లు మరియు Zstandard, Brotli, gzip అమలులు. ఇది శుద్ధ వ్యాకరణ ప్యాకేజీకి పైగా, `hio_srv` మరియు `hio_req`‌కు కింద ఉంటుంది; అందువల్ల ఫీల్డ్‌ల స్లైస్‌ను మాత్రమే పార్స్ చేసినప్పుడు ఫ్రేమ్ ఎన్‌కోడింగ్/డీకోడింగ్ లేదా రన్‌టైమ్‌ను తప్పనిసరిగా ప్రవేశపెట్టాల్సిన అవసరం ఉండదు.

## ప్రధాన లక్షణాలు

- `Encoding` అనేది `identity`, `zstd`, `br`, `gzip` తోపాటు ఏదైనా `Custom(&'static str)` టోకెన్‌ను సూచిస్తుంది. కస్టమ్ టోకెన్‌ల సమానత్వం HTTP టోకెన్‌ల కేస్-ఇన్‌సెన్సిటివ్ పోలిక ప్రకారం నిర్ణయించబడుతుంది; అయితే అవి అంతర్నిర్మిత వేరియంట్‌లతో సమానంగా పరిగణించబడవు.
- `parse_content_encoding_buf` ఒకేసారి `Content-Encoding` జాబితాను పార్స్ చేసి, కాల్ చేసేవారి సొంత బఫర్‌లో (స్టాక్‌పై కూడా సాధ్యం, సున్నా అల్లోకేషన్) నిల్వ చేస్తుంది; టోకెన్‌లు కానివి, తెలియని ఎన్‌కోడింగ్‌లు, అలాగే మిగిలిన సామర్థ్యాన్ని మించే పొరల సంఖ్యను తిరస్కరిస్తుంది; `parse_content_encoding_li` అనేది `Vec`కు వరుసగా జోడించే అదే రకమైన ఎంట్రీ పాయింట్.
- `negotiate_accept_encoding` RFC 9110 §12.5.3ను అమలు చేస్తుంది; ప్రతి స్థితి స్టాక్‌పైనే ఉంటుంది. ఖచ్చితమైన ఎన్‌కోడింగ్‌లు `*`ను కవర్ చేస్తాయి, `q=0`ను స్పష్టంగా తిరస్కరిస్తాయి, అక్రమ `q`లు ఉన్న ఐటెమ్‌ను విడిచిపెడతాయి, సమాన ప్రాధాన్యం ఉన్నవి సర్వర్ `pref_li` క్రమం ప్రకారం గెలుస్తాయి; `*`కు అధికారం మాత్రమే కేటాయించబడుతుంది, ఫలితం ఎల్లప్పుడూ ప్రాధాన్య జాబితాలోని ఐటెమ్‌గా ఉంటుంది.
- `Codec`, `OneShotEncoder`, `StreamEncoder` మరియు `StreamDecoder` అన్నీ స్టాటిక్‌గా డిస్పాచ్ చేయబడతాయి. `CodecChain` ఏదైనా పొరలను `NoCodec`ను అంత్య యూనిట్‌గా చేసి కలుపుతుంది; `Box<dyn ...>` అవసరం లేదు.
- `DecodeLimit` అవిశ్వసనీయ బైట్‌లు ఎన్‌కోడర్/డీకోడర్‌లోకి ప్రవేశించే ముందు స్లైడింగ్ విండో, సంచిత అవుట్‌పుట్ మరియు నెస్టెడ్ పొరల సంఖ్యను పరిమితం చేస్తుంది.
- Zstandard కోసం `mzstd`ను ఉపయోగిస్తుంది; `window_log <= 23`ను స్పష్టంగా రాస్తుంది (RFC 9659లోని 8 MiB పరిమితి, Chrome 123+ మరియు Firefox 126+లో తప్పనిసరి), అలాగే `ZSTD_e_flush` ద్వారా సింక్రోనస్ ఫ్లాష్‌ను నడుపుతుంది.
- Brotli `brotli`ను ఉపయోగిస్తుంది; quality పరిధి `0..=11`, `lgwin <= 22`; gzip మరియు RFC 1950 zlib (`deflate`) రెండూ `flate2` యొక్క ప్యూర్ Rust `zlib-rs` బ్యాకెండ్‌ను పంచుకుంటాయి. ఎన్‌కోడింగ్/డీకోడింగ్ ఫలితాలను నేరుగా లక్ష్య సామర్థ్యంలోకి రాస్తుంది, అనవసర కాపీలు తప్పించబడతాయి; gzip అనేక మెంబర్‌లను మద్దతు ఇచ్చి, అన్ని మెంబర్‌లు ఒకే అవుట్‌పుట్ బడ్జెట్‌ను పంచుకునేలా చేస్తుంది.
- `default-features = false` అయినప్పుడు ఏ కంప్రెషన్ బ్యాకెండ్‌నూ లింక్ చేయదు. `zstd` మరియు `br`లను `std` లేకుండానే నిర్మించవచ్చు; `gzip` మరియు `deflate`లు `std`ను అవసరం చేసుకుంటాయి, ఎందుకంటే `flate2`కు `no_std` మోడ్ లేదు.

## ఉపయోగం

```rust
use hio_compress::{
  BuiltinCodec, Codec, DecodeLimit, DEFAULT_PREF_LI, Encoding, OneShotEncoder,
  StreamDecoder, negotiate_accept_encoding,
};

let chosen = negotiate_accept_encoding(&[b"gzip, br, zstd"], DEFAULT_PREF_LI)
  .unwrap_or(Encoding::Identity);
assert_eq!(chosen, Encoding::Zstd);

let codec = BuiltinCodec::for_encoding(chosen).unwrap();
let mut enc = codec.one_shot().unwrap();
let mut coded = Vec::new();
enc.compress_into(b"hello", &mut coded).unwrap();

let mut dec = codec.decoder(DecodeLimit::new()).unwrap();
let mut plain = Vec::new();
dec.push(&coded, &mut plain).unwrap();
dec.finish(&mut plain).unwrap();
assert_eq!(plain, b"hello");
```

## ఇంటర్‌ఫేస్‌లు

- ఎన్‌కోడింగ్ టోకెన్‌లు: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (పునరావృతమయ్యే ప్రతి హెడ్డర్ విలువను ఒకే బఫర్‌లో వరుసగా విలీనం చేస్తుంది).
- నెగోషియేషన్: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- ఎన్‌కోడింగ్/డీకోడింగ్ Trait‌లు: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- స్టాటిక్ కలయికలు: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- పరిమితులు: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- అంతర్నిర్మిత అల్గారిథమ్‌లు (ఫీచర్ స్విచ్‌ల ఆధారంగా): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` ఫీచర్‌ను సక్రియం చేయాలి; డీఫాల్ట్ నెగోషియేషన్ జాబితాలో చేరదు).
- పొరపాట్లు: `CompressError`.
