# hio_http_base

HTTP/1.1, HTTP/2 və HTTP/3 üçün ortaq bayt səviyyəli qrammatika.

Üç protokolun hamısı sahə adlarından, idarəetmə baytlarından, Huffman kodlaşdırma cədvəllərindən və skanerdən istifadə edir; bunlar burada cəmlənərək hər protokol qatında ayrıca yazılmasından və zamanla ayrılmasından qorunur.

Sahə qiymətlərinin başındakı və sonundakı boşluqlar (OWS) protokollar arasındakı fərqi yaradır: HTTP/2 və HTTP/3 bunları RFC 9113 §8.2.1 və RFC 9114 §4.1.2 uyğun olaraq rədd edir, HTTP/1.1 isə sahə sətirlərində icazə verir və boşluqları kəsir.

## Əsas xüsusiyyətlər

- RFC 9110-un token cədvəli kompilyasiya zamanı yaradılır, idarəetmə baytlarının skan edilməsi isə iş zamanı ən geniş SIMD səviyyəsini seçir; sahə qiymətlərinin UTF-8 yoxlaması da bununla birləşdirilərək eyni keçid ərzində həyata keçirilir.
- RFC 7541-in B əlavəsindəki Huffman cədvəli, kodlayıcı və yuxarı həddi olan kodçözücü yalnız bir nüsxə təmin edilir.
- RFC 7541 §5.1 və RFC 9204 §4.1-in prefiks tam ədədləri üçün eyni kodlama və kodçözmə bloku istifadə olunur.
- HTTP/2 sahələrinin yoxlanışı və pseudo-sərlövhələrin skan edilməsi həm istemçi, həm də server tərəfinə xidmət göstərir.
- Doldurulmasız base64url kodlama və kodçözmə, eləcə də `Method`/`StatusCode` lüğətləri də bu crate tərəfindən vahid şəkildə təmin edilir.
- Yalnız `hio_buf`-a arxalanır, heç bir protokol yığını və ya hadisə dövrəsi daxil etmir.
- Cookie qiymətlərinin qrammatikası, ömrü üçün maksimum müddət və xəta mətnləri bu crate tərəfindən vahid şəkildə təmin edilir və RPC nüvəsi ilə cihaz cookie qatı tərəfindən yenidən istifadə oluna bilər.

## İstifadə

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

## Arayüz

- Qrammatika: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Prefiks tam ədədlər: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Lüğət (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudo-sərlövhələr: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
