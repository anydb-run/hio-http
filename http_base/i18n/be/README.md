# hio_http_base

HTTP/1.1, HTTP/2 і HTTP/3 — агульная байтавая граматыка.

Тры пратаколы выкарыстоўваюць агульныя назвы палёў, кантрольныя байты і табліцы і сканер кодавання Хафмана; усё змешчана тут, каб не дапусціць расходжання паміж узроўнямі пратаколаў.

Прабелы (OWS) на пачатку і ў канцы значэнняў палёў — асноўнае адрозненне паміж пратаколамі: HTTP/2 і HTTP/3 адхіляюць іх паводле RFC 9113 §8.2.1 і RFC 9114 §4.1.2, а радкі палёў HTTP/1.1 дазваляюць іх і абразоўваюць.

## Асноўныя асаблівасці

- Табліца токенаў з RFC 9110 генеруецца на этапе кампіляцыі, пры сканаванні кантрольных байтоў падчас выканання выбіраецца найшырэйшы ўзровень SIMD, а праверка UTF-8 значэнняў палёў аб'ядноўваецца з ім у адзін праход.
- Табліца Хафмана з RFC 7541 Appendix B, кодэры і дэкодэр з абмежаваннем маюць па адным агульным асобніку.
- Прыэфісныя цэлыя лікі з RFC 7541 §5.1 і RFC 9204 §4.1 выкарыстоўваюць адзін агульны кодэр і дэкодэр.
- Праверка палёў HTTP/2 і сканаванне псеўдазагалоўкаў адначасова служаць і кліенту, і серверу.
- Кадзіраванне і дэкадзіраванне base64url без запаўнення, а таксама слоўнікі `Method` і `StatusCode` аднастайна прадастаўляюцца гэтым crate.
- Залежыць толькі ад `hio_buf`, не ўводзіць ніякіх сеткавых стэкаў або цыклаў падзей.
- Граматыка значэнняў cookie, верхняя мяжа тэрміну і тэксты памылак аднастайна прадастаўляюцца гэтым crate для паўторнага выкарыстання ядром RPC і ўзроўнем cookie прылад.

## Выкарыстанне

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

## Інтэрфейсы

- Граматыка: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Хафман: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Прыэфісныя цэлыя лікі: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Слоўнікі (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Псеўдазагалоўкі: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
