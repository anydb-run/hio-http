# hio_http_base

HTTP/1.1, HTTP/2 және HTTP/3-ке ортақ байттық деңгейдегі синтаксис.

Үш протокол да өріс атауларын, басқару байттарын және Huffman кодтау кестелері мен сканерлерін ортақ пайдаланады; олар осында шоғырландырылған, сондықтан әр протокол қабаты оларды жеке-жеке жазып, біртіндеп бөлініп кетпесін.

Өріс мәнінің басы мен соңындағы бос орындар (OWS) — протоколдар арасындағы айырмашылық: HTTP/2 мен HTTP/3 оларды RFC 9113 §8.2.1, RFC 9114 §4.1.2 бойынша қабылдамайды, ал HTTP/1.1 өріс жолдарында оларға жол беріліп, кесіліп тасталады.

## Негізгі ерекшеліктер

- RFC 9110 token кестесі компиляция кезінде жасалады, басқару байттарын сканерлеу кезінде ең кең SIMD деңгейі таңдалады, ал өріс мәнінің UTF-8 тексерісі осы бір өтумен біріктіріледі.
- RFC 7541 Appendix B Huffman кестесі, кодтауыш және шекті декодердің әрқайсысының тек бір нұсқасы бар.
- RFC 7541 §5.1 және RFC 9204 §4.1 префикстік бүтін сандары үшін бір кодтау/декодтау ұсынылады.
- HTTP/2 өрістерін тексеру мен псевдо-бас бөлікті сканерлеу клиентке де, серверге де қызмет көрсетеді.
- Толтырусыз base64url кодтауы мен декодтауы, сондай-ақ `Method`/`StatusCode` сөздіктерін де осы crate бірыңғай түрде ұсынады.
- Тек `hio_buf`-ке тәуелді, ешқандай протокол стегін немесе оқиғалар циклін енгізбейді.
- Cookie мәні синтаксисі, жарамдылық мерзімінің шегі және қателер туралы мәтіндер осы crate арқылы бірыңғай ұсынылып, RPC ядросы мен құрылғы cookie қабатында қайта пайдаланылады.

## Пайдалану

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

## Интерфейс

- Синтаксис: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Префикстік бүтін сандар: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Сөздік (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Псевдо-бас бөлік: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
