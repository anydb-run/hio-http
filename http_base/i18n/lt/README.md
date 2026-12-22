# hio_http_base

Baitų lygio gramatika, bendra HTTP/1.1, HTTP/2 ir HTTP/3.

Visos trys protokolų versijos bendriai naudoja laukų pavadinimus, valdymo bajtus, Huffman kodavimo lenteles ir skenerį, suskeltus čia vienoje vietoje, kad kiekvienas protokolo sluoksnis, parašęs atskirą implementaciją, neatsiskirtų palaipsniui.

Laukų reikšmių pradžioje ir pabaigoje esantys baltiškumai (OWS) – tai protokolo skirtumas: HTTP/2 ir HTTP/3, remdamiesi RFC 9113 §8.2.1 ir RFC 9114 §4.1.2, juos atmeta, o HTTP/1.1 lauko eilutėse jie leidžiami ir nukerpami.

## Pagrindinės savybės

- RFC 9110 žetonų lentelė generuojama kompiliacijos metu, valdymo bajtų skeneris paleidimo metu parinkia pločiausią SIMD lygį, o laukų reikšmių UTF-8 patikra su šiuo skeneriu sujungiama į vieną prasklaidymą.
- RFC 7541 B priedo Huffman lentelė, koduoklis ir riboto dydžio dekoduoklis egzistuoja tik po vieną.
- RFC 7541 §5.1 ir RFC 9204 §4.1 prefiksiniai sveikieji skaičiai bendriai naudoja vieną kodavimo ir dekodavimo mechanizmą.
- HTTP/2 laukų patikra ir pseudoantraščių skeneris vienu metu aptarnauja ir klientą, ir serverį.
- Neprisegtas base64url kodavimas ir dekodavimas bei `Method`/`StatusCode` žodynas taip pat vieningai teikiami šio modulių.
- Priklauso tik nuo `hio_buf` ir neįvedžia jokių protokolo krūvų ar įvykių ciklų.
- Slapukų reikšmių gramatika, galiojimo trukmės riba ir klaidų pranešimai vieningai teikiami šio modulių, juos galima pakartotinai naudoti RPC branduolyje ir įrenginių slapukų sluoksnyje.

## Naudojimas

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

## Sąsajos

- Gramatika: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Prefiksiniai sveikieji skaičiai: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Žodynas (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudoantraštės: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Slapukai (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
