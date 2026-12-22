# hio_http_base

Zajednička bajtna gramatika za HTTP/1.1, HTTP/2 i HTTP/3.

Sva tri protokola dijele imena polja, kontrolne bajtove te tablice i skener za Huffmanovo kodiranje; sve je centralizirano ovdje kako bi se spriječilo da svaki sloj protokola zasebno implementira i s vremenom počne odstupati.

Razlike među protokolima nalaze se u prazninama (OWS) na početku i kraju vrijednosti polja: HTTP/2 i HTTP/3 odbijaju ih prema RFC 9113 §8.2.1 i RFC 9114 §4.1.2, dok HTTP/1.1 dopušta praznine u redovima polja te ih odsijeca.

## Ključne značajke

- Tablica tokena iz RFC 9110 generira se u vrijeme kompilacije, skener kontrolnih bajtova u vrijeme izvršavanja odabire najširu dostupnu SIMD razinu, a provjera UTF-8 vrijednosti polja spojena je s tim u jednu prolaznu operaciju.
- Postoje samo po jedna Huffmanova tablica, kodiratelj i dekodiratelj s gornjom granicom iz dodatka B standarda RFC 7541.
- Za prefiksne cijele brojeve iz RFC 7541 §5.1 i RFC 9204 §4.1 koristi se zajednički sustav kodiranja i dekodiranja.
- Provjera polja i skeniranje pseudozaglavlja u HTTP/2 istodobno služe klijentu i poslužitelju.
- Ovaj crate također objedinjeno pruža kodiranje i dekodiranje base64url bez upotpunjavanja te rječnike `Method` i `StatusCode`.
- Ovisi samo o `hio_buf` i ne uvodi nijedan mrežni stek ni ciklus događaja.
- Ovaj crate objedinjeno pruža gramatiku za vrijednosti kolačića, gornju granicu trajanja i poruke o pogreškama, koje mogu ponovno koristiti jezgra RPC-a i sloj za kolačiće na uređajima.

## Korištenje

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

## Sučelja

- Gramatika: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffmanovo kodiranje: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Prefiksni cijeli brojevi: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Rječnici (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudozaglavlja: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Kolačići (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
