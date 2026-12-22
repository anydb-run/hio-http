# hio_http_base

ໄວຍາກອນລະດັບບາດທີ່ HTTP/1.1, HTTP/2 ແລະ HTTP/3 ໃຊ້ຮ່ວມກັນ.

ທັງສາມໂປຣໂຕຄອນໃຊ້ຊື່ຟີລດ໌, ບາດທີຄວບຄຸມ ແລະ ແຖວ Huffman ຮ່ວມກັນ; ທັງໝົດຖືກຈັດໄວ້ບ່ອນນີ້ເພື່ອຫຼີກລ່ຽງບໍ່ໃຫ້ແຕ່ລະຊັ້ນໂປຣໂຕຄອນຂຽນຂຶ້ນມາເອງແລ້ວຄ່ອຍໆແຍກອອກຈາກກັນ.

ຊ່ອງວ່າງ (OWS) ຢູ່ຕອນຕົ້ນ ແລະ ທ້າຍຂອງຄ່າຟີລດ໌ແມ່ນຈຸດທີ່ໂປຣໂຕຄອນແຕກຕ່າງກັນ: HTTP/2 ແລະ HTTP/3 ປະຕິເສດຕາມ RFC 9113 §8.2.1 ແລະ RFC 9114 §4.1.2, ສ່ວນ HTTP/1.1 ອະນຸຍາດ ແລະ ຈະຕັດຊ່ອງວ່າງອອກ.

## ຄຸນລັກສະນະຫຼັກ

- ແຖວ token ຂອງ RFC 9110 ຖືກສ້າງຂຶ້ນໃນຂັ້ນຕອນ compile, ການສະແກນບາດທີຄວບຄຸມຈະເລືອກລະດັບ SIMD ທີ່ກວ້າງທີ່ສຸດໃນຂັ້ນຕອນ run-time, ແລະ ການກວດກາ UTF-8 ຂອງຄ່າຟີລດ໌ຖືກລວມເຂົ້າກັບການທ່ວງຜ່ານພຽງຄັ້ງດຽວ.
- ແຖວ Huffman, ໂຕເຂົ້າລະຫັດ ແລະ ໂຕຖອດລະຫັດທີ່ມີຂອບເຂດສູງສຸດຕາມ RFC 7541 Appendix B ມີພຽງຊຸດດຽວເທົ່ານັ້ນ.
- ຕົວເລກບູລະນະບັກກີ້ຕາມ RFC 7541 §5.1 ແລະ RFC 9204 §4.1 ໃຊ້ໂຕເຂົ້າ-ຖອດລະຫັດຊຸດດຽວກັນ.
- ການກວດກາຟີລດ໌ HTTP/2 ແລະ ການສະແກນ pseudo-header ບໍລິການທັງຝ່າຍລູກຄ້າ ແລະ ຝ່າຍເຊີບເວີພ້ອມກັນ.
- ໂຕເຂົ້າ-ຖອດ base64url ແບບບໍ່ມີການເຕີມ ແລະ ສຳນວນ `Method`/`StatusCode` ກໍຖືກສະໜອງຢ່າງເປັນເອກະພາບໂດຍ crate ນີ້.
- ເພິ່ງພາພຽງ `hio_buf` ເທົ່ານັ້ນ, ບໍ່ໄດ້ນຳເອົາ protocol stack ຫຼື event loop ໃດໆເຂົ້າມາ.
- ໄວຍາກອນຂອງຄ່າ Cookie, ຂອບເຂດອາຍຸສູງສຸດ ແລະ ຂໍ້ຄວາມຜິດພາດຖືກສະໜອງຢ່າງເປັນເອກະພາບໂດຍ crate ນີ້ ເພື່ອໃຫ້ RPC kernel ແລະ ຊັ້ນ cookie ຂອງອຸປະກອນນຳໃຊ້ຮ່ວມກັນ.

## ການນຳໃຊ້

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

## ໜ້າສຳຜັດ

- ໄວຍາກອນ: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- ຕົວເລກບູລະນະບັກກີ້: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- ສຳນວນ (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- pseudo-header: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
