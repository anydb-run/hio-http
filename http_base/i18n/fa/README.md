# hio_http_base

گرامر بایتی مشترک میان HTTP/1.1، HTTP/2 و HTTP/3.

هر سه پروتکل نام‌های فیلد، بایت‌های کنترلی و جدول و اسکنر کدگذاری هافمن را به‌اشتراک می‌گذارند؛ همه در اینجا متمرکز شده‌اند تا هر لایهٔ پروتکلی مجبور نباشد نسخهٔ جداگانه بنویسد و به‌تدریج از بقیه جدا شود.

فضاهای سفید در ابتدا و انتهای مقادیر فیلد (OWS) محل تفاوت پروتکل‌هاست: HTTP/2 و HTTP/3 طبق RFC 9113 §8.2.1 و RFC 9114 §4.1.2 آن‌ها را رد می‌کنند، اما سطرهای فیلد در HTTP/1.1 اجازهٔ وجود آن‌ها را می‌دهند و پس از برش، می‌پذیرند.

## ویژگی‌های اصلی

- جدول توکن‌های RFC 9110 در زمان کامپایل تولید می‌شود؛ اسکن بایت‌های کنترلی در زمان اجرا پهنای‌ترین سطح SIMD را انتخاب می‌کند و اعتبارسنجی UTF-8 مقادیر فیلد نیز با آن در یک عبور ادغام می‌شود.
- جدول هافمن، رمزگذار و رمزگشای دارای سقفِ RFC 7541 Appendix B، هرکدام تنها یک نسخه دارند.
- اعداد پیش‌پیشگانیِ RFC 7541 §5.1 و RFC 9204 §4.1 از یک مجموعهٔ مشترکِ رمزگذاری و رمزگشایی استفاده می‌کنند.
- اعتبارسنجی فیلدهای HTTP/2 و اسکن شبه‌هدرها هم‌زمان به سمت کلاینت و سرور خدمات می‌دهند.
- رمزگذاری و رمزگشایی base64url بدون پرکننده و واژگان `Method`/`StatusCode` نیز به‌صورت یکپارچه توسط همین crate ارائه می‌شوند.
- تنها به `hio_buf` وابسته است و هیچ پشتهٔ پروتکل یا حلقهٔ رویدادی را وارد نمی‌کند.
- گرامر مقادیر کوکی، حداکثر عمر و پیام‌های خطا به‌صورت یکپارچه توسط همین crate ارائه می‌شوند تا هستهٔ RPC و لایهٔ کوکی دستگاه بتوانند از آن‌ها استفاده کنند.

## استفاده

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

## رابط‌ها

- گرامر: `is_tchar`، `is_token`، `has_bad_ctl`، `has_bad_field_ctl`، `validate_field_value`، `FieldValErr`، `trim_ows`، `is_hop_field`، `H2FieldErr`، `h2_field_err`، `h2_field_str_err`، `h2_response_name_ok`، `h2_response_field_ok`، `h2_trailer_field_ok`، `is_host_byte`، `valid_authority`، `valid_path`، `parse_decimal_u64`، `scheme_prefix_len`، `DEFAULT_MAX_FIELD_CNT`، `is_forbidden_trailer`، `te_trailers`، `h2_request_field_ok`، `parse_status_code`.
- هافمن: `huffman_len`، `huffman_encode`، `huffman_encode_into`، `huffman_decode`، `HuffmanError`.
- اعداد پیش‌پیشگانی: `ByteSink`، `encode`، `decode`، `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`، `encode`، `decode`، `decode_exact`.
- واژگان (`vocab`): `Method` (`from_bytes`، `as_str`، `is_head`، `is_idempotent`)، `StatusCode` (`from_u16`، `as_u16`، `is_success`، `is_bodyless`، `reason`).
- شبه‌هدرها: `Pseudo`، `FieldErr`، `scan_pseudo`، `PseudoReqErr`، `validate_request_pseudo`.
- کوکی (`cookie`): `MAX_AGE_SEC`، `ERR_NAME`، `ERR_VALUE`، `value_ok`.
