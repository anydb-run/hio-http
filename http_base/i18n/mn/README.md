# hio_http_base

HTTP/1.1, HTTP/2 болон HTTP/3-т нийтлэг байтын түвшний синтакс.

Гурван протокол нийтлэгээр талбарын нэр, удирдлагын байт болон Huffman кодлолын хүснэгт, сканнерийг энд төвлөрүүлж байдаг. Ингэснээр протоколын түвшин бүрд тус тус бичээд аажмаар салгаж ялгах зүйлээс зайлсхийнэ.

Талбарын утгын эх, төгсгөлд байх хоосон зай (OWS) нь протоколын ялгаатай тал: HTTP/2 болон HTTP/3 нь RFC 9113 §8.2.1, RFC 9114 §4.1.2-ын дагуу зөвшөөрөхгүй, харин HTTP/1.1-ийн талбарын мөрөнд зөвшөөрч, түүнийг тайрч цэвэрлэнэ.

## Үндсэн онцлогууд

- RFC 9110-ын token-ын хүснэгт нь компиляцийн үед үүсгэгддэг бөгөөд удирдлагын байтын сканнерлэлтийг ажиллах үед хамгийн өргөн SIMD түвшнийг сонгоно. Талбарын утгын UTF-8 шалгалтыг мөн ижил нэг давталтад нэгтгэн гүйцэтгэнэ.
- RFC 7541 Appendix B-ийн Huffman хүснэгт, кодлогч болон дээд хязгаартай тайлагч тус бүр зөвхөн нэгээс бүрдэнэ.
- RFC 7541 §5.1 болон RFC 9204 §4.1-ийн префикстэй тоо нь нэгэн кодчлол, тайлагч хэсгийг хамтран ашигладаг.
- HTTP/2 талбарын шалгалт болон хуурамч толгойн сканнерлэл нь клиент ба серверийг зэрэг үйлчилнэ.
- Паддинггүй base64url кодчлол, тайлагч болон `Method`/`StatusCode` үгийн санг мөн энэ crate нэгтгэн хангана.
- Зөвхөн `hio_buf`-д хамаарна, ямар ч протоколын стек эсвэл үйл явдлын тойрог оруулж ирэхгүй.
- Cookie-ийн утгын синтакс, наслийн дээд хязгаар болон алдааны тайлбарыг энэ crate нэгтгэн хангаж, RPC-ийн цөм болон төхөөрөмжийн cookie-ийн түвшнээс давтан ашиглахад зориулав.

## Ашиглалт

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

- Синтакс: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Префикстэй тоо: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Үгийн сан (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Хуурамч толгой: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
