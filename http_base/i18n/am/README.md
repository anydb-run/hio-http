# hio_http_base

የHTTP/1.1፣ HTTP/2 እና HTTP/3 ለጋራ የባይት ደረጃ ግራማር።

ሦስቱ ፕሮቶኮሎች የጋራ የመስክ ስሞች፣ የቁጥጥር ባይቶች፣ የHuffman ኢንኮዲንግ ሰንጠረዦችና ስካነሮች ያላቸው ናቸው፤ እነዚህ በዚህ ቦታ ገና አንድ ስሪት ተሰብስበዋል፣ እያንዳንዱ የፕሮቶኮል ንብርብር የራሱን ቅጅ ቢጻፍና ከጊዜ በጊዜ ተለይቆ ለመሄጥ ለመከላከል ነው።

በመስክ እሴቶች መጀመሪያና መጨረሻ ላይ ያሉ ባዶ ቦታዎች (OWS) የፕሮቶኮሎቹ ልዩነት ነው፦ HTTP/2 እና HTTP/3 በRFC 9113 §8.2.1 እና RFC 9114 §4.1.2 መሠረት ይክላከላሉ፤ የHTTP/1.1 የመስክ መስመር ግን ይፈቅዳልና ይቀርጻል።

## ዋና ባህሪያት

- የRFC 9110 የtoken ሰንጠረዥ በኮምፓይል ጊዜ ይፈጠራል፤ የቁጥጥር ባይት ስካኒንግ በሩጫ ጊዜ ሰፊውን የSIMD ደረጃ ይመርጣል፤ የመስክ እሴት UTF-8 ማረጋገጫም ከዚህ ጋር ተዋህዶ በአንድ ጊዜ ይሠራል።
- የRFC 7541 Appendix B የHuffman ሰንጠረዥ፣ ኢንኮደር እና ወሰን ያለው ዲኮደር እያንዳንዳቸው አንድ ብቻ ናቸው።
- የRFC 7541 §5.1 እና RFC 9204 §4.1 የፕሪፊክስ ኢንቲጀሮች አንድ የጋራ ኢንኮዲንግ/ዲኮዲንግ ይጠቀማሉ።
- የHTTP/2 የመስክ ማረጋገጫ እና የፕሱዶ-ሄደር ስካኒንግ ለክላይንትም ሆነ ለሰርቨር ያገለግላሉ።
- ያለ ፓዲንግ base64url ኢንኮዲንግ/ዲኮዲንግ እና `Method`/`StatusCode` ቃላት ሰንጠረዥም በዚህ crate በአንድነት ይቀርባሉ።
- `hio_buf`ን ብቻ ይመረኮዛል፤ ምንም የፕሮቶኮል ስታክ ወይም ኢቨንት ሉፕ አያስገባም።
- የCookie እሴት ግራማር፣ የሕይወት ወሰን እና የስህተት መልእክቶች በዚህ crate በአንድነት ይቀርባሉ፤ የRPC ከርነል እና የመሣሪያ cookie ንብርብር እንዳገለግላቸው።

## አጠቃቀም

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

## መገናኛዎች

- ግራማር፦ `is_tchar`፣ `is_token`፣ `has_bad_ctl`፣ `has_bad_field_ctl`፣ `validate_field_value`፣ `FieldValErr`፣ `trim_ows`፣ `is_hop_field`፣ `H2FieldErr`፣ `h2_field_err`፣ `h2_field_str_err`፣ `h2_response_name_ok`፣ `h2_response_field_ok`፣ `h2_trailer_field_ok`፣ `is_host_byte`፣ `valid_authority`፣ `valid_path`፣ `parse_decimal_u64`፣ `scheme_prefix_len`፣ `DEFAULT_MAX_FIELD_CNT`፣ `is_forbidden_trailer`፣ `te_trailers`፣ `h2_request_field_ok`፣ `parse_status_code`።
- Huffman፦ `huffman_len`፣ `huffman_encode`፣ `huffman_encode_into`፣ `huffman_decode`፣ `HuffmanError`።
- ፕሪፊክስ ኢንቲጀር፦ `ByteSink`፣ `encode`፣ `decode`፣ `PrefixIntErr`።
- Base64url (`b64`)፦ `encoded_len`፣ `encode`፣ `decode`፣ `decode_exact`።
- ቃላት ሰንጠረዥ (`vocab`)፦ `Method` (`from_bytes`፣ `as_str`፣ `is_head`፣ `is_idempotent`)፣ `StatusCode` (`from_u16`፣ `as_u16`፣ `is_success`፣ `is_bodyless`፣ `reason`)።
- ፕሱዶ-ሄደር፦ `Pseudo`፣ `FieldErr`፣ `scan_pseudo`፣ `PseudoReqErr`፣ `validate_request_pseudo`።
- Cookie (`cookie`)፦ `MAX_AGE_SEC`፣ `ERR_NAME`፣ `ERR_VALUE`፣ `value_ok`።
