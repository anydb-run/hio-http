# hio_http_base

Grammatica a livello di byte condivisa da HTTP/1.1, HTTP/2 e HTTP/3.

I tre protocolli condividono i nomi dei campi, i byte di controllo, la tabella di codifica Huffman e lo scanner; tutto è concentrato qui per evitare che ogni livello di protocollo ne scriva una propria copia e diverga gradualmente.

Lo spazio bianco (OWS) all'inizio e alla fine dei valori dei campi è il punto di differenza tra i protocolli: HTTP/2 e HTTP/3 lo rifiutano secondo RFC 9113 §8.2.1 e RFC 9114 §4.1.2, mentre le righe di campo di HTTP/1.1 lo consentono e lo ritagliano.

## Caratteristiche principali

- La tabella dei token di RFC 9110 viene generata in fase di compilazione; lo scanner dei byte di controllo seleziona al runtime il livello SIMD più ampio e la convalida UTF-8 dei valori dei campi è fusa nello stesso passaggio.
- Esiste una sola istanza della tabella Huffman, del codificatore e del decodificatore con limite massimo previsti da RFC 7541 Appendix B.
- Gli interi con prefisso di RFC 7541 §5.1 e RFC 9204 §4.1 condividono un'unica implementazione di codifica/decodifica.
- La convalida dei campi HTTP/2 e la scansione dei pseudo-header servono contemporaneamente sia il client che il server.
- La codifica/decodifica base64url senza padding e i vocabolari `Method`/`StatusCode` sono anch'essi forniti in modo unificato da questo crate.
- Dipende esclusivamente da `hio_buf`, senza introdurre alcuna pila di protocolli o event loop.
- La grammatica dei valori dei cookie, il limite massimo di durata e i messaggi di errore sono forniti in modo unificato da questo crate, per essere riutilizzati dal nucleo RPC e dal livello cookie dei dispositivi.

## Utilizzo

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

## Interfacce

- Grammatica: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Interi con prefisso: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Vocabolari (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudo-header: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
