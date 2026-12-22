# hio_http_base

HTTP/1.1, HTTP/2 ଓ HTTP/3 ପାଇଁ ସାଧାରଣ ବାଇଟ୍-ସ୍ତରୀୟ ବ୍ୟାକରଣ।

ତିନୋଟି ପ୍ରୋଟୋକଲ୍ କ୍ଷେତ୍ର-ନାମ, ନିୟନ୍ତ୍ରଣ ବାଇଟ୍ ଓ Huffman ଏନ୍‌କୋଡିଂର ଟେବୁଲ୍ ଓ ସ୍କାନର୍‌କୁ ଏଠାରେ କେନ୍ଦ୍ରୀଭୂତ କରିଛି, ଯାହାଦ୍ୱାରା ପ୍ରତ୍ୟେକ ପ୍ରୋଟୋକଲ୍ ସ୍ତରରେ ଅଲଗା ସଂସ୍କରଣ ଲେଖି ଧୀରେ ଧୀରେ ସେଗୁଡ଼ିକ ପରସ୍ପରଠାରୁ ଅଲଗା ହୋଇଯିବାକୁ ରୋକାଯାଏ।

କ୍ଷେତ୍ର-ମୂଲ୍ୟର ଆରମ୍ଭ ଓ ଶେଷରେ ଥିବା ଖାଲି ସ୍ଥାନ (OWS) ହିଁ ପ୍ରୋଟୋକଲ୍‌ଗୁଡ଼ିକ ମଧ୍ୟରେ ପାର୍ଥକ୍ୟର ସ୍ଥାନ: HTTP/2 ଓ HTTP/3, RFC 9113 §8.2.1 ଓ RFC 9114 §4.1.2 ଅନୁସାରେ ଏହାକୁ ପ୍ରତ୍ୟାଖ୍ୟାନ କରନ୍ତି; HTTP/1.1ର କ୍ଷେତ୍ର-ପଙ୍କ୍ତିରେ ଏହାକୁ ଅନୁମତି ଦିଆଯାଏ ଏବଂ କାଟି ସଂକୁଚିତ କରାଯାଏ।

## ମୁଖ୍ୟ ବୈଶିଷ୍ଟ୍ୟ

- RFC 9110ର token ଟେବୁଲ୍ କମ୍ପାଇଲ୍ ସମୟରେ ତିଆରି ହୁଏ; ନିୟନ୍ତ୍ରଣ ବାଇଟ୍ ସ୍କାନିଂ ରନ୍‌ଟାଇମ୍‌ରେ ସର୍ବାଧିକ ଚଉଡ଼ାର SIMD ସ୍ତର ବାଛେ; କ୍ଷେତ୍ର-ମୂଲ୍ୟର UTF-8 ଯାଞ୍ଚକୁ ଏହା ସହିତ ଏକକ ପରିଭ୍ରମଣରେ ଏକୀକୃତ କରାଯାଏ।
- RFC 7541 Appendix Bର Huffman ଟେବୁଲ୍, ଏନ୍‌କୋଡର୍ ଏବଂ ସୀମିତ-ସୀମା ଥିବା ଡିକୋଡର୍‌ର କେବଳ ଗୋଟିଏ ଲେଖାଏ ସଂସ୍କରଣ ରହିଛି।
- RFC 7541 §5.1 ଓ RFC 9204 §4.1ର ପ୍ରିଫିକ୍ସ ପୂର୍ଣ୍ଣସଂଖ୍ୟା ପାଇଁ ଗୋଟିଏ ସାଧାରଣ ଏନ୍‌କୋଡିଂ ଓ ଡିକୋଡିଂ ବ୍ୟବସ୍ଥା ବ୍ୟବହୃତ ହୁଏ।
- HTTP/2 କ୍ଷେତ୍ର ଯାଞ୍ଚ ଓ ପ୍ସୁଡୋ-ହେଡର୍ ସ୍କାନିଂ ଏକାସାଙ୍ଗେ କ୍ଲାଏଣ୍ଟ୍ ଓ ସର୍ଭର୍—ଉଭୟଙ୍କୁ ସେବା ପ୍ରଦାନ କରେ।
- ପ୍ୟାଡିଂ-ବିହୀନ base64url ଏନ୍‌କୋଡିଂ ଓ ଡିକୋଡିଂ, ଏବଂ `Method`/`StatusCode` ଶବ୍ଦାବଳୀ ମଧ୍ୟ ଏହି crate ଦ୍ୱାରା ଏକକ ଭାବେ ଯୋଗାଯାଏ।
- କେବଳ `hio_buf` ଉପରେ ନିର୍ଭର କରେ; କୌଣସି ପ୍ରୋଟୋକଲ୍ ଷ୍ଟାକ୍ କିମ୍ବା ଇଭେଣ୍ଟ୍ ଲୁପ୍‌କୁ ଅନ୍ତର୍ଭୁକ୍ତ କରେ ନାହିଁ।
- Cookie ମୂଲ୍ୟର ବ୍ୟାକରଣ, ସର୍ବାଧିକ ଆୟୁସ୍ ସୀମା ଓ ତ୍ରୁଟି ବାର୍ତ୍ତା ଏହି crate ଦ୍ୱାରା ଏକକ ଭାବେ ଯୋଗାଯାଏ, ଯାହା RPC କର୍ଣ୍ଣେଲ୍ ଓ ଡିଭାଇସ୍ cookie ସ୍ତରରେ ପୁନଃବ୍ୟବହାର କରାଯାଏ।

## ବ୍ୟବହାର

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

## ଇଣ୍ଟରଫେସ୍

- ବ୍ୟାକରଣ: `is_tchar`、`is_token`、`has_bad_ctl`、`has_bad_field_ctl`、`validate_field_value`、`FieldValErr`、`trim_ows`、`is_hop_field`、`H2FieldErr`、`h2_field_err`、`h2_field_str_err`、`h2_response_name_ok`、`h2_response_field_ok`、`h2_trailer_field_ok`、`is_host_byte`、`valid_authority`、`valid_path`、`parse_decimal_u64`、`scheme_prefix_len`、`DEFAULT_MAX_FIELD_CNT`、`is_forbidden_trailer`、`te_trailers`、`h2_request_field_ok`、`parse_status_code`।
- Huffman: `huffman_len`、`huffman_encode`、`huffman_encode_into`、`huffman_decode`、`HuffmanError`।
- ପ୍ରିଫିକ୍ସ ପୂର୍ଣ୍ଣସଂଖ୍ୟା: `ByteSink`、`encode`、`decode`、`PrefixIntErr`।
- Base64url（`b64`）: `encoded_len`、`encode`、`decode`、`decode_exact`।
- ଶବ୍ଦାବଳୀ（`vocab`）: `Method`（`from_bytes`、`as_str`、`is_head`、`is_idempotent`）、`StatusCode`（`from_u16`、`as_u16`、`is_success`、`is_bodyless`、`reason`）।
- ପ୍ସୁଡୋ-ହେଡର୍: `Pseudo`、`FieldErr`、`scan_pseudo`、`PseudoReqErr`、`validate_request_pseudo`।
- Cookie（`cookie`）: `MAX_AGE_SEC`、`ERR_NAME`、`ERR_VALUE`、`value_ok`।
