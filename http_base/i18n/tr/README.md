# hio_http_base

HTTP/1.1, HTTP/2 ve HTTP/3 tarafından ortak kullanılan bayt düzeyindeki söz dizimi.

Üç protokolün de alan adları, kontrol baytları ve Huffman kodlama tabloları ile tarayıcıları burada merkezileştirilmiştir; böylece her protokol katmanının kendi kopyasını yazıp zamanla dallanması önlenir.

Alan değerlerinin baş ve sonundaki boşluklar (OWS) protokoller arasındaki farkı oluşturur: HTTP/2 ve HTTP/3, RFC 9113 §8.2.1 ve RFC 9114 §4.1.2 uyarınca bunları reddederken HTTP/1.1'in alan satırları bunlara izin verir ve kısaltır.

## Temel özellikler

- RFC 9110'un token tablosu derleme zamanında oluşturulur, kontrol baytı taraması çalışma zamanında en geniş SIMD seviyesini seçer ve alan değerlerinin UTF-8 doğrulaması aynı tarama işlemiyle birleştirilir.
- RFC 7541 Ek B'deki Huffman tablosu, kodlayıcı ve sınırlı kapasiteli kod çözücü yalnızca birer kez tanımlanmıştır.
- RFC 7541 §5.1 ve RFC 9204 §4.1'deki önekli tamsayılar için ortak bir kodlama ve kod çözme kullanılır.
- HTTP/2 alan doğrulaması ve sözde başlık taraması hem istemci hem de sunucu tarafına hizmet verir.
- Doldurmasız base64url kodlama ve kod çözme ile `Method`/`StatusCode` sözlükleri de bu crate tarafından tek tip olarak sağlanır.
- Yalnızca `hio_buf`'a bağımlıdır; herhangi bir protokol yığını veya olay döngüsü dahil edilmez.
- Çerez değeri söz dizimi, ömür sınırı ve hata mesajları bu crate tarafından tek tip olarak sağlanır ve RPC çekirdeği ile cihaz çerez katmanı tarafından yeniden kullanılır.

## Kullanım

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

## Arayüzler

- Söz dizimi: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Önekli tamsayılar: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Sözlük (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Sözde başlıklar: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Çerez (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
