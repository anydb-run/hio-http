# hio_http_base

Gramatyka bajtowa wspólna dla HTTP/1.1, HTTP/2 i HTTP/3.

Wszystkie trzy protokoły współdzielą nazwy pól, bajty kontrolne oraz tablice i skanery kodowania Huffmana; są skoncentrowane w tym miejscu, aby uniknąć tworzenia oddzielnych implementacji w każdej warstwie protokołu, które z czasem rozbiegałyby się.

Białe znaki (OWS) na początku i końcu wartości pól są punktem rozbieżności między protokołami: HTTP/2 i HTTP/3 odrzucają je zgodnie z RFC 9113 §8.2.1 i RFC 9114 §4.1.2, podczas gdy linie pól w HTTP/1.1 je dopuszczają i przycinają.

## Główne cechy

- Tabela tokenów z RFC 9110 jest generowana w czasie kompilacji, skanowanie bajtów kontrolnych w czasie wykonania wybiera najszerszy dostępny poziom SIMD, a walidacja UTF-8 wartości pól jest zintegrowana z tym skanowaniem w ramach jednej iteracji.
- Istnieje tylko jedna kopia tabeli Huffmana, kodera i ograniczonego dekoderu z RFC 7541 Appendix B.
- Liczby prefiksowe z RFC 7541 §5.1 i RFC 9204 §4.1 współdzielą wspólną implementację kodowania i dekodowania.
- Walidacja pól HTTP/2 i skanowanie pseudo-nagłówków obsługuje jednocześnie stronę kliencką i serwerową.
- Kodowanie i dekodowanie base64url bez dopełnienia oraz słowniki `Method` i `StatusCode` są również ujednolicone w tym crate.
- Zależy wyłącznie od `hio_buf`, nie wprowadza żadnych stosów protokołów ani pętli zdarzeń.
- Gramatyka wartości ciasteczek, limit czasu życia oraz komunikaty o błędach są ujednolicone w tym crate i udostępniane do ponownego wykorzystania przez rdzeń RPC oraz warstwę ciasteczek urządzeń.

## Użycie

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

## Interfejs

- Gramatyka: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Liczby prefiksowe: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Słowniki (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudo-nagłówki: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Ciasteczka (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
