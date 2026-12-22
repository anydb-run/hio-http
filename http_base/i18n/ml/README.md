# hio_http_base

HTTP/1.1, HTTP/2, HTTP/3 എന്നിവ പങ്കിടുന്ന ബൈറ്റ്-ലെവൽ ഗ്രാമർ.

മൂന്ന് പ്രോട്ടോക്കോളുകളും പങ്കിടുന്ന ഫീൽഡ് പേരുകൾ, നിയന്ത്രണ ബൈറ്റുകൾ, Huffman എൻകോഡിങ് ടേബിളുകളും സ്കാനറുകളും ഇവിടെ കേന്ദ്രീകരിച്ചിരിക്കുന്നു; അതിലൂടെ ഓരോ പ്രോട്ടോക്കോൾ ലെയറിലും അവ വീതംവെച്ച് എഴുതി പിന്നീട് ക്രമേണ വ്യത്യസ്തമാകുന്നത് ഒഴിവാക്കുന്നു.

ഫീൽഡ് മൂല്യങ്ങളുടെ തുടക്കത്തിലെയും അവസാനത്തിലെയും വെറ്റ്‌സ്പേസുകൾ (OWS) ആണ് പ്രോട്ടോക്കോളുകൾ തമ്മിലുള്ള വ്യത്യാസം: HTTP/2-യും HTTP/3-യും RFC 9113 §8.2.1, RFC 9114 §4.1.2 എന്നിവ പ്രകാരം അവ നിരസിക്കുന്നു; HTTP/1.1-ലെ ഫീൽഡ് വരികൾക്ക് അനുവദനീയമാണ്, കൂടാതെ അവ ട്രിം ചെയ്യുകയും ചെയ്യുന്നു.

## പ്രധാന സവിശേഷതകൾ

- RFC 9110-ലെ token ടേബിൾ കമ്പൈൽ സമയത്ത് ജനറേറ്റ് ചെയ്യുന്നു; നിയന്ത്രണ ബൈറ്റ് സ്കാനിങ് റൺടൈമിൽ ഏറ്റവും വിശാലമായ SIMD ലെവൽ തിരഞ്ഞെടുക്കുന്നു; ഫീൽഡ് മൂല്യങ്ങളുടെ UTF-8 പരിശോധനയും ഇതുമായി സംയോജിപ്പിച്ച് ഒരൊറ്റ ട്രാവർസലായി നടത്തുന്നു.
- RFC 7541 Appendix B-ലെ Huffman ടേബിളും എൻകോഡറും പരിമിതമായ ഡികോഡറും ഓരോന്ന് ഒരു പകർപ്പ് മാത്രമേയുള്ളൂ.
- RFC 7541 §5.1-ലെയും RFC 9204 §4.1-ലെയും പ്രീഫിക്സ് പൂർണ്ണസംഖ്യകൾക്ക് ഒരൊറ്റ എൻകോഡിങ്/ഡികോഡിങ് സംവിധാനം പങ്കിടുന്നു.
- HTTP/2 ഫീൽഡ് പരിശോധനയും പ്സ്യൂഡോഹെഡർ സ്കാനിങ്ങും ക്ലയന്റിനും സർവറിനും ഒരുപോലെ സേവനം നൽകുന്നു.
- പാഡിങ് ഇല്ലാത്ത base64url എൻകോഡിങ്/ഡികോഡിങ്ങും `Method`/`StatusCode` വോക്കബുലറികളും ഈ crate തന്നെയാണ് ഏകീകൃതമായി നൽകുന്നത്.
- `hio_buf` മാത്രമാണ് ആശ്രയിക്കുന്നത്; യാതൊരു പ്രോട്ടോക്കോൾ സ്റ്റാക്കോ ഇവന്റ് ലൂപ്പോ ഉൾപ്പെടുത്തുന്നില്ല.
- Cookie മൂല്യങ്ങളുടെ ഗ്രാമറും ആയുസ്സിന്റെ പരമാവധിയും തെറ്റ് സന്ദേശങ്ങളും ഈ crate തന്നെയാണ് ഏകീകൃതമായി നൽകുന്നത്; RPC കേർണലിനും ഉപകരണ cookie ലെയറിനും അവ പുനഃഉപയോഗിക്കാം.

## ഉപയോഗം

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

## ഇന്റർഫേസുകൾ

- ഗ്രാമർ: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- പ്രീഫിക്സ് പൂർണ്ണസംഖ്യകൾ: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- വാക്കഭണ്ഡാരം (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- മിഥ്യാ ഹെഡറുകൾ: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- കുക്കി (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
