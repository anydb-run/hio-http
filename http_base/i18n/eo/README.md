# hio_http_base

Komuna bajtnivela gramatiko por HTTP/1.1, HTTP/2 kaj HTTP/3.

La tri protokoloj komumas tabelojn kaj skanilojn por kampnomoj, kontrolbajtoj kaj Huffman-kodado; ili koncentriĝas ĉi tie, por eviti, ke ĉiu protokola tavolo skribu propran kopion kaj iom post iom diverĝu.

La blankaj signoj ĉe la komenco kaj fino de kampvaloroj (OWS) estas la fonto de protokoldiferencoj: HTTP/2 kaj HTTP/3 rifuzas ilin laŭ RFC 9113 §8.2.1 kaj RFC 9114 §4.1.2, dum la kampvicoj de HTTP/1.1 permesas kaj tondas ilin.

## Ĉefaj trajtoj

- La tokena tabelo de RFC 9110 estas generata dum kompilado; la skanado de kontrolbajtoj elektas dum funkciado la plej larĝan SIMD-nivelon, kaj la UTF-8-kontrolo de kampvaloroj estas kunfandita kun ĝi en unu sama trapaso.
- La Huffman-tabelo, kodilo kaj malkodilo kun limo de Apendico B de RFC 7541 ekzistas je po unu kopio.
- La antaŭfixaj entjeroj de RFC 7541 §5.1 kaj RFC 9204 §4.1 komumas unu kodan kaj malkodan sistemon.
- La kontrolado de kampoj de HTTP/2 kaj la skanado de pseudokapoj samtempe servas al la kliento kaj al la servilo.
- La senpleniga base64url-kodado kaj -malkodado, kiel ankaŭ la vortaroj `Method`/`StatusCode`, estas unue provizataj de ĉi tiu crate.
- Ĝi dependas nur de `hio_buf` kaj ne enkondukas iun protokolan stakon aŭ eventociklon.
- La gramatiko de kukaj valoroj, la maksimuma daŭro kaj la erarmesaĝoj estas unue provizataj de ĉi tiu crate por repuzo fare de la RPC-kerno kaj la kuk-tavolo de aparatoj.

## Uzo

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

## Interfacoj

- Gramatiko: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Antaŭfixaj entjeroj: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Vortaro (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudokapoj: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Kukoj (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
