# hio_http_base

HTTP/1.1, HTTP/2, HTTP/3 మూడూ పంచుకునే బైట్-స్థాయి వ్యాకరణం.

ఈ మూడు ప్రోటోకాల్‌లు క్షేత్ర పేర్లు, నియంత్రణ బైట్‌లు, Huffman ఎన్‌కోడింగ్ టేబుల్‌లు, స్కానర్‌లను పంచుకుంటాయి; అన్నీ ఇక్కడే కేంద్రీకరించడం ద్వారా ప్రతి ప్రోటోకాల్ పొర వేర్వేరు వెర్షన్‌లను రాసి క్రమంగా విడిపోవడాన్ని నివారిస్తాము.

క్షేత్ర విలువల ప్రారంభ-ముగింపు ఖాళీలు (OWS) ప్రోటోకాల్‌ల మధ్య తేడాకు కారణం: HTTP/2, HTTP/3 RFC 9113 §8.2.1, RFC 9114 §4.1.2 ప్రకారం వాటిని తిరస్కరిస్తాయి; HTTP/1.1 క్షేత్ర వరుసలు వాటిని అనుమతించి తరువాత తొలగిస్తాయి.

## ప్రధాన లక్షణాలు

- RFC 9110 token టేబుల్‌ను కంపైల్ సమయంలో రూపొందిస్తారు; నియంత్రణ బైట్ స్కానింగ్ రన్‌టైమ్‌లో అత్యంత వెడల్పైన SIMD స్థాయిని ఎంచుకుంటుంది; క్షేత్ర విలువల UTF-8 ధృవీకరణను అదే పర్యాయంలో పూర్తి చేస్తారు.
- RFC 7541 Appendix Bలోని Huffman టేబుల్, ఎన్‌కోడర్, పరిమిత డీకోడర్—ప్రతిదీ ఒక్కటే.
- RFC 7541 §5.1, RFC 9204 §4.1 ప్రీఫిక్స్ పూర్ణాంకాలు ఒకే ఎన్/డీకోడింగ్ అమలును పంచుకుంటాయి.
- HTTP/2 క్షేత్ర ధృవీకరణ, ప్సూడో-హెడర్ స్కానింగ్ క్లయింట్‌ను, సర్వర్‌ను ఒకేసారి సేవ చేస్తాయి.
- ప్యాడింగ్-లేని base64url ఎన్/డీకోడింగ్, `Method`/`StatusCode` శబ్దావళులూ ఈ crate ఏకీకృతంగా అందిస్తుంది.
- `hio_buf`పై మాత్రమే ఆధారపడుతుంది; ఏ ప్రోటోకాల్ స్టాక్‌నో, ఈవెంట్ లూప్‌నో పరిచయం చేయదు.
- Cookie విలువ వ్యాకరణం, గరిష్ఠ ఆయుష్షు, దోష సందేశాలు—అన్నీ ఈ crate ఏకీకృతంగా అందిస్తుంది; RPC కోర్, డివైస్ cookie పొరలు వాటిని పునఃఉపయోగించుకోవచ్చు.

## ఉపయోగం

```rust
use hio_http_base::grammar::{h2_field_err, parse_decimal_u64, trim_ows};
use hio_http_base::huffman::{huffman_decode, huffman_encode};

let len = parse_decimal_u64(b"123");
assert_eq!(len, Some(123));
assert!(h2_field_err(b"content-type", b"text/plain").is_none());
assert_eq!(trim_ows(b" x "), b"x");

let coded = huffman_encode(b"www.example.com");
let plain = huffman_decode(&coded, 64)?;
assert_eq!(plain.as_slice(), b"www.example.com");
```

## ఇంటర్‌ఫేస్‌లు

- వ్యాకరణం: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- ప్రీఫిక్స్ పూర్ణాంకాలు: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- శబ్దావళి (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- ప్సూడో-హెడర్‌లు: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
