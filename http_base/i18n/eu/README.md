# hio_http_base

HTTP/1.1, HTTP/2 eta HTTP/3 protokoloek partekatutako byte-mailako gramatika.

Protokolo hiruek partekatzen dute atal-izenak, kontrol-byteak, Huffman kodetza-taulak eta eskaneatzaileak; denak hemen biltzen dira, protokolo-geruza bakoitzak bere kopia bat idatzi eta pixkanaka desberdindu ez daitezen.

Atal-balioen hasierako eta amaierako espazio hutsak (OWS) dira protokoloen arteko desberdintasuna: HTTP/2k eta HTTP/3k baztertzen dituzte, RFC 9113 §8.2.1 eta RFC 9114 §4.1.2 araberako; HTTP/1.1ek, berriz, atal-lerroetan onartzen ditu eta moztu egiten ditu.

## Ezaugarri nagusiak

- RFC 9110eko token-taula konpilazioan sortzen da; kontrol-byteen eskaneak, exekuzioan, SIMD maila zabalena aukeratzen du; eta atal-balioen UTF-8 egiaztapena ibilaldi berean integratzen da.
- RFC 7541eko B eranskineko Huffman taula, kodetzailea eta muga duen deskodetzailea kopia bakarra dira.
- RFC 7541 §5.1 eta RFC 9204 §4.1eko prefixo-oskiak kodetze- eta deskodetze-sistema bera partekatzen dute.
- HTTP/2ko atalen egiaztapenak eta pseudo-atalen eskaneak bezeroari eta zerbitzariari zerbitzu bera ematen diete.
- Padairik gabeko base64url kodetzea eta deskodetzea, baita `Method`/`StatusCode` hiztegiak ere, crate honek ematen ditu modu bateratuan.
- Bakarrik `hio_buf` menpek du; ez du protokolo-stackik edo gertaera-ziklorik sartzen.
- Cookie-balioen gramatika, iraungitze-muga eta errore-mezuak crate honek ematen ditu modu bateratuan, RPC nukleoak eta gailuen cookie-geruzak berrerabil ditzaten.

## Erabilera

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

## Interfazeak

- Gramatika: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Prefixo-oskiak: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Hiztegia (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudo-atalak: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
