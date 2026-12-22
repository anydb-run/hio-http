# hio_http_base

Общая байтовая грамматика для HTTP/1.1, HTTP/2 и HTTP/3.

Все три протокола используют общие имена полей, управляющие байты, а также таблицы и сканеры для кодирования Хаффмана. Они собраны здесь, чтобы избежать постепенного расхождения при независимой реализации на каждом уровне протокола.

Пробельные символы (OWS) в начале и конце значений полей — точка расхождения между протоколами: HTTP/2 и HTTP/3 отклоняют их согласно RFC 9113 §8.2.1 и RFC 9114 §4.1.2, тогда как в строках полей HTTP/1.1 они допускаются и обрезаются.

## Основные особенности

- Таблица токенов из RFC 9110 генерируется на этапе компиляции; сканирование управляющих байтов во время выполнения выбирает наиболее широкий уровень SIMD, а проверка UTF-8 для значений полей объединена с ним в один проход.
- Таблица Хаффмана, кодировщик и декодер с ограничением из приложения B к RFC 7541 существуют в единственном экземпляре.
- Префиксные целые числа из RFC 7541 §5.1 и RFC 9204 §4.1 используют единый кодировщик и декодер.
- Проверка полей HTTP/2 и сканирование псевдо-заголовков одновременно обслуживают клиент и сервер.
- Кодирование и декодирование base64url без дополнения, а также словари `Method` и `StatusCode` также предоставляются этим crate в едином виде.
- Зависит только от `hio_buf`, не подключая сетевых стеков или циклов событий.
- Грамматика для значений Cookie, ограничение срока жизни и тексты ошибок предоставляются этим crate в едином виде для повторного использования ядром RPC и уровнем Cookie на устройствах.

## Использование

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

- Грамматика: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Хаффман: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Префиксные целые числа: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Словари (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Псевдо-заголовки: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
