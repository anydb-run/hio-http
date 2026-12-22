# hio_http_base

Skupna bajtna slovnica za HTTP/1.1, HTTP/2 in HTTP/3.

Vsi trije protokoli uporabljajo ista imena polj, nadzorne bajte ter tabele in skenerje za Huffmanovo kodiranje. Vse so zbrane tukaj, da se posamezne protokolske plasti ne bi ločeno implementirale in sčasoma divergirale.

Presledki (OWS) na začetku in koncu vrednosti polj so razlika med protokoli: HTTP/2 in HTTP/3 ju v skladu z RFC 9113 §8.2.1 oziroma RFC 9114 §4.1.2 zavračata, vrstice polj v HTTP/1.1 pa ju dopuščata in obrežeta.

## Ključne značilnosti

- Tabela tokenov iz RFC 9110 se generira med kompilacijo, skeniranje nadzornih bajtov pa med izvajanjem izbere najširšo raven SIMD. Preverjanje UTF-8 vrednosti polj se s tem združi v eno samo prehajanje.
- Huffmanova tabela, kodirnik in omejeni dekodirnik iz dodatka B k RFC 7541 obstajajo le v eni kopiji.
- Predponi celih števil iz RFC 7541 §5.1 in RFC 9204 §4.1 se delita ena sama implementacija kodiranja in dekodiranja.
- Preverjanje polj HTTP/2 in skeniranje psevdozaglavlj hkrati služita odjemalcu in strežniku.
- Kodiranje in dekodiranje base64url brez dopolnjevanja ter besednjaka `Method` in `StatusCode` prav tako zagotavlja ta crate.
- Odvisen je samo od `hio_buf` in ne uvaja nobenega protokolnega sklada ali cikla dogodkov.
- Slovnica vrednosti piškotkov, omejitev življenjske dobe in sporočila o napakah jih ta crate zagotavlja enotno, za ponovno uporabo v jedru RPC in plasti piškotkov naprav.

## Uporaba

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

## Vmesniki

- Slovnica: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffmanovo kodiranje: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Predponi celih števil: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Besednjak (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Psevdozaglavlja: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Piškotki (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
