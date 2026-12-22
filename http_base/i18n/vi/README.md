# hio_http_base

Ngữ pháp cấp byte dùng chung cho HTTP/1.1, HTTP/2 và HTTP/3.

Cả ba giao thức dùng chung tên trường, byte điều khiển và bảng cùng bộ quét mã hóa Huffman; tất cả tập trung tại đây để tránh việc mỗi lớp giao thức tự viết một bản rồi dần dần phân nhánh.

Khoảng trắng ở đầu và cuối giá trị trường (OWS) là điểm khác biệt giữa các giao thức: HTTP/2 và HTTP/3 từ chối theo RFC 9113 §8.2.1 và RFC 9114 §4.1.2, còn dòng trường của HTTP/1.1 cho phép và cắt bỏ chúng.

## Đặc điểm cốt lõi

- Bảng token của RFC 9110 được tạo ở giai đoạn biên dịch, việc quét byte điều khiển chọn mức SIMD rộng nhất khi chạy, còn kiểm tra UTF-8 cho giá trị trường được hợp nhất vào cùng một lần duyệt.
- Bảng Huffman, bộ mã hóa và bộ giải mã có giới hạn trong Phụ lục B của RFC 7541 đều chỉ có một bản duy nhất.
- Số nguyên tiền tố trong RFC 7541 §5.1 và RFC 9204 §4.1 dùng chung một bộ mã hóa và giải mã.
- Kiểm tra trường HTTP/2 và quét pseudo-header phục vụ đồng thời cả máy khách lẫn máy chủ.
- Mã hóa và giải mã base64url không có padding cùng từ vựng `Method`/`StatusCode` cũng do crate này cung cấp thống nhất.
- Chỉ phụ thuộc vào `hio_buf`, không đưa vào bất kỳ ngăn xếp giao thức hay vòng lặp sự kiện nào.
- Ngữ pháp giá trị cookie, giới hạn thời gian sống và thông báo lỗi đều do crate này cung cấp thống nhất để nhân RPC và lớp cookie của thiết bị tái sử dụng.

## Cách sử dụng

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

## Giao diện

- Ngữ pháp: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Số nguyên tiền tố: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Từ vựng (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Pseudo-header: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
