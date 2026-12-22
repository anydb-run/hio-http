# hio_http_base

HTTP/1.1, HTTP/2 va HTTP/3 uchun umumiy bayt darajasidagi grammatika.

Uchala protokol maydon nomlari, boshqaruv baytlari va Huffman kodlash jadvali hamda skanerini umumiy foydalanadi; ular shu yerda markazlashtirilgan, shu bois har bir protokol qatlami ularni alohida yozib keyinchalik bir-biridan ajralib ketmasligi ta'minlanadi.

Maydon qiymatining boshidagi va oxiridagi bo'shliqlar (OWS) protokollar o'rtasidagi farqni belgilaydi: HTTP/2 va HTTP/3 ularni RFC 9113 §8.2.1 hamda RFC 9114 §4.1.2 ga muvofiq rad etadi, HTTP/1.1 esa maydon satrlarida ruxsat etib, ularni qisqartiradi.

## Asosiy xususiyatlar

- RFC 9110 tokenlar jadvali kompilyatsiya paytida hosil qilinadi, boshqaruv baytlarini skanerlash esa ish vaqtida eng keng SIMD darajasini tanlaydi; maydon qiymatlarining UTF-8 tekshiruvi ayni bir o'tishda ular bilan birlashtiriladi.
- RFC 7541 Appendix B dagi Huffman jadvali, kodlovchi va yuqori chegarasi belgilangan dekodlovchining har biridan faqat bittadan mavjud.
- RFC 7541 §5.1 va RFC 9204 §4.1 dagi prefikzli butun sonlar uchun bitta umumiy kodlash-dekodlash mexanizmi ishlatiladi.
- HTTP/2 maydonlarini tekshirish va soxta boshliqlarni skanerlash bir vaqtda ham mijoz, ham serverga xizmat ko'rsatadi.
- Qo'shimcha belgilarisiz base64url kodlash-dekodlash hamda `Method`/`StatusCode` lug'atlari ham ushbu crate tomonidan yagona tarzda taqdim etiladi.
- Faqat `hio_buf` ga bog'lanadi, hech qanday protokol dastasi yoki voqealar siklini jalb qilmaydi.
- Cookie qiymatlari grammatikasi, umrining yuqori chegarasi va xato matnlari ushbu crate tomonidan yagona tarzda taqdim etilib, RPC yadrosi va qurilma cookie qatlami tomonidan qayta ishlatiladi.

## Ishlatish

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

## Interfeys

- Grammatika: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Prefikzli butun sonlar: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Lug'atlar (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Soxta boshliqlar: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
