# hio_http_base

Tata bahasa tingkat byte yang digunakan bersama oleh HTTP/1.1, HTTP/2, dan HTTP/3.

Tiga protokol ini berbagi nama field, byte kontrol, serta tabel dan pemindai pengodean Huffman; semuanya dipusatkan di sini agar tidak perlu ditulis ulang di tiap lapisan protokol yang lama-kelamaan akan berbeda.

Spasi kosong (OWS) di awal dan akhir nilai field menjadi pembeda antar protokol: HTTP/2 dan HTTP/3 menolaknya sesuai RFC 9113 §8.2.1 dan RFC 9114 §4.1.2, sedangkan baris field HTTP/1.1 mengizinkannya lalu memotong spasi tersebut.

## Fitur utama

- Tabel token RFC 9110 dihasilkan saat kompilasi, pemindaian byte kontrol memilih tingkat SIMD terlebar saat runtime, dan pemeriksaan UTF-8 nilai field digabungkan ke dalam satu kali penelusuran yang sama.
- Tabel Huffman, pengode, dan decoder berbatas atas dari Appendix B RFC 7541 masing-masing hanya satu salinan.
- Integer awalan dari RFC 7541 §5.1 dan RFC 9204 §4.1 berbagi satu set pengodean-penguraian.
- Pemeriksaan field HTTP/2 dan pemindaian pseudo-header melayani klien maupun server secara bersamaan.
- Pengodean-penguraian base64url tanpa padding serta kosakata `Method`/`StatusCode` juga disediakan secara terpadu oleh crate ini.
- Hanya bergantung pada `hio_buf`, tanpa memasukkan tumpukan protokol atau event loop apa pun.
- Tata bahasa nilai cookie, batas masa berlaku, dan pesan kesalahan disediakan secara terpadu oleh crate ini untuk digunakan kembali oleh inti RPC dan lapisan cookie perangkat.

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

## Antarmuka

- Tata bahasa: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Integer awalan: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Kosakata (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudo-header: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
