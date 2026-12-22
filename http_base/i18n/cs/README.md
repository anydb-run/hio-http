# hio_http_base

Bytová gramatika společná pro HTTP/1.1, HTTP/2 a HTTP/3.

Všechny tři protokoly sdílejí názvy polí, řídicí bajty, tabulky Huffmanova kódování a skener; jsou soustředěny zde, aby se jednotlivé vrstvy protokolů nerozcházely tím, že by každá psala vlastní implementaci.

Mezery na začátku a konci hodnot polí (OWS) představují rozdíl mezi protokoly: HTTP/2 a HTTP/3 je podle RFC 9113 §8.2.1 a RFC 9114 §4.1.2 odmítají, zatímco řádky polí v HTTP/1.1 je povolují a ořezávají.

## Klíčové vlastnosti

- Tabulka tokenů z RFC 9110 se generuje v čase kompilace, skener řídicích bajtů si v čase běhu zvolí nejširší úroveň SIMD a ověřování UTF-8 hodnot polí se s ním sloučí do jediného průchodu.
- Tabulka Huffmanova kódování z Dodatku B k RFC 7541, kodér i dekodér s horní hranicí délky existují pouze jednou.
- Prefixová celá čísla z RFC 7541 §5.1 a RFC 9204 §4.1 sdílejí jednu implementaci kódování a dekódování.
- Ověřování polí HTTP/2 a skenování pseudohlavic současně slouží klientovi i serveru.
- Kódování a dekódování base64url bez plnění i slovníky `Method`/`StatusCode` rovněž jednotně poskytuje tento crate.
- Závisí pouze na `hio_buf`, nezavádí žádný protokolový stack ani event loop.
- Gramatiku hodnot cookie, horní mez trvanlivosti a chybové zprávy jednotně poskytuje tento crate, takže je mohou znovu použít jádro RPC i vrstva cookie zařízení.

## Použití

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

## Rozhraní

- Gramatika: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Prefixová celá čísla: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Slovník (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudohlavice: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
