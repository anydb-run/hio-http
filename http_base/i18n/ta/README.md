# hio_http_base

HTTP/1.1, HTTP/2 மற்றும் HTTP/3 ஆகியவற்றுக்குப் பொதுவான பைட்-நிலை இலக்கணம்.

மூன்று நெறிமுறைகளும் பகிர்ந்துகொள்ளும் அடுக்குப்பெயர்கள், கட்டுப்பாட்டு பைட்டுகள், Huffman குறியாக்க அட்டவணைகள் மற்றும் ஸ்கேனர்கள் அனைத்தும் இங்கே ஒருங்கிணைக்கப்பட்டுள்ளன; ஒவ்வொரு நெறிமுறை அடுக்கும் தனித்தனியாக வரையறுத்துப் பின்னர் படிப்படியாகப் பிரிந்துபோகும் நிலை தவிர்க்கப்படுகிறது.

அடுக்குப்பெயர் மதிப்புகளின் தொடக்கம் மற்றும் முடிவில் உள்ள வெற்றிடங்கள் (OWS) நெறிமுறைகளுக்கு இடையிலான வேறுபாட்டை உருவாக்குகின்றன: HTTP/2 மற்றும் HTTP/3 ஆகியவை RFC 9113 §8.2.1, RFC 9114 §4.1.2 ஆகியவற்றின்படி அவற்றை நிராகரிக்கின்றன; HTTP/1.1-இன் அடுக்குப்பெயர் வரிகள் அவற்றை அனுமதித்து வெற்றிடங்களை வெட்டுகின்றன.

## முக்கிய அம்சங்கள்

- RFC 9110-இன் token அட்டவணை கம்பைல் நேரத்தில் உருவாக்கப்படுகிறது; கட்டுப்பாட்டு பைட்டுகளை ஸ்கேன் செய்யும்போது இயங்குநேரத்தில் மிக அகலமான SIMD நிலை தேர்ந்தெடுக்கப்படுகிறது; அடுக்குப்பெயர் மதிப்புகளின் UTF-8 சரிபார்ப்பும் இதே ஒரு சுற்றுப்பயணத்தில் ஒருங்கிணைக்கப்படுகிறது.
- RFC 7541 Appendix B-இன் Huffman அட்டவணை, குறியாக்கி மற்றும் வரம்புடைய குறியாக்கவிலக்கி ஆகியவற்றின் ஒவ்வொன்றும் ஒரே ஒரு பதிப்பு மட்டுமே உள்ளது.
- RFC 7541 §5.1 மற்றும் RFC 9204 §4.1 ஆகியவற்றின் பூர்வக்குறி முழுஎண்கள் ஒரே குறியாக்க/குறியாக்கவிலக்கி அமைப்பைப் பகிர்ந்துகொள்கின்றன.
- HTTP/2 அடுக்குப்பெயர் சரிபார்ப்பும் போலித் தலைப்பு ஸ்கேனிங்கும் கிளையன்ட் மற்றும் சர்வர் இரண்டிற்கும் ஒரே நேரத்தில் சேவை செய்கின்றன.
- பூச்சி இல்லாத base64url குறியாக்கம்/குறியாக்கவிலக்கல் மற்றும் `Method`/`StatusCode` சொற்களஞ்சியமும் இந்த crate மூலம் ஒருங்கிணைந்து வழங்கப்படுகின்றன.
- `hio_buf` மட்டுமே சார்ந்துள்ளது; எந்த நெறிமுறைத் தளமும் அல்லது நிகழ்வுச் சுற்றும் அறிமுகப்படுத்தப்படுவதில்லை.
- Cookie மதிப்பின் இலக்கணம், ஆயுள் வரம்பு மற்றும் பிழை விளக்கங்கள் இந்த crate மூலம் ஒருங்கிணைந்து வழங்கப்பட்டு, RPC உட்கருவுடன் சாதன cookie அடுக்கு ஆகியவற்றால் மறுபயன்படுத்தப்படுகின்றன.

## பயன்பாடு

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

## இடைமுகங்கள்

- இலக்கணம்: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- பூர்வக்குறி முழுஎண்கள்: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- சொற்களஞ்சியம் (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- போலித் தலைப்புகள்: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
