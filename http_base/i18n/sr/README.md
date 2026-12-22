# hio_http_base

HTTP/1.1, HTTP/2 и HTTP/3 деле заједничку бајтовску граматику.

Сва три протокола деле имена поља, контролне бајтове, Хафманове табеле и скенер; све је окупљено овде како би се избегло да сваки слој протокола напише сопствену верзију и временом се разиђе.

Разлика између протокола огледа се у празним знацима на почетку и крају вредности поља (OWS): HTTP/2 и HTTP/3 их одбацују према RFC 9113 §8.2.1 и RFC 9114 §4.1.2, док редови поља у HTTP/1.1 их дозвољавају и уклањају.

## Основне карактеристике

- Табела токена из RFC 9110 генерише се у време компајлирања, скенирање контролних бајтова у време извршавања бира најшири SIMD ниво, а UTF-8 провера вредности поља спаја се са тим у једно пролажење.
- Хафманова табела из додатка B стандарда RFC 7541, енкодер и декодер са ограничењем постоје само по један примерак.
- Префиксни цели бројеви из RFC 7541 §5.1 и RFC 9204 §4.1 деле јединствено кодирање и декодирање.
- Провера поља и скенирање псеудо-заглавља у HTTP/2 истовремено служе клијенту и серверу.
- Енкодер и декодер за base64url без падова, као и речници `Method` и `StatusCode`, такође пружа овај crate.
- Зависи само од `hio_buf` и не уводи ниједан протоколни стек нити петљу догађаја.
- Грамматика вредности колачића, горња граница трајања и поруке грешка пружа овај crate, ради поновне употребе у језгру RPC-а и слоју колачића уређаја.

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

- Грамматика: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Хафманово кодирање: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Префиксни цели бројеви: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Речници (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Псеудо-заглавља: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Колачићи (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
