# hio_http_base

Byteorientierte Grammatik, die von HTTP/1.1, HTTP/2 und HTTP/3 gemeinsam genutzt wird.

Die drei Protokolle teilen sich Feldnamen, Steuerbytes sowie Tabellen und Scanner für die Huffman-Kodierung. Sie sind hier zentralisiert, damit die einzelnen Protokollschichten nicht jeweils eine eigene Implementierung schreiben, die sich im Laufe der Zeit auseinander entwickelt.

Die umgebenden Leerzeichen (OWS) am Anfang und Ende von Feldwerten sind ein protokollspezifischer Unterschied: HTTP/2 und HTTP/3 lehnen sie gemäß RFC 9113 §8.2.1 bzw. RFC 9114 §4.1.2 ab, während Feldzeilen in HTTP/1.1 solche Leerzeichen zulassen und anschließend wegschneiden.

## Kerneigenschaften

- Die Token-Tabelle aus RFC 9110 wird zur Kompilierzeit generiert. Das Scannen der Steuerbytes wählt zur Laufzeit die breiteste verfügbare SIMD-Ebene. Die UTF-8-Prüfung von Feldwerten wird in dieselbe Durchlaufoperation integriert.
- Für die Huffman-Tabelle, den Encoder und den Obergrenzen unterworfenen Decoder aus RFC 7541 Appendix B existiert jeweils nur eine Instanz.
- Die Präfix-Ganzzahlen aus RFC 7541 §5.1 und RFC 9204 §4.1 nutzen eine gemeinsame Kodierungs- und Dekodierungsroutine.
- Die Feldprüfung und das Scannen von Pseudo-Headern in HTTP/2 bedienen sowohl den Client als auch den Server.
- Die paddingfreie Base64url-Kodierung und -Dekodierung sowie die Vokabulare `Method`/`StatusCode` werden ebenfalls zentral von diesem Crate bereitgestellt.
- Einzige Abhängigkeit ist `hio_buf`; es werden weder ein Protokollstack noch eine Event-Loop eingeführt.
- Die Grammatik für Cookie-Werte, die Obergrenze für die Gültigkeitsdauer sowie die Fehlermeldungen werden zentral von diesem Crate bereitgestellt und können vom RPC-Kern sowie der Cookie-Schicht der Geräte wiederverwendet werden.

## Verwendung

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

## Schnittstellen

- Grammatik: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Präfix-Ganzzahlen: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Vokabulare (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudo-Header: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
