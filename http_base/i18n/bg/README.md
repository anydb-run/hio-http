# hio_http_base

Байтова граматика, обща за HTTP/1.1, HTTP/2 и HTTP/3.

Трите протокола споделят имена на полета, управляващи байтове, таблици и скенери за Huffman кодироване. Всички са съсредоточени тук, за да се избегне всяка протоколна прослойка да напише собствено копие и постъпено да се разминава.

Белин знак в началото и края на стойностите на полетата (OWS) е мястото, където протоколите се различават: HTTP/2 и HTTP/3 го отхвърлят съгласно RFC 9113 §8.2.1 и RFC 9114 §4.1.2, а редовете с полета в HTTP/1.1 го допускат и отсичат.

## Основни характеристики

- Таблицата с токени от RFC 9110 се генерира по време на компилиране, сканирането на управляващите байтове избира най-широкото SIMD ниво по време на изпълнение, а проверката на UTF-8 за стойностите на полетата се обединява с него в едно и също преминаване.
- Таблицата на Huffman, кодираторът и декодерът с горна граница от RFC 7541 Appendix B съществуват по точно едно копие.
- Префиксните цели числа от RFC 7541 §5.1 и RFC 9204 §4.1 споделят един и същ кодиратор и декодер.
- Проверката на полетата в HTTP/2 и сканирането на псевдоголовите обслужват едновременно клиента и сървъра.
- Кодирането и декодирането на base64url без запълване и речниците `Method`/`StatusCode` също се предоставят централизирано от този crate.
- Зависи единствено от `hio_buf` и не включва никакъв протоколен стек или цикъл на събитията.
- Граматиката за стойностите на бисквитките, горната граница на срока им и текстът на съобщенията за грешки се предоставят централизирано от този crate за повторно използване от ядрото на RPC и слоя за бисквитки на устройството.

## Използване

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

- Граматика: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Префиксни цели числа: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Лексикон (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Псевдозаглавия: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Бисквитки (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
