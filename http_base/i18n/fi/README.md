# hio_http_base

HTTP/1.1:n, HTTP/2:n ja HTTP/3:n yhteinen bittitason kielioppi.

Kaikki kolme protokollaa käyttävät samoja kenttänimiä, hallintabittejä sekä Huffman-koodauksen taulukoita ja skanneria. Ne on koottu tähän paikkaan, jotta eri protokollakerrokset eivät kirjoita omia versioitaan, jotka alkaisivat vähitellen erkaantua toisistaan.

Kenttäarvojen alussa ja lopussa olevat tyhjät merkit (OWS) ovat protokollien välinen ero: HTTP/2 ja HTTP/3 torjuvat ne RFC 9113 §8.2.1:n ja RFC 9114 §4.1.2:n mukaisesti, kun taas HTTP/1.1:n kenttärivit sallivat ne ja leikkaavat ne pois.

## Keskeiset ominaisuudet

- RFC 9110:n token-taulukko generoidaan käännösaikana, hallintabittien skannauksessa valitaan ajoaikana mahdollisimman laaja SIMD-taso ja kenttäarvojen UTF-8-tarkistus yhdistetään samaan läpäisyyn.
- RFC 7541:n liitteessä B määritellyt Huffman-taulukko, koodaaja ja rajattu dekooderi ovat kaikki vain yhdessä kappaleessa.
- RFC 7541 §5.1:n ja RFC 9204 §4.1:n etuliiteluvut käyttävät samaa koodaus- ja dekoodauslogiikkaa.
- HTTP/2:n kenttätarkistus ja pseudopääkirjojen skannaus palvelevat sekä asiakasta että palvelinta.
- Myös täydentämätön base64url-koodaus ja -dekoodaus sekä `Method`- ja `StatusCode`-sanastot tarjoaa yhtenäisesti tämä crate.
- Se perustuu ainoastaan `hio_buf`:iin eikä tuo mukaan lainkaan protokollakasoa tai tapahtumakiertoa.
- Evästeiden arvojen kielioppi, enimmäiskesto ja virheilmoitukset tarjoaa yhtenäisesti tämä crate, jotta RPC-ydin ja laitteiden evästekerrokset voivat käyttää niitä uudelleen.

## Käyttö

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

## Rajapinnat

- Kielioppi: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Etuliiteluvut: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Sanasto (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudopääkirjat: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Evästeet (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
