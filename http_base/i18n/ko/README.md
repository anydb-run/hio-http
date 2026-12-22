# hio_http_base

HTTP/1.1, HTTP/2, HTTP/3에서 공통으로 사용하는 바이트 수준 문법.

세 프로토콜이 필드명, 제어 바이트, Huffman 인코딩 테이블 및 스캐너를 공유하며, 여기 한곳에 집중하여 각 프로토콜 계층에서 별도로 구현했다가 점차 갈라지는 것을 방지합니다.

필드값 앞뒤의 공백(OWS)은 프로토콜 간 차이점입니다: HTTP/2와 HTTP/3는 RFC 9113 §8.2.1, RFC 9114 §4.1.2에 따라 거부하고, HTTP/1.1 필드 행은 허용하고 잘라냅니다.

## 핵심 특징

- RFC 9110의 토큰 테이블은 컴파일 시에 생성되며, 제어 바이트 스캐닝은 런타임에 가장 넓은 SIMD 레벨을 선택하고, 필드값의 UTF-8 검증은 이를 하나의 순회로 통합합니다.
- RFC 7541 Appendix B의 Huffman 테이블, 인코더, 상한이 있는 디코더는 각각 하나만 존재합니다.
- RFC 7541 §5.1과 RFC 9204 §4.1의 접두사 정수는 하나의 인코더/디코더를 공유합니다.
- HTTP/2 필드 검증과 의사 헤더 스캐닝은 클라이언트와 서버를 동시에 지원합니다.
- 패딩 없는 base64url 인코더/디코더와 `Method`/`StatusCode` 어휘집도 이 crate에서 통합 제공합니다.
- `hio_buf`에만 의존하며, 프로토콜 스택이나 이벤트 루프를 도입하지 않습니다.
- 쿠키 값 문법, 수명 상한, 오류 메시지는 이 crate에서 통합 제공하여 RPC 커널과 디바이스 쿠키 계층에서 재사용할 수 있습니다.

## 사용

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

## 인터페이스

- 문법: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- 접두사 정수: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url(`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- 어휘집(`vocab`): `Method`(`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode`(`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- 의사 헤더: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- 쿠키(`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
