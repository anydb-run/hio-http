# hio_http_base

Грамматикаи байтии муштараки HTTP/1.1, HTTP/2 ва HTTP/3.

Се протокол номҳои майдонҳо, байтҳои идоракунӣ ва ҷадвалҳо ва сканерҳои рамзгузории Huffman-ро муштаракам доранд; ҳамаи онҳо дар ин ҷо ҷамъ оварда шудаанд, то пас аз навиштани алоҳидаи ҳар як қабати протокол тадриҷан аз ҳам ҷудо нашаванд.

Фосилаҳои пешу паси қимати майдон (OWS) ҷои фарқи байни протоколҳост: HTTP/2 ва HTTP/3 тибқи RFC 9113 §8.2.1 ва RFC 9114 §4.1.2 онҳоро рад мекунанд, сатрҳои майдон дар HTTP/1.1 иҷозат дода шуда, тоза карда мешаванд.

## Хусусиятҳои асосӣ

- Ҷадвали token-ҳои RFC 9110 дар давраи компилятсия тавлид мешавад; ҳангоми иҷро сканери байтҳои идоракунӣ васеътарин сатҳи SIMD-ро интихоб мекунад; санҷиши UTF-8-и қиматҳои майдон бо он дар як гузариш муттаҳид карда мешавад.
- Ҷадвали Huffman, рамзгузор ва рамзкушои дорои ҳадди боло аз RFC 7541 Appendix B ҳар кадом танҳо як нусха доранд.
- Рақамҳои пешгузорида аз RFC 7541 §5.1 ва RFC 9204 §4.1 як рамзгузорӣ ва рамзкушоии муштаракаро истифода мебаранд.
- Санҷиши майдонҳои HTTP/2 ва сканеркунии сарлавҳаҳои дурӯғӣ ҳамзамон ба муштарӣ ва сервер хизмат мерасонанд.
- Рамзгузорӣ ва рамзкушоии base64url бе пуркунӣ, инчунин луғатҳои `Method` ва `StatusCode` низ аз ҷониби ҳамин crate якҷоя пешниҳод мешаванд.
- Танҳо ба `hio_buf` такя мекунад ва ҳеҷ гуна тӯри протоколӣ ё ҳалқаи ҳодисаро ворид намекунад.
- Грамматикаи қиматҳои Cookie, ҳадди болои муҳлат ва матни хатоҳо аз ҷониби ҳамин crate якҷоя пешниҳод шуда, барои истифодаи такрорӣ дар меҳвари RPC ва қабати Cookie-и дастгоҳҳо пешбинӣ шудаанд.

## Истифода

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

## Интерфейсҳо

- Грамматика: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Рақамҳои пешгузорида: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Луғатҳо (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Сарлавҳаҳои дурӯғӣ: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
