# hio_http_base

HTTP/1.1, HTTP/2 un HTTP/3 kopīgā baišu līmeņa gramatika.

Visi trīs protokoli koplieto lauku nosaukumus, vadības baitus un Huffman kodējuma tabulas un skenerus, kas ir apkopoti šeit, lai izvairītos no tā, ka katrs protokola slānis izveido savu versiju, kas laika gaitā varētu sākt atšķirties.

Lauku vērtību sākumā un beigās esošās tukšās vietas (OWS) ir protokolu atšķirības vieta: HTTP/2 un HTTP/3 tos noraida saskaņā ar RFC 9113 §8.2.1 un RFC 9114 §4.1.2, savukārt HTTP/1.1 lauku rindās tās ir pieļaujamas un tiek apgrieztas.

## Galvenās iezīmes

- RFC 9110 tokenu tabula tiek ģenerēta kompilācijas laikā, vadības baitu skenēšana izpildlaikā izvēlas platāko pieejamo SIMD līmeni, bet lauku vērtību UTF-8 validācija tiek apvienota ar to tajā pašā pārskatā.
- RFC 7541 B pielikumā aprakstītā Huffman tabula, kodētājs un dekodētājs ar ierobežotu dziļumu pastāv tikai vienā eksemplārā.
- RFC 7541 §5.1 un RFC 9204 §4.1 prefiksa veselo skaitļu kodēšanai un dekodēšanai tiek izmantots viens un tas pats modulis.
- HTTP/2 lauku validācija un pseidogalvīšu skenēšana vienlaikus apkalpo gan klientu, gan serveri.
- Šis crate vienoti nodrošina arī base64url kodēšanu un dekodēšanu bez papildinājuma, kā arī `Method`/`StatusCode` vārdnīcas.
- Atkarīgs tikai no `hio_buf`, neiekļauj nekādu protokolu kaudzi vai notikumu cilpu.
- Sīkfailu vērtību gramatiku, derīguma termiņa ierobežojumus un kļūdu aprakstus šis crate vienoti nodrošina, lai tos varētu atkārtoti izmantot RPC kodols un ierīču sīkfailu slānis.

## Lietošana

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

## Interfeiss

- Gramatika: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Prefiksa veseli skaitļi: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Vārdnīcas (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseidogalvītes: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Sīkfaili (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
