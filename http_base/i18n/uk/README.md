# hio_http_base

Спільна байтова граматика для HTTP/1.1, HTTP/2 і HTTP/3.

Усі три протоколи використовують спільні імена полів, контрольні байти, а також таблиці й сканер Huffman-кодування. Усе це зосереджено тут, щоб кожен рівень протоколу не писав власну версію й поступово не розгалужувався.

Пробіли на початку й наприкінці значень полів (OWS) є джерелом відмінностей між протоколами: HTTP/2 і HTTP/3 відхиляють їх відповідно до RFC 9113 §8.2.1 і RFC 9114 §4.1.2, тоді як рядки полів у HTTP/1.1 допускають такі пробіли й обрізають їх.

## Основні особливості

- Таблиця токенів RFC 9110 генерується на етапі компіляції, сканування контрольних байтів під час виконання вибирає найширший доступний рівень SIMD, а перевірка UTF-8 для значень полів об'єднана з ним в одне проходження.
- Таблиця Huffman, кодер і декодер із обмеженим розміром з додатка B до RFC 7541 існують лише в одному екземплярі.
- Префіксні цілі числа з RFC 7541 §5.1 і RFC 9204 §4.1 використовують спільний кодер і декодер.
- Перевірка полів HTTP/2 і сканування псевдозаголовків одночасно обслуговують і клієнта, і сервер.
- Кодування й декодування base64url без доповнення, а також словники `Method`/`StatusCode` також уніфіковано надано цим crate.
- Залежить лише від `hio_buf` і не підключає жодного стека протоколів чи циклу подій.
- Граматика значень cookie, обмеження їхнього терміну дії та повідомлення про помилки уніфіковано надано цим crate для повторного використання ядром RPC і рівнем cookie пристроїв.

## Використання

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

## Інтерфейси

- Граматика: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Префіксні цілі числа: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Словники (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Псевдозаголовки: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
