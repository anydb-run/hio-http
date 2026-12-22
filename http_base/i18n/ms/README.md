# hio_http_base

Tatabahasa peringkat bait yang dikongsi oleh HTTP/1.1, HTTP/2 dan HTTP/3.

Tiga protokol ini perkongsi nama medan, bait kawalan, jadual pengekodan Huffman dan pengimbas; semuanya dipusatkan di sini untuk mengelakkan setiap lapisan protokol menulis salinan tersendiri yang lama-kelamaan akan bercapah.

Perbezaan protokol terletak pada ruang kosong (OWS) di hujung hadapan dan belakang nilai medan: HTTP/2 dan HTTP/3 menolaknya menurut RFC 9113 §8.2.1, RFC 9114 §4.1.2, manakala baris medan HTTP/1.1 membenarkannya dan memotongnya.

## Ciri-ciri utama

- Jadual token dalam RFC 9110 dijana semasa masa kompilasi; pengimbasan bait kawalan memilih tahap SIMD terlebar semasa masa jalan, manakala pengesahan UTF-8 bagi nilai medan digabungkan ke dalam laluan lintasan yang sama.
- Hanya satu salinan bagi jadual Huffman, pengekod dan penyahkod berhad dalam Lampiran B RFC 7541.
- Integer awalan dalam RFC 7541 §5.1 dan RFC 9204 §4.1 perkongsi satu set pengekodan dan penyahkodan.
- Pengesahan medan HTTP/2 dan pengimbasan pseudo-header berfungsi untuk klien dan pelayan secara serentak.
- Pengekodan dan penyahkodan base64url tanpa padding serta perbendaharaan kata `Method`/`StatusCode` juga disediakan secara seragam oleh crate ini.
- Hanya bergantung pada `hio_buf`, tanpa memperkenalkan mana-mana timbunan protokol atau gelung peristiwa.
- Tatabahasa nilai kuki, had hayat dan teks ralat disediakan secara seragam oleh crate ini untuk digunakan semula oleh teras RPC dan lapisan kuki peranti.

## Penggunaan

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

## Antara muka

- Tatabahasa: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Integer awalan: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Perbendaharaan kata (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudo-header: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Kuki (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
