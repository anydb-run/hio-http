# hio_http_base

HTTP/1.1, HTTP/2 ಮತ್ತು HTTP/3 ಸಾಮಾನ್ಯವಾಗಿ ಹಂಚಿಕೊಳ್ಳುವ ಬೈಟ್-ಮಟ್ಟದ ವ್ಯಾಕರಣ.

ಮೂರು ಪ್ರೋಟೋಕಾಲ್‌ಗಳು ಫೀಲ್ಡ್ ಹೆಸರುಗಳನ್ನು, ನಿಯಂತ್ರಣ ಬೈಟ್‌ಗಳನ್ನು ಮತ್ತು Huffman ಕೋಡಿಂಗ್ ಕೋಷ್ಟಕಗಳನ್ನು ಹಾಗೂ ಸ್ಕ್ಯಾನರ್‌ಗಳನ್ನು ಹಂಚಿಕೊಳ್ಳುತ್ತವೆ; ಇವನ್ನು ಇಲ್ಲಿ ಕೇಂದ್ರೀಕರಿಸಲಾಗಿದೆ, ಪ್ರತಿಯೊಂದು ಪ್ರೋಟೋಕಾಲ್ ಪದರವೂ ಪ್ರತ್ಯೇಕವಾಗಿ ಬರೆದು ಕ್ರಮೇಣ ವಿಭಜನೆಗೊಳ್ಳುವುದನ್ನು ತಪ್ಪಿಸಲು.

ಫೀಲ್ಡ್ ಮೌಲ್ಯದ ಆರಂಭ ಮತ್ತು ಅಂತ್ಯದಲ್ಲಿರುವ ಬಾಕಿ ಅಕ್ಷರಗಳು (OWS) ಪ್ರೋಟೋಕಾಲ್ ವ್ಯತ್ಯಾಸವಾಗಿದೆ: HTTP/2 ಮತ್ತು HTTP/3 RFC 9113 §8.2.1, RFC 9114 §4.1.2 ಪ್ರಕಾರ ನಿರಾಕರಿಸುತ್ತವೆ, HTTP/1.1 ಫೀಲ್ಡ್ ಸಾಲುಗಳು ಅನುಮತಿಸಿ ಕತ್ತರಿಸುತ್ತವೆ.

## ಮುಖ್ಯ ವೈಶಿಷ್ಟ್ಯಗಳು

- RFC 9110ರ token ಕೋಷ್ಟಕವನ್ನು ಸಂಕಲನ ಕಾಲದಲ್ಲಿ ಉತ್ಪಾದಿಸಲಾಗುತ್ತದೆ; ನಿಯಂತ್ರಣ ಬೈಟ್ ಸ್ಕ್ಯಾನಿಂಗ್ ಚಾಲನಾ ಕಾಲದಲ್ಲಿ ಅತ್ಯಂತ ವಿಶಾಲವಾದ SIMD ಮಟ್ಟವನ್ನು ಆಯ್ಕೆಮಾಡುತ್ತದೆ; ಫೀಲ್ಡ್ ಮೌಲ್ಯಗಳ UTF-8 ಪರಿಶೀಲನೆಯನ್ನೂ ಅದರೊಂದಿಗೆ ಒಂದೇ ಪರಿಭ್ರಮಣೆಯಾಗಿ ಸಂಯೋಜಿಸಲಾಗಿದೆ.
- RFC 7541 Appendix Bರ Huffman ಕೋಷ್ಟಕ, ಎನ್‌ಕೋಡರ್ ಮತ್ತು ಮಿತಿಬದ್ಧ ಡಿಕೋಡರ್‌ಗಳಲ್ಲಿ ಪ್ರತಿಯೊಂದೂ ಒಂದೇ ಆವೃತ್ತಿ ಮಾತ್ರ.
- RFC 7541 §5.1 ಮತ್ತು RFC 9204 §4.1ರ ಪ್ರೀಫಿಕ್ಸ್ ಪೂರ್ಣಾಂಕಗಳ ಒಂದೇ ಎನ್‌ಕೋಡಿಂಗ್/ಡಿಕೋಡಿಂಗ್ ವ್ಯವಸ್ಥೆಯನ್ನು ಹಂಚಿಕೊಳ್ಳಲಾಗಿದೆ.
- HTTP/2 ಫೀಲ್ಡ್ ಪರಿಶೀಲನೆ ಮತ್ತು ಪ್ಸ್ಯೂಡೋ-ಹೆಡರ್ ಸ್ಕ್ಯಾನಿಂಗ್ ಕ್ಲೈಂಟ್ ಮತ್ತು ಸರ್ವರ್ ಎರಡನ್ನೂ ಏಕಕಾಲದಲ್ಲಿ ಸೇವೆ ಸಲ್ಲಿಸುತ್ತವೆ.
- ಪ್ಯಾಡಿಂಗ್ ರಹಿತ base64url ಎನ್‌ಕೋಡಿಂಗ್/ಡಿಕೋಡಿಂಗ್ ಮತ್ತು `Method`/`StatusCode` ಪದಾವಳಿಗಳನ್ನೂ ಈ crate ಏಕೀಕೃತವಾಗಿ ಒದಗಿಸುತ್ತದೆ.
- ಇದು `hio_buf` ಅನ್ನು ಮಾತ್ರ ಅವಲಂಬಿಸುತ್ತದೆ; ಯಾವುದೇ ಪ್ರೋಟೋಕಾಲ್ ಸ್ಟ್ಯಾಕ್ ಅಥವಾ ಇವೆಂಟ್ ಲೂಪ್ ಅನ್ನು ಪರಿಚಯಿಸುವುದಿಲ್ಲ.
- Cookie ಮೌಲ್ಯದ ವ್ಯಾಕರಣ, ಆಯುಷ್ಯ ಮಿತಿ ಮತ್ತು ದೋಷ ಸಂದೇಶಗಳನ್ನು ಈ crate ಏಕೀಕೃತವಾಗಿ ಒದಗಿಸುತ್ತದೆ; RPC ಕೋರ್ ಮತ್ತು ಸಾಧನ cookie ಪದರಗಳು ಅವುಗಳನ್ನು ಮರುಬಳಕೆ ಮಾಡಬಹುದು.

## ಬಳಕೆ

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

## ಇಂಟರ್ಫೇಸ್

- ವ್ಯಾಕರಣ: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- ಪ್ರೀಫಿಕ್ಸ್ ಪೂರ್ಣಾಂಕಗಳು: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- ಪದಾವಳಿ (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- ಪ್ಸ್ಯೂಡೋ-ಹೆಡರ್‌ಗಳು: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
