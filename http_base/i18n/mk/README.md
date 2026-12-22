# hio_http_base

Бајт-ниво синтакса заедничка за HTTP/1.1, HTTP/2 и HTTP/3.

Трите протоколи заеднички ги користат имињата на полињата, контролните бајтови, табелите и скенерот за Huffman-кодирање; сето е собрано овде за да се избегне постепено разидување откако секој слој би го имплементирал одделно.

Разликата меѓу протоколите е во празните знаци на почетокот и крајот на вредностите на полињата (OWS): HTTP/2 и HTTP/3 ги одбиваат според RFC 9113 §8.2.1 и RFC 9114 §4.1.2, додека редовите со полиња во HTTP/1.1 ги дозволуваат и ги отстрануваат.

## Основни карактеристики

- Табелата за токени од RFC 9110 се генерира при компајлирање, скенирањето на контролните бајтови при извршување го избира најширокиот SIMD-ниво, а проверката на UTF-8 за вредностите на полињата се спојува со него во едно единствено минување.
- Од RFC 7541 Appendix B постои само една Huffman-табела, еден енкодер и еден декодер со ограничена должина.
- Префиксните цели броеви од RFC 7541 §5.1 и RFC 9204 §4.1 користат единствена имплементација за кодирање и декодирање.
- Проверката на полињата во HTTP/2 и скенирањето на псевдо-заглавјата им служат истовремено и на клиентот и на серверот.
- Кодирањето и декодирањето на base64url без дополнување, како и речниците `Method` и `StatusCode`, исто така се обезбедуваат единствено од овој crate.
- Се потпира само на `hio_buf`, без воведување каква било протоколна стека или циклус на настани.
- Синтаксата за вредностите на колачињата, горната граница на нивниот рок и пораките за грешки се обезбедуваат единствено од овој crate и можат да се користат повторно од јадрото на RPC и од слојот за колачиња на уредот.

## Употреба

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

## Интерфејси

- Синтакса: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Префиксни цели броеви: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Речници (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Псевдо-заглавја: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Колачиња (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
