# hio_http_base

HTTP/1.1, HTTP/2 અને HTTP/3 માં સામાન્ય બાય્ટ-સ્તરનું વ્યાકરણ.

ત્રણેય પ્રોટોકોલ ક્ષેત્રનામો, નિયંત્રણ બાય્ટ્સ અને Huffman એન્કોડિંગની ટેબલ્સ અને સ્કેનર શેર કરે છે; અહીં કેન્દ્રિત રાખવાથી દરેક પ્રોટોકોલ સ્તરે અલગ કોડ લખીને ધીમે ધીમે વિખેરાઈ જવાનું રોકાય છે.

ક્ષેત્ર મૂલ્યના શરૂ અને અંતમાંના વાક્ય (OWS) પ્રોટોકોલો વચ્ચેનો તફાવત છે: HTTP/2 અને HTTP/3 RFC 9113 §8.2.1, RFC 9114 §4.1.2 પ્રમાણે તેને નકારે છે, HTTP/1.1ના ક્ષેત્ર લાઇન્સ તેને માન્ય ગણે છે અને ટ્રિમ કરે છે.

## મુખ્ય લક્ષણો

- RFC 9110 ની token ટેબલ કંપાઇલ ટાઈમ પર બનાવવામાં આવે છે, નિયંત્રણ બાય્ટ સ્કેનિંગ રન ટાઈમ પર સૌથી પહોળું SIMD સ્તર પસંદ કરે છે, અને ક્ષેત્ર મૂલ્યની UTF-8 ચકાસણી તેમાં જોડીને એક જ ટ્રાવર્સલમાં કરવામાં આવે છે.
- RFC 7541 Appendix B ની Huffman ટેબલ, એન્કોડર અને મર્યાદિત ડિકોડર - દરેકનું માત્ર એક જ સંસ્કરણ છે.
- RFC 7541 §5.1 અને RFC 9204 §4.1 ના પ્રીફિક્સ પૂર્ણાંકો એક જ એન્કોડિંગ/ડિકોડિંગ કોડ શેર કરે છે.
- HTTP/2 ક્ષેત્ર ચકાસણી અને પ્સ્યુડો-હેડર સ્કેનિંગ ક્લાયન્ટ અને સર્વર બંનેને એકસાથે સેવા આપે છે.
- પેડિંગ વગરની base64url એન્કોડિંગ/ડિકોડિંગ અને `Method`/`StatusCode` શબ્દાવલી પણ આ crate દ્વારા એકીકૃત રીતે પ્રદાન કરવામાં આવે છે.
- માત્ર `hio_buf` પર નિર્ભર છે, કોઈ પણ પ્રોટોકોલ સ્ટેક અથવા ઇવેન્ટ લૂપ ન ઉમેરે.
- Cookie મૂલ્યનું વ્યાકરણ, ઉપયોગ-મર્યાદા અને ભૂલ સંદેશો આ crate દ્વારા એકીકૃત રીતે પ્રદાન કરવામાં આવે છે, જેથી RPC કોર અને ડિવાઇસ કૂકી સ્તરે પુનઃઉપયોગ થઈ શકે.

## ઉપયોગ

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

## ઇન્ટરફેસ

- વ્યાકરણ: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- પ્રીફિક્સ પૂર્ણાંક: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- શબ્દાવલી (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- પ્સ્યુડો-હેડર: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
