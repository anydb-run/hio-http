# hio_http_base

Gramática em nível de bytes compartilhada por HTTP/1.1, HTTP/2 e HTTP/3.

Os três protocolos compartilham nomes de campos, bytes de controle e as tabelas e o scanner de codificação Huffman, centralizados aqui para evitar que cada camada de protocolo implemente sua própria cópia e acabem divergindo gradualmente.

Os espaços em branco nas extremidades dos valores de campo (OWS) são onde os protocolos diferem: HTTP/2 e HTTP/3 os rejeitam, conforme RFC 9113 §8.2.1 e RFC 9114 §4.1.2, enquanto as linhas de campo do HTTP/1.1 os permitem e os removem.

## Principais características

- A tabela de tokens do RFC 9110 é gerada em tempo de compilação; a varredura de bytes de controle seleciona, em tempo de execução, o nível SIMD mais amplo; e a verificação de UTF-8 dos valores de campo é integrada a essa mesma passagem.
- A tabela Huffman, o codificador e o decodificador com limite máximo do Apêndice B do RFC 7541 existem em apenas uma cópia cada.
- Os inteiros com prefixo do RFC 7541 §5.1 e do RFC 9204 §4.1 compartilham um único codificador e decodificador.
- A verificação de campos e a varredura de pseudo-cabeçalhos do HTTP/2 atendem simultaneamente cliente e servidor.
- A codificação e decodificação base64url sem preenchimento, bem como os vocabulários `Method`/`StatusCode`, também são fornecidos de forma unificada por este crate.
- Depende apenas de `hio_buf`, sem introduzir nenhuma pilha de protocolos ou loop de eventos.
- A gramática de valores de cookie, o limite máximo de vida útil e as mensagens de erro são fornecidos de forma unificada por este crate para reutilização pelo núcleo de RPC e pela camada de cookies do dispositivo.

## Uso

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

- Gramática: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Inteiros com prefixo: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Vocabulário (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudo-cabeçalhos: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookies (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
