# hio_http_base

Grammaire au niveau des octets partagée par HTTP/1.1, HTTP/2 et HTTP/3.

Les trois protocoles partagent les mêmes noms de champ, les mêmes octets de contrôle ainsi que les tables et le scanner de codage Huffman. Tout est centralisé ici afin d'éviter que chaque couche de protocole n'écrive sa propre copie, conduisant progressivement à des divergences.

Les espaces blancs en début et en fin de valeur de champ (OWS) constituent une différence entre les protocoles : HTTP/2 et HTTP/3 les rejettent conformément à RFC 9113 §8.2.1 et RFC 9114 §4.1.2, tandis que les lignes de champ d'HTTP/1.1 les tolèrent et les tronquent.

## Caractéristiques principales

- La table des tokens définie dans RFC 9110 est générée à la compilation ; le scan des octets de contrôle sélectionne au moment de l'exécution le niveau SIMD le plus large, et la vérification UTF-8 des valeurs de champ est fusionnée avec ce processus en une seule passe.
- La table Huffman, l'encodeur et le décodeur à limite supérieure de l'annexe B de RFC 7541 n'existent qu'en une seule copie.
- Les entiers préfixés de RFC 7541 §5.1 et de RFC 9204 §4.1 partagent la même implémentation d'encodage/décodage.
- La validation des champs HTTP/2 et le scan des pseudo-entêtes servent simultanément le client et le serveur.
- Le codage/décodage base64url sans rembourdissage ainsi que les vocabulaires `Method`/`StatusCode` sont également fournis de manière unifiée par ce crate.
- Né dépend que de `hio_buf`, sans introduire de pile de protocole ni de boucle d'événements.
- La grammaire des valeurs de cookie, la limite de durée de vie et les messages d'erreur sont fournis de manière unifiée par ce crate, pour réutilisation par le noyau RPC et la couche cookie des périphériques.

## Utilisation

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

## Interfaces

- Grammaire : `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman : `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Entiers préfixés : `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`) : `encoded_len`, `encode`, `decode`, `decode_exact`.
- Vocabulaires (`vocab`) : `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudo-entêtes : `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`) : `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
