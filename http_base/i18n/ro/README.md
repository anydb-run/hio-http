# hio_http_base

Gramatica la nivel de octeți partajată de HTTP/1.1, HTTP/2 și HTTP/3.

Cele trei protocoale partajează numele de câmpuri, octeții de control, tabelele de codificare Huffman și scanerele; acestea sunt centralizate aici pentru a evita ca fiecare strat de protocol să le implementeze separat și să divergă treptat.

Diferența de protocol constă în spațiile albe (OWS) de la începutul și sfârșitul valorilor de câmp: HTTP/2 și HTTP/3 le resping conform RFC 9113 §8.2.1 și RFC 9114 §4.1.2, în timp ce liniile de câmp din HTTP/1.1 le permit și le taie.

## Caracteristici principale

- Tabelul de tokenuri din RFC 9110 este generat la compilare; scanarea octeților de control selectează la rulare cel mai larg nivel SIMD, iar validarea UTF-8 a valorilor de câmp este fuzionată cu aceasta într-o singură parcurgere.
- Tabelele Huffman, codificatorul și decodificatorul cu limită superioară din Apendicele B al RFC 7541 există în câte o singură instanță.
- Integerii cu prefix din RFC 7541 §5.1 și RFC 9204 §4.1 partajează un singur modul de codificare/decodificare.
- Validarea câmpurilor HTTP/2 și scanarea pseudo-antetelor servesc simultan atât clientul, cât și serverul.
- Codificarea/decodificarea base64url fără padding și vocabularele `Method`/`StatusCode` sunt, de asemenea, furnizate unitar de acest crate.
- Depinde exclusiv de `hio_buf`, fără a introduce niciun stack de protocoale sau buclă de evenimente.
- Gramatica valorilor de Cookie, limita de viață și mesajele de eroare sunt furnizate unitar de acest crate, pentru a fi refolosite de nucleul RPC și de stratul de cookie-uri al dispozitivelor.

## Utilizare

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

## Interfețe

- Gramatică: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Integeri cu prefix: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Vocabular (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudo-antete: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
